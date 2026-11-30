#!/usr/bin/env python3
"""Check the WAV files written by `sovereign-ages --render-audio DIR`.

Usage: python3 scripts/check_audio.py DIR

Standard library only (wave + array). For every effect in DIR/sfx:
  * peak <= 0.98 of full scale, no DC offset, audible (loudest 50 ms RMS > -45 dBFS),
  * sensible length,
  * no click at the start or end (one-shots start and end at silence;
    loops wrap around without a jump).
For DIR/battle_mix.wav: peak <= 0.98, audible, and no hard clipping runs.
Exits non-zero when anything fails.
"""

import array
import math
import os
import sys
import wave

FULL = 32767.0
LOOPS = {"amb_wind", "amb_insects", "amb_waves", "amb_industry", "bed_melee", "bed_gunfire"}


def read(path):
    with wave.open(path, "rb") as w:
        ch, width, rate, n = w.getnchannels(), w.getsampwidth(), w.getframerate(), w.getnframes()
        if width != 2:
            raise ValueError(f"{path}: expected 16-bit samples, got {width * 8}-bit")
        data = array.array("h")
        data.frombytes(w.readframes(n))
        if sys.byteorder == "big":
            data.byteswap()
    return rate, ch, data


def channel(data, ch, c):
    return data[c::ch]


def short_rms(x, rate):
    win = max(1, rate // 20)
    best = 0.0
    for i in range(0, max(1, len(x) - win + 1), win // 2 or 1):
        seg = x[i:i + win]
        if not seg:
            continue
        s = sum(v * v for v in seg) / win
        best = max(best, s)
    return math.sqrt(best) / FULL


def check_effect(path, name):
    rate, ch, data = read(path)
    frames = len(data) // ch
    secs = frames / rate
    problems = []
    peak = max((abs(v) for v in data), default=0) / FULL
    if peak > 0.98:
        problems.append(f"peak {peak:.3f} > 0.98")
    for c in range(ch):
        x = channel(data, ch, c)
        dc = sum(x) / max(1, len(x)) / FULL
        if abs(dc) > 0.003:
            problems.append(f"DC offset {dc:+.4f} (channel {c})")
    loud = max(short_rms(channel(data, ch, c), rate) for c in range(ch))
    db = 20 * math.log10(max(loud, 1e-9))
    if db < -45:
        problems.append(f"too quiet ({db:.1f} dBFS)")
    is_loop = name in LOOPS
    if not (0.02 <= secs <= (13.0 if is_loop else 9.0)):
        problems.append(f"length {secs:.2f} s")
    if is_loop:
        for c in range(ch):
            x = channel(data, ch, c)
            step = max(abs(x[i] - x[i - 1]) for i in range(1, len(x)))
            jump = abs(x[0] - x[-1])
            if jump > max(step, 1):
                problems.append(f"loop seam jumps {jump} (largest step {step})")
    else:
        edge = 33  # 1e-3 of full scale
        if max(abs(v) for v in data[:ch]) > edge:
            problems.append("starts with a step")
        tail = data[-(rate // 200) * ch:]
        if max(abs(v) for v in data[-ch:]) > edge or max(abs(v) for v in tail) > 0.05 * FULL:
            problems.append("ends abruptly")
    return secs, peak, db, problems


def check_mix(path):
    rate, ch, data = read(path)
    problems = []
    peak = max(abs(v) for v in data) / FULL
    if peak > 0.98:
        problems.append(f"peak {peak:.3f} > 0.98")
    rms = math.sqrt(sum(v * v for v in data) / len(data)) / FULL
    if rms < 1e-3:
        problems.append("silent")
    run, worst = 0, 0
    for v in data:
        run = run + 1 if abs(v) >= 32700 else 0
        worst = max(worst, run)
    if worst > 2:
        problems.append(f"clipped run of {worst} samples")
    return len(data) / ch / rate, peak, 20 * math.log10(max(rms, 1e-9)), problems


def main():
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    root = sys.argv[1]
    sfx = os.path.join(root, "sfx")
    files = sorted(f for f in os.listdir(sfx) if f.endswith(".wav"))
    if not files:
        print(f"no WAV files in {sfx}")
        return 1
    bad = 0
    for f in files:
        name = f.rsplit("_", 1)[0]
        secs, peak, db, problems = check_effect(os.path.join(sfx, f), name)
        if problems:
            bad += 1
            print(f"FAIL {f}: {'; '.join(problems)}")
    print(f"{len(files) - bad}/{len(files)} effect files pass")
    mix = os.path.join(root, "battle_mix.wav")
    if os.path.exists(mix):
        secs, peak, db, problems = check_mix(mix)
        print(f"battle_mix.wav: {secs:.1f} s, peak {peak:.3f}, RMS {db:.1f} dBFS" + (f" — FAIL: {'; '.join(problems)}" if problems else " — ok"))
        bad += bool(problems)
    else:
        print("battle_mix.wav missing")
        bad += 1
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
