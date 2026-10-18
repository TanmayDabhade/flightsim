# Airport data sources and credits

`airports.py` writes `tiles/airports.json` (git-ignored, like the terrain tiles) from:

- **OurAirports** (`airports.csv`, `runways.csv`): runway thresholds, widths, displaced thresholds and field
  elevations. Public domain. https://ourairports.com/data/
- **OpenStreetMap** via the Overpass API: taxiway centrelines and widths, apron outlines, and building
  footprints and heights inside each aerodrome boundary. © OpenStreetMap contributors, available under the
  Open Database License (ODbL). https://www.openstreetmap.org/copyright

Raw downloads are cached in `tools/airports/cache/` (git-ignored); delete it to refresh.
