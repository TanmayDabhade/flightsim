# Multiplayer

## Goal

Fly with friends: see each other's aircraft, talk, take off and land together, on a LAN or over the internet,
without a central service.

## Model

- **Own physics, shared poses.** Every game simulates only its own aircraft (60 Hz fixed step, as solo) and
  sends its pose about 20 times a second. Nobody waits on the network to fly, so controls never lag.
- **Relay.** One relay forwards each pilot's state to everyone else, hands out pilot ids, keeps the roster,
  relays chat and drops pilots silent for 6 s. It runs as `circuit --server [port]` (headless) or on a thread
  inside a hosting game, which then joins it over localhost like any other pilot. A host whose window is
  minimised still serves the others.
- **Smoothing.** Remote aircraft are drawn 120 ms in the past, on a cubic Hermite curve through the two
  snapshots either side (positions and velocities), with attitude slerped; past the newest snapshot they
  dead-reckon for up to 0.5 s, then hold. Teleports (respawns) are not smeared. Clock offset per sender is
  the lowest observed (local − sender) time, drifting up slowly.

## Wire format (`net/proto.rs`)

UDP datagrams, little-endian: `"CI"`, version byte, type byte, body. Types: Hello (name, aircraft),
Welcome (id), Reject (reason), State (id, seq, sender time, ECEF position f64×3, velocity f32×3, attitude
quaternion f32×4, eight control-surface / gear / thrust values in a byte each, aircraft, flags), Roster,
Chat, Bye. Malformed, truncated, non-finite or other-version datagrams are ignored. The relay overwrites the
id on every State with the sender's own (no spoofing), drops stale sequence numbers and rate-limits chat.

LAN discovery (`net/lan.rs`): relays broadcast a beacon (name, port, pilot count) once a second on UDP
47801 and to localhost; the menu lists what it heard in the last 4 s.

## In the game

- Menu row: pilot name, Host, address + Join, LAN games, Leave, status. `--host`, `--join`, `--name` do the
  same from the command line; `--bot <server> --bots N` adds windowless test pilots circling the Bay.
- Joining selects the airport nearest the pilots already flying. Each pilot's id spreads start positions
  (stand, runway spot, distance out on the approach).
- Others get name tags, appear on the radar and the flight-bag map, can be watched with Tab after a crash or
  while stopped, trigger a traffic alert on converging courses (closest approach under 300 m within 25 s),
  and collide (within 11 m with one of them moving). Landings and crashes are announced in chat. The tower
  holds you short while another pilot is on the runway or on final, and warns you on approach if the runway is
  occupied.

## Not (yet)

No NAT traversal (the host forwards UDP 47800 for internet play), no host migration, no tower-assigned landing
sequence, no anti-cheat beyond id ownership.
