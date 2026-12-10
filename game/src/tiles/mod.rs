//! Terrain tile streaming: pick tiles by on-screen error, load them on background threads, keep a parent drawn
//! until all four children are ready, evict what hasn't been used for a while, and answer ground-height queries.

pub mod format;
pub mod key;
pub mod mesh;

use std::path::PathBuf;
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
use crate::camera::CameraView;
use crate::geo;
use crate::origin::{EcefAnchor, Focus, Frame, RenderOrigin};
use crate::terrain::{self, DetailTextures, TerrainExt, TerrainMaterial, TerrainParams};
use format::{Dem, Manifest};
use key::TileKey;

/// Split a tile when one of its imagery texels would cover more than this many pixels.
const SPLIT_PX: f64 = 1.5;
const IMG_SIZE: f64 = 512.0;
const MAX_IN_FLIGHT: usize = 16;
const MAX_SPAWNS_PER_FRAME: usize = 3;
const MAX_TILES: usize = 700;

#[derive(Resource)]
pub struct TileSource {
    pub root: Option<PathBuf>,
    pub manifest: Manifest,
}

impl TileSource {
    fn discover() -> Self {
        let root = std::env::var_os("CIRCUIT_TILES")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../tiles")));
        match std::fs::read(root.join("manifest.json")).map_err(|e| e.to_string()).and_then(|b| {
            serde_json::from_slice::<Manifest>(&b).map_err(|e| e.to_string())
        }) {
            Ok(manifest) if manifest.format != 1 => {
                warn!("terrain tiles at {} are format {}, expected 1; regenerate them. Using the placeholder globe.", root.display(), manifest.format);
                Self { root: None, manifest: Manifest::synthetic() }
            }
            Ok(manifest) => {
                if !root.join("dem/0/0/0.bin").exists() {
                    warn!("no global tiles in {}: outside the built areas the Earth is a flat placeholder. Run `python tools/tilegen/tilegen.py global` (a few minutes).", root.display());
                }
                info!("terrain tiles: {} (areas: {})", root.display(), manifest.areas.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "));
                Self { root: Some(root), manifest }
            }
            Err(e) => {
                warn!("no terrain tiles at {} ({e}); flying over a flat placeholder globe. Run tools/tilegen to make some.", root.display());
                Self { root: None, manifest: Manifest::synthetic() }
            }
        }
    }
}

struct Loaded {
    mesh: mesh::TileMeshData,
    image: Image,
    water: Option<Image>,
    dem: Arc<Dem>,
    dem_key: TileKey,
}

struct Ready {
    entity: Entity,
    dem: Arc<Dem>,
    dem_key: TileKey,
    water: Handle<Image>,
    center: DVec3,
    radius: f64,
}

enum Slot {
    Loading(Task<Result<Loaded, String>>),
    Ready(Ready),
    /// Couldn't be read (say, tilegen was writing it), at this time: tried again after `RETRY`.
    Failed(std::time::Instant),
}

/// How long a tile that failed to load waits before it is tried again.
const RETRY: std::time::Duration = std::time::Duration::from_secs(3);

struct Entry {
    slot: Slot,
    last_used: u64,
}

#[derive(Resource, Default)]
pub struct TileCache {
    entries: HashMap<TileKey, Entry>,
    drawn: HashSet<TileKey>,
    frame: u64,
    airports: Arc<AirportSet>,
}

impl TileCache {
    fn ready(&self, k: TileKey) -> Option<&Ready> {
        match self.entries.get(&k) {
            Some(Entry { slot: Slot::Ready(r), .. }) => Some(r),
            _ => None,
        }
    }

    /// The most detailed loaded tile under a point, and the point in its height grid's 0..1 space.
    fn best(&self, lat: f64, lon: f64) -> Option<(&Ready, f64, f64)> {
        let root = TileKey::containing(lat, lon, 0);
        let mut best = self.ready(root)?;
        let mut k = root;
        loop {
            let c = TileKey::containing(lat, lon, k.z + 1);
            match self.ready(c) {
                Some(r) => {
                    best = r;
                    k = c;
                }
                None => break,
            }
        }
        let b = best.dem_key.bounds();
        Some((best, (lon - b.w) / (b.e - b.w), (b.n - lat) / (b.n - b.s)))
    }

    /// Level of the most detailed tile loaded under a point.
    pub fn detail_at(&self, lat: f64, lon: f64) -> Option<u8> {
        let root = TileKey::containing(lat, lon, 0);
        self.ready(root)?;
        let mut z = 0;
        while self.ready(TileKey::containing(lat, lon, z + 1)).is_some() {
            z += 1;
        }
        Some(z as u8)
    }

    /// Tiles ready and tiles still loading.
    pub fn stats(&self) -> (usize, usize) {
        let loading = self.entries.values().filter(|e| matches!(e.slot, Slot::Loading(_))).count();
        let ready = self.entries.values().filter(|e| matches!(e.slot, Slot::Ready(_))).count();
        (ready, loading)
    }

