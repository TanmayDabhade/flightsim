//! The ground under the game: the world of map.rs cut into a quadtree of tiles, built on background threads around
//! the camera and dropped behind it. Nothing is read from disk. A parent stays drawn until all four children are
//! ready, and height questions go straight to the map, so physics never waits for a tile.

pub mod key;
pub mod map;
pub mod mesh;

use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::{Frustum, Sphere};
use bevy::light::NotShadowCaster;
use bevy::math::{DVec3, Vec3A};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::tasks::{futures::check_ready, AsyncComputeTaskPool, Task};

use crate::airports::{AirportSet, Airports};
use crate::bases;
use crate::camera::CameraView;
use crate::geo;
use crate::origin::{EcefAnchor, Focus, Frame, RenderOrigin};
use crate::terrain::{self, DetailTextures, TerrainExt, TerrainMaterial};
use key::TileKey;
use map::World as Map;

/// Split a tile once the camera is closer than this many tile widths.
const SPLIT_AT: f64 = 1.5;
/// Finest tiles: about 1.2 km across, a vertex every 19 m. Tiles of nothing but open sea stop much sooner.
const MAX_LEVEL: u8 = 14;
const SEA_LEVEL: u8 = 9;
/// Colour and water texture size.
const TEXELS: usize = 128;
const MAX_IN_FLIGHT: usize = 16;
const MAX_SPAWNS_PER_FRAME: usize = 3;
const MAX_TILES: usize = 500;

struct Loaded {
    mesh: mesh::TileMeshData,
    image: Image,
    water: Image,
}

struct Ready {
    entity: Entity,
    center: DVec3,
    radius: f64,
}

enum Slot {
    Loading(Task<Loaded>),
    Ready(Ready),
}

struct Entry {
    slot: Slot,
    last_used: u64,
}

#[derive(Resource)]
pub struct Ground {
    map: Arc<Map>,
    airports: Arc<AirportSet>,
    entries: HashMap<TileKey, Entry>,
    drawn: HashSet<TileKey>,
    frame: u64,
}

/// Height (m) of the ground at a point, levelled around airfields. The tile meshes use exactly this too.
fn height(map: &Map, airports: &AirportSet, lat: f64, lon: f64) -> f64 {
    let (x, y) = map::km_of(lat, lon);
    airports.flatten(lat, lon, map.ground(x, y).h)
}

fn has_children(map: &Map, k: TileKey) -> bool {
    if k.z < SEA_LEVEL {
        return true;
    }
    let b = k.bounds();
    let (x0, y0) = map::km_of(b.n, b.w);
    let (x1, y1) = map::km_of(b.s, b.e);
    k.z < MAX_LEVEL && !map.open_sea(x0, y0, x1, y1)
}

impl Ground {
    fn new(map: Arc<Map>, airports: Arc<AirportSet>) -> Self {
        Self { map, airports, entries: HashMap::default(), drawn: HashSet::default(), frame: 0 }
    }

    fn ready(&self, k: TileKey) -> Option<&Ready> {
        match self.entries.get(&k) {
            Some(Entry { slot: Slot::Ready(r), .. }) => Some(r),
            _ => None,
        }
    }

    /// The map the ground is made from.
    pub fn map(&self) -> &Arc<Map> {
        &self.map
    }

    /// Whether the finest tile under a point is loaded.
    pub fn sharp_at(&self, lat: f64, lon: f64) -> bool {
        let mut k = TileKey::containing(lat, lon, 0);
        while self.ready(k).is_some() {
            if !has_children(&self.map, k) {
                return true;
            }
            k = TileKey::containing(lat, lon, k.z + 1);
        }
        false
    }

    /// Tiles ready and tiles still being built.
    pub fn stats(&self) -> (usize, usize) {
        let ready = self.entries.values().filter(|e| matches!(e.slot, Slot::Ready(_))).count();
        (ready, self.entries.len() - ready)
    }

    /// Ground height above the sea under a point, m (0 on water).
    pub fn height(&self, lat: f64, lon: f64) -> f64 {
        height(&self.map, &self.airports, lat, lon)
    }

    pub fn is_water(&self, lat: f64, lon: f64) -> bool {
        let (x, y) = map::km_of(lat, lon);
        self.map.ground(x, y).water
    }
}

pub struct TheaterPlugin;

