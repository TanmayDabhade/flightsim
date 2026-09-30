# Bevy port, piece 1: globe foundation

Date: 2026-09-30. Branch: `feat/bevy-globe`. Status: approved in conversation, build started.

## Goal

A native macOS app (Bevy 0.19.1, rendering through wgpu on Metal) in which you fly the jet over the San Francisco
Bay Area on a round Earth: real elevation, real aerial imagery around the Bay, sharp at pattern altitude, and a
coarse but complete globe everywhere else so the horizon never ends in a void. Solo play only; no networking.

This is piece 1 of 5. Later pieces: (2) real airports from OurAirports + OSM, the carrier, ground handling;
(3) cockpit and HUD; (4) game layer: menu, taxi routing, ATC, flight bag, flaps, fuel, sound; (5) parity with the
JS version, then remove the JS/Tauri code.

## Success criteria

- The startup log reports the wgpu adapter with `backend: Metal`, on the discrete GPU.
- The Bay shoreline, Mt Tamalpais and the peninsula hills are recognisable and line up with Infinite Flight.
- No cracks between tiles, no holes while tiles load, no distracting popping at cruise speed.
- Steady 60 fps on the user's 2019 MacBook Pro (i9, AMD dGPU) at about 1080p.
- The app is small; tile data is a separate folder of roughly 1–3 GB for the Bay Area.

## Layout

```
game/                 Bevy app (Cargo crate `circuit`)
  assets/shaders/     WGSL: terrain material
  assets/textures/    CC0 detail textures (fetched by tools/fetch_textures.py)
  src/geo.rs          WGS84 ellipsoid, geodetic <-> ECEF, local east/north/up frames      (pure, tested)
  src/origin.rs       floating render origin, 64-bit world positions, rebasing
  src/tiles/          quadtree keys, tile file format, mesh building, selection, streaming
  src/terrain.rs      terrain material (ExtendedMaterial on StandardMaterial)
  src/sky.rs          sun, atmosphere, exposure, post-processing
  src/flight.rs       port of src/flight.js                                                 (pure, tested)
  src/sim.rs          fixed 60 Hz step, local flight frame, ground contact, crash / restart
  src/jet.rs, geom.rs jet model, port of jet.js / geom.js
  src/camera.rs       chase camera
  src/input.rs        keyboard -> input struct
tools/tilegen/        Python (rasterio/GDAL) tile generator, run once by the user
tiles/                generated output (git-ignored)
```

## Coordinates and precision

- Earth is the WGS84 ellipsoid, and the ellipsoid surface is treated as mean sea level. Source elevations (MSL)
  are placed directly on it. This is off from the real geoid by ~30 m around SF but consistent everywhere, and
  altitude reads as MSL.
- World positions are `DVec3` ECEF. Bevy renders in `f32` relative to a **render origin**: an ECEF point plus
  its local frame, mapped as Bevy +X = east, +Y = up, −Z = north. When the camera target is more than 5 km from
  the origin, the origin moves to it and every render transform is recomputed from 64-bit positions.
- Tile vertices are stored relative to the tile's centre, in ECEF axes; the tile's `Transform` carries the
  rotation ECEF→Bevy and the (f64-computed) offset from the origin.
- The atmosphere entity's `GlobalTransform` is placed `inner_radius` below the origin along local up, so its
  sphere matches sea level locally. Updated on every rebase.

## Tile scheme and file format

Geographic quadtree (EPSG:4326), as in Cesium: level `z` has `2^(z+1)` columns across longitude −180..180 and
`2^z` rows across latitude 90..−90; row 0 is the north edge. Tile `(z, x, y)` spans
`lon_w = −180 + x·360/2^(z+1)`, `lat_n = 90 − y·180/2^z`, width `180/2^z` degrees both ways.

Output tree (`tiles/`):

- `manifest.json`: `{"format": 1, "height_max_level": 13, "areas": [{"name", "bounds": [w, s, e, n],
  "min_level", "max_level"}], "global_max_level": 5}`. A tile exists iff it is at level ≤ `global_max_level`, or
  it intersects an area's bounds with `min_level ≤ z ≤ max_level`.
- `img/{z}/{x}/{y}.jpg`: 512×512 RGB JPEG, pixel-is-area, covering the tile exactly; row 0 north.
- `dem/{z}/{x}/{y}.bin`, only for `z ≤ height_max_level`: little-endian
  - magic `b"CTD1"`, `u16` height grid size `N = 65`, `u16` water grid size `M = 128`
  - `N·N` `u16` heights, row-major from the north-west corner, samples **on** the tile corners and edges
    (neighbours share edge samples); metres = `v · 0.25 − 1000`
  - `M·M` `u8` water fraction (0 = land, 255 = water), pixel-is-area.

Tiles deeper than `height_max_level` take heights and water from their nearest ancestor with a `dem` file,
bilinearly, over the matching sub-rectangle. Water heights are clamped to ≥ 0 in the generator so the sea surface
is flat at sea level.

