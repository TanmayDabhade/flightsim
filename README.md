# flightsim

**Circuit** — a jet and light-aircraft flight game over a 1,024 x 896 km open world with 22 airfields, a tower to
talk to, landing scores and multiplayer. The native game lives in `game/` (Rust + Bevy); the original browser
version is in `src/` and `index.html`.

## Run

```sh
cd game
cargo run --release
```

The game opens on the menu: pick an aircraft, an airport and a start (parking, runway or approach), then Fly.
The world loads behind a short loading screen.

## The world

The ground is made from two text maps that are compiled into the game, so there is nothing to download:

- `game/assets/maps/world.txt` — the whole world, one character per 8 x 16 km
- `game/assets/maps/strait.txt` — Meridian Strait in the middle, one character per 2 x 4 km

`~` deep sea, `-` shallows, `.` beach, `,` plains, `f` forest, `:` desert, `h` hills, `^` mountains. Edit a
character and rebuild to change the land; coasts and hills are filled in with fixed-seed noise, so everyone gets the
same ground. Hills, valleys, fields, woods and every single tree come out of the same maths (`theater/map.rs`,
`theater/trees.rs`). Airfields are listed in `game/src/bases.rs`, which also levels the ground and clears the approaches
around each one; their layouts are drawn in `game/src/layout.rs`. Ident letters: B blue, R red, N neutral.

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
  circuit --bot 127.0.0.1 --bots 3           # test pilots circling near Halden, to try it alone
  ```
- **In flight:** others appear with name tags and on the radar (white above you, blue below). **Enter** or
  **/** to chat, **F1-F4** for quick calls ("ready", "taking off at BHAL", "on final at BHAL", "good flight!"). After a crash, or while stopped on the ground, **Tab** cycles the camera through the other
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
