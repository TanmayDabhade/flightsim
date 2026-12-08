# F-16C Fighting Falcon — revised game asset

An original, reference-refined exterior model with representative USAF markings. This revision rebuilds the airframe around the F-16's silhouette: blended shoulders, thin swept wings, a lower frameless bubble canopy with an aft bow, a flattened chin intake, swept fin, and shorter landing gear.

## Files

| File | Use |
| --- | --- |
| `F16C_Refined.blend` | Editable source, packed textures, named parts, rig, animation actions and preview studio |
| `F16C_Refined_LOD0.glb` | Main game interchange asset with embedded PBR textures and animations |
| `F16C_Refined_LOD0.fbx` | Skeletal FBX export with embedded texture files |
| `F16C_Refined_LOD1.glb` | Reduced geometry for middle viewing distances |
| `F16C_Refined_LOD2.glb` | Reduced geometry for distant aircraft |
| `F16C_Refined_Collision.glb` | Four simple collision proxy boxes; configure them in your engine |
| `textures/` | Authored base color, normal and roughness maps |
| `previews/` | Renders of the actual delivered mesh |
| `source/` | Reproducible Blender builder, texture generator and validation scripts |

## Content and scale

- Full external visual loadout: two AIM-120-style missiles, two AIM-9-style missiles, two 2,000 lb class bombs, two wing fuel tanks, a centerline pod and a targeting pod. Stores are separate named meshes and joints.
- Detailed deployed tricycle gear, tires, hubs, struts, braces, hoses, gear doors and landing lights.
- Basic cockpit with reclined seat, side consoles, right side stick, displays, HUD, smoked canopy and aft bow. Intended for exterior views rather than a first-person simulator cockpit.
- Segmented open exhaust, ventral fins, tailhook, antennas, navigation lights, static wicks and authored panel/stencil textures.
- Source units: **meters**, **−X forward**, **+Y right**, **+Z up**. Ground contact is approximately Z = 0 with gear down. glTF converts to its standard Y-up convention; Blender re-import restores the source orientation.
- Overall modeled length: **15.06 m**, including nose probe and tail receiver. Height: **4.88 m**. Nominal clean wingspan: approximately **9.96 m**. Loaded width including missile fins: approximately **10.32 m**.
- The length and clean-span targets use the fact sheet's imperial measurements converted consistently: 49 ft 5 in = 15.0622 m; 32 ft 8 in = 9.9568 m. The pasted fact sheet's rounded metric values differ from these conversions.

## Geometry and animation

| Export | Triangles | Mesh objects | Bones |
| --- | ---: | ---: | ---: |
| LOD0 | 93,636 | 32 | 32 |
| LOD1 | 42,145 | 32 | 32 |
| LOD2 | 15,933 | 32 | 32 |

Nineteen materials are used. Detail levels retain the same skeleton and clips. Each part has rigid, normalized weights. Choose LOD distances for your camera and performance budget; the files are separate so they do not import as overlapping copies.

| Clip | Duration at 30 fps | Behavior |
| --- | --- | --- |
| `Gear_Retract` | 2 seconds | Gear down at frame 1; gear up at frame 61. Reverse playback to extend. |
| `Canopy_Open` | 1 second | Closed at frame 1; raised at frame 31. |
| `Control_Surfaces` | 2 seconds | Demonstration sweep of stabilators, flaperons, leading-edge flaps and rudder. |
| `Speedbrakes_Open` | 1 second | Opens the two pairs of aft brake leaves. |

Animations are illustrative rigid motions. They are not a mechanically exact linkage simulation. For independent controls in a game, drive named joints or use masked animation layers: the demonstration actions key every joint and should not be blended unmasked.

## Import notes

- **Blender:** open the `.blend`; the aircraft is in `F16C_GAME_ASSET`. `PREVIEW_STUDIO` contains only render helpers. Collision proxies are in their own hidden collection.
- **Unreal:** import the FBX as a skeletal mesh with animation import enabled. Rebuild PBR materials from the supplied maps if the FBX importer does not preserve them. In particular, set the canopy's transparency in the engine material. Attach and configure collision proxies separately. The UCX names are labels, not a promise of automatic skeletal collision setup.
- **Unity / Godot / other engines:** use a supported glTF importer for GLB, or FBX where appropriate. Check the converted forward direction before attaching flight controls. The package provides appearance and animation; your project supplies flight physics, weapons logic and audio.
- Store objects are named `F16C_Store_Tip_L/R`, `F16C_Store_Outer_L/R`, `F16C_Store_Bomb_L/R`, `F16C_Store_Tank_L/R`, `F16C_Store_Center` and `F16C_Targeting_Pod`. Their supporting pylons remain on the airframe when the store mesh is hidden or detached.
- Named rig-level helper objects: `Socket_Exhaust`, `Socket_Camera`, and `Socket_Nose`. Convert these to your engine's attachment system as needed.

## Validation

The GLB and FBX were imported back into Blender 4.0.2. Both retained 32 asset mesh objects, the 32-bone rig and all four animation clips. A vertex-position check confirmed that the exported nose wheel moves between the gear-down and gear-up poses.

All three GLB detail levels were checked for finite position/normal/UV data, valid index ranges, normalized skin weights, embedded images, increasing animation timestamps and zero-area triangles. The reports are included as JSON. Engine-specific material appearance and animation blending still need to be checked in the destination project.

## References and scope

The supplied USAF fact sheet guided the scale and visual loadout. Exterior shape was compared against the USAF-origin three-view drawing and photographs linked through Wikimedia Commons, plus the user's Wikipedia reference:

- [F-16 Fighting Falcon — Wikipedia](https://en.wikipedia.org/wiki/General_Dynamics_F-16_Fighting_Falcon)
- [USAF-origin F-16 three-view drawing](https://commons.wikimedia.org/wiki/File:General_Dynamics_F-16_Fighting_Falcon_3-view_line_drawing.svg)
- [USAF F-16C photograph, June 2008](https://commons.wikimedia.org/wiki/File:F-16_June_2008.jpg)
- [USAF F-16 CJ photograph](https://commons.wikimedia.org/wiki/File:F-16_CJ_Fighting_Falcon.jpg)
- [F-16C overhead photograph](https://commons.wikimedia.org/wiki/File:F-16C_Fighting_Falcon.JPEG)

Reference photographs are not embedded in the textures or distributed in the package. Geometry, UV layouts, texture maps and scripts were authored for this asset. The markings are representative, not a documented recreation of one serial number. This is an artistic exterior approximation, not an exact engineering replica or a flight-simulator-grade cockpit.

## Rebuild

Tested with Blender 4.0.2. The texture generator needs Python, Pillow and NumPy. Set its font paths to locally installed DejaVu fonts if rebuilding on another computer.

```sh
python source/make_textures.py
blender --background --threads 8 --python source/build_refined.py
python source/validate_asset.py
blender --background --python source/check_imports.py
```

For faster geometry previews, append `-- --draft` to the builder command. This skips exports and produces draft views. The builder uses CPU Cycles with denoising disabled so it does not require an OpenImageDenoise-enabled Blender build.
