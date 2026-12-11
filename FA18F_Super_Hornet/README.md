# F/A-18F Super Hornet — game asset

Original exterior model of the two-seat F/A-18F Super Hornet, built using the supplied aircraft data and public photographs. Includes a representative U.S. Navy VFA-103-inspired gray, charcoal and yellow livery. It is an artistic game model, not a documented recreation of one specific aircraft or a first-person simulator cockpit.

## Start here

- Open `FA18F_SuperHornet.blend` to edit the source model, materials, named rigid parts and animations. Textures are packed into the file.
- Import `FA18F_SuperHornet_LOD0.glb` for a self-contained model with PBR textures and seven skeletal animation clips.
- Use `FA18F_SuperHornet_LOD0.fbx` where your engine workflow prefers FBX. Material reconstruction may be necessary; the texture PNGs are supplied separately.
- The LOD1 and LOD2 GLBs contain reduced geometry with the same skeleton and animations. Choose one detail level or configure engine LOD switching; importing all three together will create overlapping aircraft.
- `FA18F_Collision.glb` contains simple proxy boxes. Configure collision separately in your engine; these are not a detailed flight-physics collision hull.
- `previews/` contains renders of the actual delivered model.
- `source/` contains the reproducible mesh builder, texture generator, export checks and preview scripts.

## Airframe and detail

The model uses the supplied **18.31 m length**, **13.62 m nominal clean span**, and **4.88 m height** as dimensional targets. Wingtip stores extend beyond the clean airframe. Exact exported bounds and mesh counts are recorded in the included JSON reports.

Modeled features include the broad leading-edge root extensions, two rectangular caret intakes with dark recessed ducts, twin engine housings and separate segmented exhausts, outward-canted vertical fins, rudders, stabilators, leading-edge flaps, inner trailing flaps and outer ailerons. The outer wings fold together with their launch rails and attached wingtip missiles.

The cockpit has two seats, instrument panels, side consoles, controls, HUD, fixed windscreen and a separate lifting tandem canopy. The carrier gear includes two nose wheels, two main wheels, struts, braces, brake hoses, gear doors, a launch bar and an arresting hook. A starboard refueling probe is a separate animated part.

## Visual loadout

All eleven external station positions are occupied in this representative configuration:

| Stations | Visual store |
| --- | --- |
| Two wingtips | Two AIM-9X-style infrared missiles |
| Two outer wing pylons | Two AIM-120-style radar missiles |
| Two middle wing pylons | Two JDAM-style 2,000 lb class bombs |
| Two inner wing pylons | Two 480-gallon-style fuel tanks |
| Centerline | One fuel tank |
| Right fuselage station | One AIM-120-style missile |
| Left fuselage station | One ATFLIR-style targeting pod |

This is a full visual configuration, not a certified maximum-weight or operational loadout. Each store is a separate mesh and joint so a game can hide, detach or replace it. Supporting underwing pylons belong to the main airframe and remain when a store is removed. The wing pylons and their attached stores have a slight outward toe angle.

## Animation clips

The timeline is 30 fps. The default rest pose has gear down, wings spread, canopy closed, hook raised and probe stowed.

| Clip | Frames | Behavior |
| --- | --- | --- |
| `Gear_Retract` | 1–61 | Retracts the four wheels and their struts; closes the gear doors |
| `Canopy_Open` | 1–31 | Raises the main tandem canopy; windscreen stays fixed |
| `Wing_Fold` | 1–61 | Raises both outer wings with their rails and wingtip stores |
| `Tailhook_Down` | 1–31 | Lowers the arresting hook |
| `Refuel_Probe_Extend` | 1–31 | Swings the refueling probe outward |
| `Launch_Bar_Down` | 1–31 | Lowers the nose-gear launch bar |
| `Control_Surfaces` | 1–61 | Demonstrates stabilators, rudders, leading-edge flaps, trailing flaps and ailerons |

Reverse playback to return a clip to its starting pose. These are simplified rigid animation paths, not exact mechanical linkage simulations. Each demonstration action keys every joint. To combine states such as gear down plus folded wings plus open canopy, use joint masks, additive layers configured in your engine, or drive the named bones directly; do not blend full-body actions unmasked.

## Coordinate system and import

Source units are **meters**. Blender axes are **−X forward, +Y starboard, +Z up**. With the gear down, tires touch approximately Z = 0. glTF exports convert to standard Y-up coordinates. Check your engine's converted forward direction before attaching flight controls.

