#!/usr/bin/env python3
"""Download the CC0 detail textures (ambientCG, 1K JPG) into game/assets/textures.

    python3 tools/fetch_textures.py
"""
import io
import pathlib
import subprocess
import zipfile

OUT = pathlib.Path(__file__).resolve().parent.parent / "game" / "assets" / "textures"
SETS = {"ground": "Ground037", "rock": "Rock030"}
MAPS = {"_Color.jpg": "color", "_NormalGL.jpg": "normal"}


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for name, asset in SETS.items():
        url = f"https://ambientcg.com/get?file={asset}_1K-JPG.zip"
        print(f"{name}: {url}")
        # curl rather than urllib: python.org builds on macOS often lack CA certificates
        data = subprocess.run(["curl", "-fsSL", "-A", "circuit-flightsim/0.1", url], check=True, capture_output=True).stdout
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            for member in z.namelist():
                for suffix, kind in MAPS.items():
                    if member.endswith(suffix):
                        dest = OUT / f"{name}_{kind}.jpg"
                        dest.write_bytes(z.read(member))
                        print(f"  -> {dest.relative_to(OUT.parent.parent.parent)}")
    (OUT / "CREDITS.txt").write_text(
        "Detail textures from ambientCG (https://ambientcg.com), CC0 1.0:\n"
        + "".join(f"  {name}: {asset}\n" for name, asset in SETS.items())
    )


if __name__ == "__main__":
    main()
