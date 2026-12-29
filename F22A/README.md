# F-22A Raptor — animated game asset

Original exterior model of the single-seat F-22A Raptor, built from public dimensional references and USAF three-view drawings. The gray camouflage, low-visibility insignia, FF tail codes and serial markings form a representative USAF-inspired finish, not a documented recreation of one specific airframe.

## Start here

- Open `F22A_Raptor.blend` for the editable model, rigid skeletal rig, packed textures and preview studio.
- Import `F22A_Raptor_LOD0.glb` for a self-contained model with PBR maps and eight animation clips.
- `F22A_Raptor_LOD0.fbx` provides an alternative skeletal export. The original texture PNGs are included for material reconstruction in your engine.
- `F22A_Raptor_LOD1.glb` and `F22A_Raptor_LOD2.glb` contain reduced geometry with the same skeleton and actions. Choose a detail level or configure LOD switching; importing all three together will overlap the models.
- `F22A_Collision.glb` contains five simple box proxies. Configure collision in your engine separately.
- `previews/` contains renders of the delivered geometry, including closed bays, open bays, retracted gear and an open cockpit.
- `source/` contains the procedural mesh builder, texture generator, exporters, validation scripts and package builder.

## Model and scale

The dimensional targets are **18.90 m length, 13.56 m wingspan and 5.08 m height** with the gear down. The source uses meters and **−X forward, +Y starboard, +Z up**. The tire contact plane is approximately Z = 0. glTF converts to standard Y-up coordinates on export; confirm your engine's forward-axis convention when attaching gameplay controls.

The mesh includes the blended fuselage, chined nose, angular recessed intakes, broad diamond wings, separate leading-edge flaps, flaperons/ailerons, canted fins with rudders, stabilators, rectangular nozzles with individual feather panels, a gold-tinted canopy and an exterior-view cockpit with seat, consoles, displays, side stick and HUD.

Three landing wheels have separate mesh parts, with modeled struts, oleos, braces, hoses, hubs, doors and wells. The model also includes an opening refueling receptacle cover and an emergency arrestor hook. Main and side weapons bays are openings in the fuselage with recessed interior surfaces and details.

## Internal visual loadout

| Location | Visual stores | Rig parts |
| --- | --- | --- |
| Main bay | Six AIM-120-style missiles | `Store_Main_L1`–`L3`, `Store_Main_R1`–`R3` |
| Side bays | Two AIM-9-style missiles | `Store_Side_L`, `Store_Side_R` |

Each missile is a separate rigid mesh and bone for hiding, detaching or replacing in a game. The side launch rails extend with their attached missiles during the side-bay animation. The default pose has the bays closed and no external tanks or pylons.

## Animation clips

The source timeline is 30 fps. The default rest pose has gear down, canopy closed, weapons bays closed, nozzles centered, hook raised and refueling cover closed.

| Clip | Frames | Behavior |
| --- | --- | --- |
| `Gear_Retract` | 1–61 | Retracts all three wheels, moves the braces and closes gear doors |
| `Canopy_Open` | 1–31 | Raises the one-piece canopy about its rear hinge |
| `Main_Bay_Open` | 1–31 | Opens both serrated main-bay doors |
| `Side_Bays_Open` | 1–40 | Opens both side-bay doors, then extends the missile rails |
| `Control_Surfaces` | 1–61 | Demonstrates leading edges, trailing controls, rudders and stabilators |
| `Nozzle_Vector` | 1–61 | Demonstrates pitch deflection of both rectangular nozzle assemblies |
| `Refuel_Door_Open` | 1–31 | Opens the dorsal refueling receptacle cover |
| `Tailhook_Down` | 1–31 | Lowers the emergency arrestor hook |

Reverse playback to return to a starting pose. These clips use simplified visual mechanisms. They are not exact reproductions of the aircraft's mechanical linkages or nozzle actuation. Each demonstration action keys the full rig. Use joint masks, properly configured additive layers, or direct bone control when combining states; unmasked full-body clip blending will reset unrelated parts.

## Materials and integration