    /// Terrain height (MSL metres) under a point, from the most detailed tile loaded there, levelled around
    /// airports exactly as the tile meshes are.
    pub fn ground_height(&self, lat: f64, lon: f64) -> Option<f64> {
        let (r, u, v) = self.best(lat, lon)?;
        Some(self.airports.flatten(lat, lon, r.dem.sample(u, v) as f64))
    }

    /// Water fraction (0..1) under a point, if a tile is loaded there.
    pub fn water(&self, lat: f64, lon: f64) -> Option<f32> {
        let (r, u, v) = self.best(lat, lon)?;
        Some(r.dem.water_at(u, v))
    }
}

pub struct TilesPlugin;

impl Plugin for TilesPlugin {
    fn build(&self, app: &mut App) {
        let source = TileSource::discover();
        let airports = source
            .root
            .as_ref()
            .map(|r| r.join("airports.json"))
            .and_then(|p| match AirportSet::load(&p) {
                Ok(set) => {
                    info!("airports: {} from {}", set.list.len(), p.display());
                    Some(set)
                }
                Err(e) => {
                    warn!("no airports ({e}); run tools/airports/airports.py to add them");
                    None
                }
            })
            .unwrap_or_default();
        let airports = Arc::new(airports);
        app.insert_resource(source)
            .insert_resource(Airports(airports.clone()))
            .insert_resource(TileCache { airports, ..default() })
            .add_systems(Update, (finish_loads, select_tiles).chain().in_set(Frame::Place));
    }
}

fn tile_path(root: &PathBuf, dir: &str, k: TileKey, ext: &str) -> PathBuf {
    root.join(dir).join(k.z.to_string()).join(k.x.to_string()).join(format!("{}.{ext}", k.y))
}

fn load(
    k: TileKey,
    root: Option<PathBuf>,
    own_dem: bool,
    inherited: Option<(Arc<Dem>, TileKey)>,
    airports: Arc<AirportSet>,
) -> Result<Loaded, String> {
    // a file the manifest promises but that isn't there (e.g. the Bay built without `tilegen.py global`):
    // stand in the placeholder for it, so the detailed tiles below can still load
    let missing = |p: &std::path::Path| !p.exists();
    let (dem, dem_key, water) = if own_dem {
        let dem = match &root {
            Some(r) if !missing(&tile_path(r, "dem", k, "bin")) => {
                let p = tile_path(r, "dem", k, "bin");
                Dem::parse(&std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?)?
            }
            _ => Dem::flat(0.0, 0),
        };
        let water = terrain::water_image(&dem.water, dem.m);
        (Arc::new(dem), k, Some(water))
    } else {
        let (d, dk) = inherited.ok_or("tile has no height data and no ancestor with any")?;
        (d, dk, None)
    };
    let image = match &root {
        Some(r) if !missing(&tile_path(r, "img", k, "jpg")) => {
            let p = tile_path(r, "img", k, "jpg");
            let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            let rgb = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
                .map_err(|e| format!("{}: {e}", p.display()))?
                .to_rgba8();
            let (w, h) = rgb.dimensions();
            terrain::color_image(rgb.into_raw(), w, h, false)
        }
        _ => terrain::placeholder_image(k),
    };
    let mesh = mesh::build(k, &dem, dem_key, &airports);
    Ok(Loaded { mesh, image, water, dem, dem_key })
}

fn finish_loads(
    mut commands: Commands,
    mut cache: ResMut<TileCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
    detail: Res<DetailTextures>,
) {
    let mut spawned = 0;
    let keys: Vec<TileKey> = cache.entries.iter().filter(|(_, e)| matches!(e.slot, Slot::Loading(_))).map(|(k, _)| *k).collect();
    for k in keys {
        if spawned >= MAX_SPAWNS_PER_FRAME {
            break;
        }
        let Some(Entry { slot: Slot::Loading(task), .. }) = cache.entries.get_mut(&k) else { continue };
        let Some(result) = check_ready(task) else { continue };
        spawned += 1;
        let loaded = match result {
            Ok(l) => l,
            Err(e) => {
                warn!("tile {}: {e}", k.path());
                cache.entries.get_mut(&k).unwrap().slot = Slot::Failed(std::time::Instant::now());
                continue;
            }
        };
        // water comes from whichever tile owns the height grid (this one, or an ancestor already loaded)
        let water = match loaded.water {
            Some(img) => images.add(img),
            None => match cache.ready(loaded.dem_key) {
                Some(r) => r.water.clone(),
                None => images.add(terrain::water_image(&loaded.dem.water, loaded.dem.m)),
            },
        };
        let (u0, v0, s) = k.rect_in(loaded.dem_key);
        let m = loaded.mesh;
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, m.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, m.normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, m.uv0);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, m.uv1);
        mesh.insert_indices(Indices::U32(m.indices));
        let material = materials.add(TerrainMaterial {
            base: terrain::base_material(images.add(loaded.image)),
            extension: TerrainExt {
                params: TerrainParams { water_rect: Vec4::new(u0 as f32, v0 as f32, s as f32, s as f32), ..detail.params },
                water: water.clone(),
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
        cache.entries.get_mut(&k).unwrap().slot = Slot::Ready(Ready {
            entity,
            dem: loaded.dem,
            dem_key: loaded.dem_key,
            water,
            center: m.center,
            radius: m.radius,
        });
    }
}

struct Walk<'a> {
    cache: &'a TileCache,
    manifest: &'a Manifest,
    origin: &'a RenderOrigin,
    frustum: Option<&'a Frustum>,
    cam: DVec3,
    focus: (f64, f64),
    k_px: f64,
    draw: Vec<TileKey>,
    touch: Vec<TileKey>,
    want: Vec<(TileKey, f64)>,
}

impl Walk<'_> {
    fn visit(&mut self, k: TileKey) {
        self.touch.push(k);
        let Some(t) = self.cache.ready(k) else {
            self.want.push((k, 0.0));
            return;
        };
        if self.manifest.has_children(k) && self.should_split(k, t) {
            let kids = k.children();
            let mut all = true;
            for c in kids {
                if self.cache.ready(c).is_none() {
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
            return true; // always the sharpest ground under the jet (it's what the physics touches)
        }
        let d = (self.cam.distance(t.center) - t.radius).max(1.0);
        if let Some(f) = self.frustum {
            let c = self.origin.local(t.center);
            if !f.intersects_sphere(&Sphere { center: Vec3A::from(c), radius: t.radius as f32 }, false) {
                return false;
            }
        }
        let texel = k.size_deg() * 111_132.0 / IMG_SIZE;
        texel * self.k_px / d > SPLIT_PX
    }
}

#[allow(clippy::too_many_arguments)]
fn select_tiles(
    mut commands: Commands,
    mut cache: ResMut<TileCache>,
    source: Res<TileSource>,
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
    cache.frame += 1;
    let frame = cache.frame;
    let fg = geo::from_ecef(focus.0);
    let (draw, touch, mut want) = {
        let mut w = Walk {
            cache: &cache,
            manifest: &source.manifest,
            origin: &origin,
            frustum: frusta.iter().next(),
            cam: view.ecef,
            focus: (fg.lat, fg.lon),
            k_px: view.height_px as f64 / (2.0 * (view.fov_y as f64 * 0.5).tan()),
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
        if let Some(e) = cache.entries.get_mut(k) {
            e.last_used = frame;
        }
    }

    // start loads: coarse first, then nearest
    want.sort_by(|a, b| a.0.z.cmp(&b.0.z).then(a.1.total_cmp(&b.1)));
    let mut in_flight = cache.entries.values().filter(|e| matches!(e.slot, Slot::Loading(_))).count();
    let pool = AsyncComputeTaskPool::get();
    let airports = cache.airports.clone();
    for (k, _) in want {
        if in_flight >= MAX_IN_FLIGHT {
            break;
        }
        match cache.entries.get(&k) {
            Some(Entry { slot: Slot::Failed(at), .. }) if at.elapsed() >= RETRY => {
                cache.entries.remove(&k);
            }
            Some(_) => continue,
            None => {}
        }
        let own = source.manifest.has_dem(k);
        let inherited = if own {
            None
        } else {
            k.parent().and_then(|p| cache.ready(p)).map(|r| (r.dem.clone(), r.dem_key))
        };
        let root = source.root.clone();
        let airports = airports.clone();
        let task = pool.spawn(async move { load(k, root, own, inherited, airports) });
        cache.entries.insert(k, Entry { slot: Slot::Loading(task), last_used: frame });
        in_flight += 1;
    }

    // show what we drew, hide the rest
    let now: HashSet<TileKey> = draw.into_iter().collect();
    for k in cache.drawn.difference(&now) {
        if let Some(r) = cache.ready(*k)
            && let Ok(mut v) = vis.get_mut(r.entity)
        {
            v.set_if_neq(Visibility::Hidden);
        }
    }
    for k in &now {
        if let Some(r) = cache.ready(*k)
            && let Ok(mut v) = vis.get_mut(r.entity)
        {
            v.set_if_neq(Visibility::Visible);
        }
    }
    cache.drawn = now;

    // evict: stale loads, and the least recently used tiles once over budget
    let stale: Vec<TileKey> = cache
        .entries
        .iter()
        .filter(|(_, e)| !matches!(e.slot, Slot::Ready(_)) && e.last_used + 120 < frame)
        .map(|(k, _)| *k)
        .collect();
    for k in stale {
        cache.entries.remove(&k);
    }
    let ready = cache.entries.values().filter(|e| matches!(e.slot, Slot::Ready(_))).count();
    if ready > MAX_TILES {
        let mut old: Vec<(u64, TileKey)> = cache
            .entries
            .iter()
            .filter(|(_, e)| matches!(e.slot, Slot::Ready(_)) && e.last_used + 2 < frame)
            .map(|(k, e)| (e.last_used, *k))
            .collect();
        old.sort();
        for (_, k) in old.into_iter().take(ready - MAX_TILES) {
            if let Some(Entry { slot: Slot::Ready(r), .. }) = cache.entries.remove(&k) {
                commands.entity(r.entity).despawn();
            }
        }
    }
}