impl Plugin for TheaterPlugin {
    fn build(&self, app: &mut App) {
        let airports = Arc::new(bases::airports());
        let map = Arc::new(Map::new(&bases::sites()));
        app.insert_resource(Airports(airports.clone()))
            .insert_resource(Ground::new(map, airports))
            .add_systems(Update, (finish_loads, select_tiles).chain().in_set(Frame::Place));
    }
}

fn load(k: TileKey, map: &Map, airports: &AirportSet) -> Loaded {
    let mesh = mesh::build(k, |lat, lon| height(map, airports, lat, lon));
    let b = k.bounds();
    let step = k.size_deg() / TEXELS as f64;
    let mut rgba = Vec::with_capacity(TEXELS * TEXELS * 4);
    let mut water = Vec::with_capacity(TEXELS * TEXELS);
    for j in 0..TEXELS {
        for i in 0..TEXELS {
            let (lat, lon) = (b.n - (j as f64 + 0.5) * step, b.w + (i as f64 + 0.5) * step);
            let (x, y) = map::km_of(lat, lon);
            let g = map.ground(x, y);
            let c = map.colour(x, y, &g, mesh.slope(i as f64 / TEXELS as f64, j as f64 / TEXELS as f64));
            rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
            water.push(if g.water { 255 } else { 0 });
        }
    }
    let n = TEXELS as u32;
    Loaded { mesh, image: terrain::color_image(rgba, n, n, false), water: terrain::water_image(&water, TEXELS) }
}

fn finish_loads(
    mut commands: Commands,
    mut ground: ResMut<Ground>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
    detail: Res<DetailTextures>,
) {
    let mut spawned = 0;
    for entry in ground.entries.values_mut() {
        if spawned >= MAX_SPAWNS_PER_FRAME {
            break;
        }
        let Slot::Loading(task) = &mut entry.slot else { continue };
        let Some(loaded) = check_ready(task) else { continue };
        spawned += 1;
        let m = loaded.mesh;
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, m.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, m.uv0);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, m.uv1);
        mesh.insert_indices(Indices::U16(m.indices));
        let material = materials.add(TerrainMaterial {
            base: terrain::base_material(images.add(loaded.image)),
            extension: TerrainExt {
                params: detail.params,
                water: images.add(loaded.water),
                ground: detail.ground.clone(),
                ground_normal: detail.ground_normal.clone(),
                rock: detail.rock.clone(),
                rock_normal: detail.rock_normal.clone(),
                water_normal: detail.water_normal.clone(),
            },
        });
        let entity = commands
            .spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(material),
                EcefAnchor(m.center),
                Transform::default(),
                Visibility::Hidden,
                NotShadowCaster,
            ))
            .id();
        entry.slot = Slot::Ready(Ready { entity, center: m.center, radius: m.radius });
    }
}

struct Walk<'a> {
    ground: &'a Ground,
    origin: &'a RenderOrigin,
    frustum: Option<&'a Frustum>,
    cam: DVec3,
    focus: (f64, f64),
    draw: Vec<TileKey>,
    touch: Vec<TileKey>,
    want: Vec<(TileKey, f64)>,
}

impl Walk<'_> {
    fn visit(&mut self, k: TileKey) {
        self.touch.push(k);
        let Some(t) = self.ground.ready(k) else {
            self.want.push((k, 0.0));
            return;
        };
        if self.should_split(k, t) && has_children(&self.ground.map, k) {
            let kids = k.children();
            let mut all = true;
            for c in kids {
                if self.ground.ready(c).is_none() {
                    all = false;
                    self.touch.push(c);
                    let d = self.cam.distance(geo::to_ecef(c.center().0, c.center().1, 0.0));
                    self.want.push((c, d));
                }
            }
            if all {
                for c in kids {
                    self.visit(c);
                }
                return;
            }
        }
        self.draw.push(k);
    }

    fn should_split(&self, k: TileKey, t: &Ready) -> bool {
        if k.bounds().contains(self.focus.0, self.focus.1) {
            return true; // always the sharpest ground under the jet
        }
        let d = (self.cam.distance(t.center) - t.radius).max(1.0);
        if let Some(f) = self.frustum {
            let c = self.origin.local(t.center);
            if !f.intersects_sphere(&Sphere { center: Vec3A::from(c), radius: t.radius as f32 }, false) {
                return false;
            }
        }
        d < k.size_deg() * 111_132.0 * SPLIT_AT
    }
}