## Data sources (all free)

| Layer | Area | Source |
|---|---|---|
| imagery | Bay Area: core 50×50 km around KSFO/SF at level 15 (~1.2 m/px), rest of ~150×150 km at level 14 | NAIP, via Microsoft Planetary Computer (STAC, COG) |
| imagery | everywhere, levels 0–5 | NASA Blue Marble Next Generation (500 m) |
| elevation + water | Bay Area 1° cells, levels 6–13 | Copernicus DEM GLO-30 + its water-body mask (AWS open data) |
| elevation | everywhere, levels 0–5 | NOAA ETOPO 2022, 60 arc-seconds |

Imagery inside the areas is built bottom-up: area tiles at their max level are sampled from NAIP (NAIP nodata is
filled from Blue Marble); area tiles above that are 2×2 downsampled from their children. Heights are sampled
directly per tile from the matching source with averaging. Licences are verified and recorded in
`tools/tilegen/SOURCES.md` before the data is used.

## Tile selection and streaming

- Each frame, walk the quadtree from the two roots. Cull tiles outside the view frustum or below the horizon
  (bounding sphere against the horizon plane). Split a tile when its projected error exceeds ~2 px and its
  children exist. Error = max(geometric error of the height grid, imagery texel size); geometric error below
  `height_max_level` is taken as 0 (heights are interpolated from the ancestor).
- The tiles containing the jet's ground point are always refined to the deepest available level.
- Loading (file read, JPEG decode, mesh build) runs on Bevy's async task pools. The main thread spawns at most a
  few finished tiles per frame. A parent stays drawn until all four children are ready: no holes.
- An LRU cache keeps a few hundred decoded tiles.
- Skirts hang from every tile edge to hide cracks between levels. No geomorphing yet; add later if popping shows.

## Rendering

- Forward rendering, HDR, `Tonemapping::AcesFitted`, `Bloom::NATURAL`, `Exposure` tuned for
  `lux::RAW_SUNLIGHT`, SMAA (history-free, so an origin rebase can't ghost).
- `Atmosphere::earth` with `AtmosphereSettings` on the camera (sky + aerial perspective) and
  `AtmosphereEnvironmentMapLight` for ambient light and reflections.
- Sun: fixed afternoon position defined in ECEF, re-expressed on every rebase. Cascaded shadows out to ~20 km.
- Terrain material: `ExtendedMaterial<StandardMaterial, TerrainExt>`. The base colour is the tile imagery. Near
  the camera (fading out by ~2 km) a CC0 detail texture modulates the imagery's luminance and adds normal detail;
  rock replaces ground detail on steep slopes. Detail UVs come from per-vertex metric coordinates reduced modulo
  a fixed period per tile, so they are continuous across tiles and exact in f32. Where the water mask says water,
  the shader switches to water: low roughness, animated normals, sky reflections.

## Simulation

- `flight.js` is ported unchanged in behaviour (air step, fly-by-wire turn compensation, systems easing), minus
  flaps UI and ground roll, which arrive in pieces 2 and 4.
- It runs in `FixedUpdate` at 60 Hz in a local flat frame anchored near the jet (Y up, −Z north). When the jet is
  more than 5 km from the anchor, the frame is re-anchored and velocity, attitude and position are rotated into
  it. Gravity is along local −Y of the current frame (the frame follows the jet, so gravity tracks the curved
  Earth).
- Rendering interpolates between the last two fixed steps.
- Ground contact: terrain height under the jet, bilinear from the deepest loaded height grid. Contact = crash;
  R restarts at the spawn point (in the air, 1,500 m over the Bay, heading north-west).

## Controls (piece 1)

W/S or ↑/↓ pitch, A/D or ←/→ roll, Z/X rudder, E or Shift / Q throttle up / down, G gear, R restart,
F fullscreen, C toggles chase / free-look orbit.

## Testing

I don't run cargo (user rule), so code is checked against the Bevy 0.19.1 source and written to be verifiable:

- Rust unit tests for `geo`, tile keys, the `.bin` reader, mesh building and the flight model (straight-and-level
  trim, climb, turn, stall behaviour against values from the JS model). The user runs `cargo test`.
- Python tests for the tile scheme and the `.bin` writer; a small fixture tile written by Python is read by a
  Rust test, so the two sides can't drift.
- Each milestone ends with an exact command for the user to run and what to look for.

## Milestones

1. **Skeleton**: crate, window, Metal adapter log, atmosphere and sun, floating origin, free camera, tile
   selection over a data-less ellipsoid (flat-coloured tiles). Proves rendering, LOD and precision.
2. **Global data**: tilegen global pass (Blue Marble + ETOPO), streaming real tiles from disk.
3. **Bay Area**: tilegen NAIP + Copernicus pass, water mask, terrain material with detail textures.
4. **Flying**: flight model port, jet model, chase camera, fixed-step sim, ground contact, crash / restart.
