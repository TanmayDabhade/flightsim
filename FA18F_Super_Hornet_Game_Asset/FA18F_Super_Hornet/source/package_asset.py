"""Package the validated asset, source and final previews without draft files."""
from pathlib import Path
import hashlib
import json
import zipfile

BASE = Path(__file__).resolve().parents[1]
OUTPUT = BASE.parent / 'FA18F_Super_Hornet_Game_Asset.zip'

files = [BASE / name for name in [
    'README.md', 'FA18F_SuperHornet.blend', 'FA18F_SuperHornet_LOD0.fbx',
    'FA18F_SuperHornet_LOD0.glb', 'FA18F_SuperHornet_LOD1.glb',
    'FA18F_SuperHornet_LOD2.glb', 'FA18F_Collision.glb',
    'asset_stats.json', 'validation_report.json', 'import_validation.json',
    'pose_validation.json',
]]
files += sorted((BASE / 'textures').glob('*.png'))
files += [BASE / 'source' / name for name in [
    'build_super_hornet.py', 'finish_asset.py', 'make_textures.py',
    'validate_asset.py', 'check_imports.py', 'render_checks.py', 'package_asset.py',
]]
files += [BASE / 'previews' / ('FA18F_' + name + '.png') for name in [
    'Hero_Final', 'Rear_Final', 'Top', 'Front', 'Side', 'Gear_Up',
    'Wings_Folded', 'Cockpit_Open',
]]
for path in files:
    assert path.is_file() and path.stat().st_size > 0, str(path)
imports = json.loads((BASE / 'import_validation.json').read_text())
assert all(imports[k]['import_succeeded'] for k in ['glb', 'fbx'])
poses = json.loads((BASE / 'pose_validation.json').read_text())
assert all(k in poses for k in ['Canopy', 'Tailhook', 'Store_Tip_L', 'Wheel_Main_R'])

manifest = {
    'asset': 'F/A-18F Super Hornet game asset',
    'variant': 'Two-seat F/A-18F',
    'files': [{
        'path': str(path.relative_to(BASE)),
        'bytes': path.stat().st_size,
        'sha256': hashlib.sha256(path.read_bytes()).hexdigest(),
    } for path in files],
}
manifest_path = BASE / 'package_manifest.json'
manifest_path.write_text(json.dumps(manifest, indent=2) + '\n')
with zipfile.ZipFile(OUTPUT, 'w', zipfile.ZIP_DEFLATED, compresslevel=6) as archive:
    for path in files + [manifest_path]:
        archive.write(path, 'FA18F_Super_Hornet/' + str(path.relative_to(BASE)))
with zipfile.ZipFile(OUTPUT) as archive:
    assert archive.testzip() is None
    assert len(archive.namelist()) == len(files) + 1
print(json.dumps({'path': str(OUTPUT), 'bytes': OUTPUT.stat().st_size,
                  'files': len(files) + 1,
                  'sha256': hashlib.sha256(OUTPUT.read_bytes()).hexdigest()}, indent=2))