#[allow(clippy::too_many_arguments)]
fn select_tiles(
    mut commands: Commands,
    mut ground: ResMut<Ground>,
    origin: Res<RenderOrigin>,
    view: Res<CameraView>,
    focus: Res<Focus>,
    frusta: Query<&Frustum, With<Camera3d>>,
    mut vis: Query<&mut Visibility>,
    game: Res<crate::game::Game>,
) {
    if game.world == crate::game::World::Unloaded {
        return;
    }
    ground.frame += 1;
    let frame = ground.frame;
    let fg = geo::from_ecef(focus.0);
    let (draw, touch, mut want) = {
        let mut w = Walk {
            ground: &ground,
            origin: &origin,
            frustum: frusta.iter().next(),
            cam: view.ecef,
            focus: (fg.lat, fg.lon),
            draw: vec![],
            touch: vec![],
            want: vec![],
        };
        for r in TileKey::ROOTS {
            w.visit(r);
        }
        (w.draw, w.touch, w.want)
    };

    for k in &touch {
        if let Some(e) = ground.entries.get_mut(k) {
            e.last_used = frame;
        }
    }

    // start builds: coarse first, then nearest
    want.sort_by(|a, b| a.0.z.cmp(&b.0.z).then(a.1.total_cmp(&b.1)));
    let mut in_flight = ground.stats().1;
    let pool = AsyncComputeTaskPool::get();
    for (k, _) in want {
        if in_flight >= MAX_IN_FLIGHT {
            break;
        }
        if ground.entries.contains_key(&k) {
            continue;
        }
        let (map, airports) = (ground.map.clone(), ground.airports.clone());
        let task = pool.spawn(async move { load(k, &map, &airports) });
        ground.entries.insert(k, Entry { slot: Slot::Loading(task), last_used: frame });
        in_flight += 1;
    }

    // show what we drew, hide the rest
    let now: HashSet<TileKey> = draw.into_iter().collect();
    for k in ground.drawn.difference(&now) {
        if let Some(r) = ground.ready(*k)
            && let Ok(mut v) = vis.get_mut(r.entity)
        {
            v.set_if_neq(Visibility::Hidden);
        }
    }
    for k in &now {
        if let Some(r) = ground.ready(*k)
            && let Ok(mut v) = vis.get_mut(r.entity)
        {
            v.set_if_neq(Visibility::Visible);
        }
    }
    ground.drawn = now;

    // evict: builds nobody wants any more, and the least recently used tiles once over budget
    ground.entries.retain(|_, e| matches!(e.slot, Slot::Ready(_)) || e.last_used + 120 >= frame);
    let ready = ground.stats().0;
    if ready > MAX_TILES {
        let mut old: Vec<(u64, TileKey)> = ground
            .entries
            .iter()
            .filter(|(_, e)| matches!(e.slot, Slot::Ready(_)) && e.last_used + 2 < frame)
            .map(|(k, e)| (e.last_used, *k))
            .collect();
        old.sort();
        for (_, k) in old.into_iter().take(ready - MAX_TILES) {
            if let Some(Entry { slot: Slot::Ready(r), .. }) = ground.entries.remove(&k) {
                commands.entity(r.entity).despawn();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sea_stops_early_and_land_goes_deep() {
        let map = Map::new(&bases::sites());
        let deepest = |x: f64, y: f64| {
            let (lat, lon) = map::geo_of(x, y);
            let mut z = 0;
            while has_children(&map, TileKey::containing(lat, lon, z)) {
                z += 1;
            }
            z
        };
        assert_eq!(deepest(440.0, 414.0), MAX_LEVEL);
        assert_eq!(deepest(-3000.0, 400.0), SEA_LEVEL);
        assert!(deepest(512.0, 640.0) < MAX_LEVEL);
    }

    #[test]
    fn ground_is_level_with_the_runway() {
        let airports = Arc::new(bases::airports());
        let g = Ground::new(Arc::new(Map::new(&bases::sites())), airports.clone());
        for ap in &airports.list {
            assert!((g.height(ap.lat, ap.lon) - ap.elev).abs() < 1e-6, "{}", ap.ident);
            assert!(!g.is_water(ap.lat, ap.lon));
        }
        let (lat, lon) = map::geo_of(512.0, 640.0);
        assert!(g.is_water(lat, lon) && g.height(lat, lon) == 0.0);
    }
}
