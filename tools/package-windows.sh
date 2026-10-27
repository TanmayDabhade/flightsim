#!/bin/sh
# Makes dist-windows/Circuit-windows.zip: the latest Windows build from GitHub Actions plus the local tiles/.
#   tools/package-windows.sh            # latest successful build on the current branch
#   tools/package-windows.sh main       # ...on another branch
#   NO_TILES=1 tools/package-windows.sh # small zip without terrain
set -eu
cd "$(dirname "$0")/.."

branch=${1:-$(git branch --show-current)}
run=$(gh run list --workflow windows.yml --branch "$branch" --status success --limit 1 \
    --json databaseId --jq '.[0].databaseId // empty')
if [ -z "$run" ]; then
    echo "No successful Windows build on '$branch' yet. Push, or start one with:"
    echo "  gh workflow run windows.yml --ref $branch"
    exit 1
fi

out=dist-windows
rm -rf "$out"
mkdir -p "$out"
echo "Downloading build from run $run..."
gh run download "$run" --name Circuit-windows --dir "$out/Circuit"

if [ -z "${NO_TILES:-}" ]; then
    if [ -f tiles/manifest.json ]; then
        # zip follows symlinks, so this adds the tiles without copying 1.8 GB first
        ln -s "$PWD/tiles" "$out/Circuit/tiles"
    else
        echo "warning: no tiles/manifest.json here; the zip will fly over the placeholder globe"
    fi
fi

echo "Zipping (tiles make this take a minute)..."
(cd "$out" && zip -qr Circuit-windows.zip Circuit)
rm -rf "$out/Circuit"
ls -lh "$out/Circuit-windows.zip"
