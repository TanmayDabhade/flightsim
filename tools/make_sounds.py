#!/usr/bin/env python3
"""Render the game's one-off sound effects into game/assets/sounds/ as 16-bit mono WAVs.

Everything is synthesized here (shaped noise, decaying tones), with a fixed seed, so the files are reproducible and
need no licence. The continuous sounds (engines, wind, warnings) are synthesized live in game/src/sound.rs.

    python3 tools/make_sounds.py
"""

import math
import os
import random
import struct
import wave

RATE = 44100
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "game", "assets", "sounds")

rng = random.Random(1729)


def noise(n):
    return [rng.uniform(-1.0, 1.0) for _ in range(n)]


def lowpass(x, hz):
    a = 1.0 - math.exp(-2.0 * math.pi * hz / RATE)
    y, out = 0.0, []
    for s in x:
        y += a * (s - y)
        out.append(y)
    return out


def highpass(x, hz):
    lo = lowpass(x, hz)
    return [s - l for s, l in zip(x, lo)]


def bandpass(x, lo, hi):
    return highpass(lowpass(lowpass(x, hi), hi), lo)


def tone(n, f0, f1=None, phase=0.0):
    """A sine gliding from f0 to f1 Hz over n samples."""
    f1 = f0 if f1 is None else f1
    out, ph = [], phase
    for i in range(n):
        f = f0 + (f1 - f0) * i / max(n - 1, 1)
        ph += 2.0 * math.pi * f / RATE
        out.append(math.sin(ph))
    return out


def env(n, attack, decay):
    """Linear attack (s), then exponential decay with time constant `decay` (s)."""
    out = []
    for i in range(n):
        t = i / RATE
        a = min(1.0, t / attack) if attack > 0 else 1.0
        out.append(a * math.exp(-max(0.0, t - attack) / decay))
    return out


def mul(*xs):
    return [math.prod(v) for v in zip(*xs)]


def add(*xs):
    n = max(len(x) for x in xs)
    return [sum(x[i] for x in xs if i < len(x)) for i in range(n)]


def delay(x, secs):
    return [0.0] * int(secs * RATE) + x


def fade_out(x, secs=0.01):
    n = min(len(x), int(secs * RATE))
    return x[: len(x) - n] + [s * (1.0 - (i + 1) / n) for i, s in enumerate(x[len(x) - n :])]


def save(name, x, peak=0.8):
    x = fade_out(x)
    m = max(abs(s) for s in x) or 1.0
    frames = b"".join(struct.pack("<h", int(max(-1.0, min(1.0, s / m * peak)) * 32767)) for s in x)
    path = os.path.join(OUT, name + ".wav")
    with wave.open(path, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(frames)
    print(f"{path}  {len(x) / RATE:.2f} s")


def secs(s):
    return int(s * RATE)


def chirp():
    """Tyres spinning up on the runway: a short squeal over a scuff of noise."""
    n = secs(0.32)
    squeal = mul(tone(n, 2100, 1300), env(n, 0.004, 0.07))
    scuff = mul(bandpass(noise(n), 800, 4000), env(n, 0.002, 0.05))
    thump = mul(tone(n, 90, 60), env(n, 0.002, 0.04))
    return add([s * 0.5 for s in squeal], scuff, [s * 0.6 for s in thump])


def clunk():
    """The gear locking: a metallic click and a low thump, then a smaller second hit."""
    n = secs(0.35)
    click = mul(highpass(noise(secs(0.02)), 1500), env(secs(0.02), 0.0005, 0.004))
    thump = mul(add(tone(n, 75, 55), [s * 0.3 for s in tone(n, 210)]), env(n, 0.002, 0.06))
    knock = mul(lowpass(noise(n), 600), env(n, 0.001, 0.03))
    second = mul(tone(secs(0.15), 120, 90), env(secs(0.15), 0.001, 0.03))
    return add([s * 0.5 for s in click], thump, [s * 0.5 for s in knock], [s * 0.4 for s in delay(second, 0.05)])


def flap():
    """The flap lever's detent: a short double click."""
    one = lambda: add(
        mul(highpass(noise(secs(0.03)), 2500), env(secs(0.03), 0.0003, 0.004)),
        [s * 0.4 for s in mul(tone(secs(0.03), 3200), env(secs(0.03), 0.0003, 0.006))],
    )
    return add(one(), [s * 0.6 for s in delay(one(), 0.045)])


def crash():
    """Impact: a boom, a roar of debris that dies away, and some crackle."""
    n = secs(1.8)
    boom = mul(tone(n, 55, 30), env(n, 0.003, 0.25))
    roar = mul(lowpass(lowpass(noise(n), 900), 900), env(n, 0.005, 0.45))
    roar = [s * 4.0 for s in roar]
    crackle = [0.0] * n
    for _ in range(40):
        at = int(rng.uniform(0.02, 1.2) * RATE)
        m = secs(0.012)
        burst = mul(highpass(noise(m), 1200), env(m, 0.0005, 0.003))
        g = rng.uniform(0.2, 0.6) * math.exp(-at / RATE / 0.5)
        for i, s in enumerate(burst):
            if at + i < n:
                crackle[at + i] += s * g
    return add(boom, roar, crackle)


def radio():
    """Push-to-talk: a click, then a breath of band-limited static."""
    n = secs(0.16)
    click = mul(highpass(noise(secs(0.006)), 2000), env(secs(0.006), 0.0002, 0.0015))
    hiss = mul(bandpass(noise(n), 500, 3000), env(n, 0.01, 0.05))
    return add(click, [s * 0.5 for s in hiss])


def main():
    os.makedirs(OUT, exist_ok=True)
    for name, make in [("chirp", chirp), ("clunk", clunk), ("flap", flap), ("crash", crash), ("radio", radio)]:
        save(name, make())


if __name__ == "__main__":
    main()