The source has three collections: `FA18F_GAME_ASSET`, `COLLISION_PROXIES`, and `PREVIEW_STUDIO`. The game exports contain only the aircraft rig, meshes and attachment helpers. Studio floor, cameras, lights and collision proxies are excluded from the visual exports.

Named helper objects are `Socket_Pilot`, `Socket_WSO`, `Socket_Nose`, `Socket_Exhaust_L` and `Socket_Exhaust_R`. They are rig-level empties; convert them to your engine's socket system as needed.

For Unreal, import FBX as a skeletal mesh with animations enabled, then assign the supplied maps to engine materials. For Godot, Unity or other engines, use their supported GLB/FBX import workflow. Glass transparency, normal-map interpretation, LOD distances, collision and animation blending should be checked in the actual game project. Flight dynamics, weapons behavior, sound and particle effects are supplied by the game.

## Textures and materials

Five authored PBR sets: Fuselage, AirframePlain, Wings, Tail and Stores. Each supplies base color, tangent-space normal and roughness maps. Additional shader materials cover glass, tires, metal, landing gear, cockpit, stores and lights. The fin graphics and panel/stencil textures were authored for this model; reference photographs are not embedded as textures.

## Geometry budget

| Detail level | Triangles | Mesh parts | Skeleton joints |
| --- | ---: | ---: | ---: |
| LOD0 | 120,832 | 45 | 45 |
| LOD1 | 54,366 | 45 | 45 |
| LOD2 | 20,490 | 45 | 45 |

These counts include the complete visible loadout, cockpit and landing gear. There are 20 materials. The separate collision proxy contains five boxes and 60 triangles. LODs retain the same named parts and animation clips; material slots and part counts have not been merged into a single draw call.

## Validation and limits

The package includes `asset_stats.json`, `validation_report.json`, `import_validation.json` and `pose_validation.json`. These record exported counts, buffer/index checks, texture embedding, normalized skin weights, animation availability, round-trip import results and selected pose bounds.

All three visual GLBs passed the included geometry and buffer checks with zero degenerate triangles. LOD0 GLB and FBX re-imported into Blender with 45 mesh parts, 45 bones and all seven actions. Imported GLB gear motion moved the nose-wheel vertices as expected. Gear-up, folded-wing, open-canopy and lowered-hook pose checks passed; the preview images were rendered from the delivered Blender model.

The cockpit, stores and mechanisms are simplified for exterior game views. Small parts use rigid weights, and some separate surfaces intersect by design. Engine-specific integration still requires project-level testing.

## References

- The user's supplied *Boeing F/A-18E/F Super Hornet* article and its stated exterior dimensions, airframe changes and hardpoint list.
- [Boeing Super Hornet / Growler overview](https://www.boeing.com/defense/fighters-and-bombers/fa-18-super-hornet-and-ea-18-growler), used to cross-check overall scale and configuration.
- [Super Hornet article and linked Navy photographs](https://en.wikipedia.org/wiki/Boeing_F/A-18E/F_Super_Hornet).
- [Three-view silhouette drawing](https://commons.wikimedia.org/wiki/File:F18_schem_02.gif), public-domain drawing by Milesapundziev, used for visual comparison.
- [U.S. Navy landing photograph](https://commons.wikimedia.org/wiki/File:US_Navy_070204-N-7780S-106_An_F-A-18F_Super_Hornet_assigned_to_the.jpg).
- [U.S. Navy underside photograph](https://commons.wikimedia.org/wiki/File:FA-18F-USN-RedRippers-20070406.jpg).

The package includes original geometry, textures and source scripts. It does not include the downloaded reference photographs or the full reference article.

## Rebuild

Built and checked with Blender 4.3.2. Texture generation and buffer validation require Python with Pillow and NumPy. The generator uses installed DejaVu fonts; adjust its font paths for your computer if needed.

```sh
python source/make_textures.py
blender --background --threads 8 --python source/build_super_hornet.py
python source/validate_asset.py
blender --background --python source/check_imports.py
blender --background --python source/render_checks.py
python source/package_asset.py
```

For a faster geometry pass, append `-- --draft` to the build command. CPU Cycles rendering has denoising disabled for compatibility with Blender builds that omit OpenImageDenoise.