Three authored PBR texture sets are supplied: **Airframe** (4096 × 4096 color and normal maps), **Tail** (1024 × 1024), and **Stores** (1024 × 512), each with a smaller roughness map. Shader materials supply glass, rubber, alloys, gear enamel, interior finishes and display/light emissions. The atlas is intended for recoloring and modification; some small parts use overlapping or automatically projected UVs. It is not a unique lightmap unwrap.

The Blender collections are `F22A_GAME_ASSET`, `COLLISION_PROXIES` and `PREVIEW_STUDIO`. The game exports exclude the studio and collision proxies. Rig-level attachment empties are `Socket_Pilot`, `Socket_Nose`, `Socket_Exhaust_L` and `Socket_Exhaust_R` in the LOD0 export. Convert these to your engine's socket system as needed.

For Unreal, import FBX as a skeletal mesh with animations enabled and assign engine materials. For other engines, use their supported glTF/FBX importer. Check transparent materials, tangent-space normals, animation blending, LOD switching and collision in your actual game project. This package provides the visual asset; flight dynamics, weapon behavior, sound, UI and effects belong to the game.

## Validation and practical limits

| Detail level | Triangles | Mesh parts | Skeleton joints |
| --- | ---: | ---: | ---: |
| LOD0 | 95,271 | 44 | 44 |
| LOD1 | 42,904 | 44 | 44 |
| LOD2 | 17,137 | 44 | 44 |

The counts include the cockpit, complete internal loadout and undercarriage. There are 19 material slots across the model. The separate collision proxy contains five boxes and 60 triangles.

`asset_stats.json` records the final triangle, mesh, bone and material counts. `validation_report.json` records GLB buffer, index, skin-weight, texture and triangle checks. `import_validation.json` records Blender round-trip imports, animation availability and an imported gear movement check. `pose_validation.json` records selected pose bounds.

All three visual GLBs passed the included buffer checks with zero degenerate triangles, embedded textures and normalized skin weights. LOD0 GLB and FBX re-imported into Blender with all 44 mesh parts, 44 bones and eight clips. The imported GLB nose wheel moves when the gear clip is played. Selected retracted-gear, open-bay, open-canopy and lowered-hook pose checks passed. These checks do not replace integration testing in a specific engine.

The cockpit, stores and mechanisms are simplified for exterior game views. Some separate components intersect by design, and the bay/gear mechanisms use artistic approximations. This is not a first-person study-level cockpit or an engineering CAD model. Lower LODs reduce geometry but retain the same parts and material slots; they do not collapse the aircraft into one draw call.

## References

- [USAF F-22 Raptor fact sheet](https://www.af.mil/About-Us/Fact-Sheets/Display/Article/104506/f-22-raptor/): general dimensions and internal air-to-air loadout.
- [Lockheed Martin product card](https://www.lockheedmartin.com/content/dam/lockheed-martin/aero/documents/f22/F-22-Product-Card.pdf): dimensional cross-check.
- [USAF three-view line drawing](https://commons.wikimedia.org/wiki/File:Lockheed_Martin_F-22A_Raptor_3-view_line_drawing.jpg): primary silhouette reference.
- [NAWDC top orthographic view, Timothy Klanderud / DVIDS](https://www.dvidshub.net/image/9081649/f-22-raptor-top-orthographic-view): additional planform reference.

The geometry, graphics and procedural textures in this package were authored for this asset. Reference photographs and drawings are not included in the package or embedded as textures.

## Rebuild

Built with Blender 4.3.2. Python texture generation and buffer validation require Pillow and NumPy. The texture generator uses a DejaVu font path; adjust it for your machine if needed. CPU Cycles denoising is disabled for compatibility with Blender builds without OpenImageDenoise.

```sh
python source/make_textures.py
blender --background --threads 8 --python source/build_raptor.py -- --no-render
python source/validate_asset.py
blender --background --python source/check_imports.py
blender --background --threads 8 --python source/render_checks.py
python source/package_asset.py
```

For a quicker draft, append `-- --draft` to the build command instead of `-- --no-render`. Draft mode produces the Blender file and draft previews but skips the game exports. `render_checks.py -- --poses-only` checks poses without rendering.
