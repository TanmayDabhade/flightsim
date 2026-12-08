# flightsim

**Circuit** — a jet and light-aircraft flight game over a streamed, round Earth, with real San Francisco Bay
Area airports, a tower to talk to, landing scores and multiplayer. The native game lives in `game/` (Rust +
Bevy); the original browser version is in `src/` and `index.html`.

## Run

```sh
cd game
cargo run --release
```

The game opens on the menu: pick an aircraft, an airport and a start (parking, runway or approach), then Fly.
The world loads behind a short loading screen.

## Terrain and airports

Without tiles you fly over a flat placeholder globe with no airports. To build them (Python 3.10+, from the
repo root; on Windows use `python`, elsewhere `python3`):

```sh
python -m pip install -r tools/tilegen/requirements.txt
python tools/tilegen/tilegen.py download        # ~1 GB of source data into tools/tilegen/cache
python tools/tilegen/tilegen.py global          # whole Earth, levels 0-5 (minutes)
python tools/tilegen/tilegen.py bay --quick     # SF Bay Area to level 13: a fast first look
python tools/tilegen/tilegen.py bay             # full detail incl. the SF core (hours; resumable)
python tools/airports/airports.py               # airports.json for the areas built (add --no-osm for runways only)
```

Everything lands in `tiles/` (the game also honours `CIRCUIT_TILES=<dir>`).

## Multiplayer

Everyone flies their own aircraft with their own physics; positions are shared about 20 times a second over
UDP, so there is no lag on your own controls and the others are smoothed.

- **In the menu:** set your pilot name, press **Host**, or type the host's address and press **Join**. Games on
  your local network show up as one-click buttons.
- **From the command line:**
  ```sh
  circuit --host [port] [--name Maverick]   # host (default port 47800)
  circuit --join 192.168.1.20[:port]         # join
  circuit --server [port]                    # headless relay, no window (e.g. on a cloud VM)
  circuit --bot 127.0.0.1 --bots 3           # test pilots circling the Bay, to try it alone
  ```
- **In flight:** others appear with name tags and on the radar (white above you, blue below). **Enter** or
  **/** to chat, **F1-F4** for quick calls ("ready", "taking off at KSFO", "on final at KSFO", "good flight!"). After a crash, or while stopped on the ground, **Tab** cycles the camera through the other
  pilots.
- Joining selects the airport nearest the pilots already flying, and each pilot gets their own stand, runway spot
  or place on the approach.

- The tower knows about the others: it holds you short while someone is on the runway or on final, and warns you
  on approach if the runway is occupied. A traffic alert sounds when another pilot is on a converging course.
- Landing scores go to everyone; the best of the session show under the pilot list. A dropped connection is
  retried three times.

From source, pass the flags after `--`: `cargo run --release -- --host --name Maverick`.

**Troubleshooting.** Nobody can join: allow Circuit through the firewall (Windows asks the first time it hosts;
if you said no, allow it under *Windows Security → Firewall → Allow an app*), and over the internet forward UDP
47800 on the host's router to the host. The LAN list is empty: discovery uses broadcasts on UDP 47801, which
some networks (guest Wi-Fi, VPNs) block; type the host's address instead (`ipconfig` on Windows shows it).

Ports: UDP 47800 for the game (open/forward it on the host to play over the internet) and UDP 47801 for LAN
discovery.
