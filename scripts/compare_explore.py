#!/usr/bin/env python3
"""Compare Explore benchmark results (CSV files written by the explore_coverage example).

    python3 -I scripts/compare_explore.py BASE.csv NEW.csv [MORE.csv ...] [--maps] [--land]
        [--group TEXT] [--ignore-salt]

For every group of runs (opponents, strategy, explorers, time limit) found in BASE, takes
the runs every file has (same map, seed and salt) and prints each metric's mean in each
file, and for the other files the paired difference to BASE: mean difference, the
half-width of its 95 % confidence interval (1.96 standard errors), and how many runs got
better / worse (by the metric's direction; ties not counted). Ratios are means of per-run
ratios; the "(pooled)" lines divide the sums over the runs instead (long walks weigh more).
Times that were never reached (t90, fin) count as the run's time limit.

--maps adds a per-map table of the headline metrics; --land leaves out the island maps
(islands, archipelago: a land scout there only has its own small island to explore);
--group keeps only the groups whose label contains TEXT (e.g. "explore x1, passive");
--ignore-salt pairs the k-th salt of one file with the k-th of the other (e.g. a run with
--salt 1 against one with --salt 0: the noise floor, what chance alone changes).
"""

import csv
import math
import sys

# (column, label, direction: -1 lower is better, +1 higher is better, 0 information only,
#  scale for printing, kind: "mean" or "sum")
METRICS = [
    ("reach_2m", "reach 2 min %", +1, 100, "mean"),
    ("reach_5m", "reach 5 min %", +1, 100, "mean"),
    ("reach_10m", "reach 10 min %", +1, 100, "mean"),
    ("reach_end", "reach end %", +1, 100, "mean"),
    ("t50", "t50 min", -1, 1, "mean"),
    ("t75", "t75 min", -1, 1, "mean"),
    ("t90", "t90 min", -1, 1, "mean"),
    ("rev90", "rev90 %", -1, 100, "mean"),
    ("rev_all", "rev_all %", -1, 100, "mean"),
    ("walk_per_100", "walk/100 new tiles", -1, 1, "mean"),
    ("walk90_per_100", "walk90/100 new tiles", -1, 1, "mean"),
    ("turns_per_min", "turnbacks/min", -1, 1, "mean"),
    ("fin_mean", "finish min (mean)", -1, 1, "mean"),
    ("fin_last", "finish min (last)", -1, 1, "mean"),
    ("home", "home walk tiles", 0, 1, "mean"),
    ("picks", "picks", 0, 1, "mean"),
    ("deaths", "deaths (sum)", -1, 1, "sum"),
    ("deaths_10m", "deaths by 10 min", -1, 1, "sum"),
    ("deaths_exploring", "deaths exploring", -1, 1, "sum"),
    ("hits", "hits (sum)", -1, 1, "sum"),
    ("mean_ms", "mean tick ms", 0, 1, "mean"),
    ("div", "diversity %", +1, 100, "mean"),
    ("sep3", "sep at 3 min", +1, 1, "mean"),
]
POOLED = [
    ("rev90 % (pooled)", "rev90_dist", "dist90", -1, 100),
    ("rev_all % (pooled)", "rev_dist", "dist", -1, 100),
    ("walk/100 (pooled)", "dist", "new_tiles", -1, 100),
]
HEADLINE = ["rev90", "rev_all", "walk_per_100", "t90", "fin_mean", "reach_5m"]
LIMITED = {"t50", "t75", "t90", "fin_mean", "fin_last"}
ISLAND_MAPS = {"islands", "archipelago"}


def load(path):
    with open(path, newline="") as f:
        rows = list(csv.DictReader(f))
    if not rows:
        sys.exit(f"{path}: no rows")
    return rows


def group_key(r):
    return (r["opponents"], r["rivals"], r["strategy"], r["scouts"], r["minutes"], r["size"])


def group_label(k):
    opp, rivals, strategy, scouts, minutes, size = k
    return f"{strategy} x{scouts}, {opp} ({rivals} opp.), {size}, {minutes} min"


def value(r, col):
    v = r.get(col, "")
    if v == "" or v is None:
        if col in LIMITED:
            return float(r["minutes"])
        return None
    x = float(v)
    return None if math.isnan(x) else x


def mean(xs):
    xs = [x for x in xs if x is not None]
    return sum(xs) / len(xs) if xs else None


def fmt(x, scale=1, width=8, prec=2):
    if x is None:
        return "-".rjust(width)
    return f"{x * scale:{width}.{prec}f}"


def paired(base, new, keys, col):
    diffs = []
    for k in keys:
        a, b = value(base[k], col), value(new[k], col)
        if a is None or b is None:
            continue
        diffs.append(b - a)
    return diffs


def keyed(rows, ignore_salt):
    """Runs of one group by (map, seed, salt); with ignore_salt the salt is replaced by
    its rank among the file's salts, so the k-th salts of two files pair up."""
    salts = sorted({int(r.get("salt") or 0) for r in rows})
    out = {}
    for r in rows:
        salt = int(r.get("salt") or 0)
        out[(r["map"], r["seed"], salts.index(salt) if ignore_salt else salt)] = r
    return out


def main():
    args = sys.argv[1:]
    show_maps = "--maps" in args
    land_only = "--land" in args
    ignore_salt = "--ignore-salt" in args
    group_filter = None
    files = []
    i = 0
    while i < len(args):
        a = args[i]
        if a in ("--maps", "--land", "--ignore-salt"):
            pass
        elif a == "--group":
            i += 1
            group_filter = args[i]
        elif a.startswith("--"):
            sys.exit(f"unknown option {a}")
        else:
            files.append(a)
        i += 1
    if len(files) < 1:
        sys.exit(__doc__)
    data = [load(p) for p in files]
    if land_only:
        data = [[r for r in d if r["map"] not in ISLAND_MAPS] for d in data]
    print("files: " + ", ".join(f"[{k}] {p} ({len(d)} runs, set {d[0]['set']})" for k, (p, d) in enumerate(zip(files, data))))
    groups = []
    for r in data[0]:
        k = group_key(r)
        if k not in groups:
            groups.append(k)
    for gk in groups:
        label = group_label(gk)
        if group_filter and group_filter not in label:
            continue
        by_file = [keyed([r for r in d if group_key(r) == gk], ignore_salt) for d in data]
        base = by_file[0]
        keys = [k for k in base if all(k in b for b in by_file[1:])]
        if not keys:
            print(f"\n== {label}: no runs in common")
            continue
        salts = sorted({k[2] for k in keys})
        print(f"\n== {label}: {len(keys)} runs ({len({k[:2] for k in keys})} maps x seeds, salts {salts})")
        dropped = [f"[{k}] {len(b) - len(keys)}" for k, b in enumerate(by_file) if len(b) > len(keys)]
        if dropped:
            print("   runs left out (not in every file): " + ", ".join(dropped))
        head = f"{'metric':<22}{'[0]':>9}"
        for k in range(1, len(files)):
            head += f" | {f'[{k}]':>8} {'diff':>8} {'±95%':>7} {'+/-':>7}"
        print(head)
        rows = [[b[k] for k in keys] for b in by_file]
        for col, lab, direction, scale, kind in METRICS:
            if any(col not in d[0] for d in data if d):
                print(f"{lab:<22}  (not in every file)")
                continue
            if kind == "sum":
                tot = [sum(value(r, col) or 0 for r in rs) for rs in rows]
                line = f"{lab:<22}{tot[0]:>9.0f}"
                for k in range(1, len(files)):
                    line += f" | {tot[k]:>8.0f} {tot[k] - tot[0]:>+8.0f} {'':>7} {'':>7}"
                print(line)
                continue
            means = [mean(value(r, col) for r in rs) for rs in rows]
            if all(m is None for m in means):
                continue
            line = f"{lab:<22}{fmt(means[0], scale, 9)}"
            for k in range(1, len(files)):
                diffs = paired(base, by_file[k], keys, col)
                if diffs:
                    md = sum(diffs) / len(diffs)
                    sd = math.sqrt(sum((x - md) ** 2 for x in diffs) / (len(diffs) - 1)) if len(diffs) > 1 else 0.0
                    ci = 1.96 * sd / math.sqrt(len(diffs))
                    if direction:
                        better = sum(1 for x in diffs if x * direction > 1e-9)
                        worse = sum(1 for x in diffs if x * direction < -1e-9)
                        wl = f"{better}/{worse}"
                    else:
                        wl = ""
                    line += f" | {fmt(means[k], scale)} {md * scale:>+8.2f} {ci * scale:>7.2f} {wl:>7}"
                else:
                    line += f" | {fmt(means[k], scale)} {'-':>8} {'':>7} {'':>7}"
            print(line)
        for lab, num, den, direction, scale in POOLED:
            if num not in data[0][0]:
                continue
            vals = []
            for rs in rows:
                n = sum(float(r[num]) for r in rs)
                d = sum(float(r[den]) for r in rs)
                vals.append(n / d if d > 0 else None)
            line = f"{lab:<22}{fmt(vals[0], scale, 9)}"
            for k in range(1, len(files)):
                dv = None if vals[k] is None or vals[0] is None else (vals[k] - vals[0]) * scale
                line += f" | {fmt(vals[k], scale)} {'-' if dv is None else f'{dv:+.2f}':>8} {'':>7} {'':>7}"
            print(line)
        if show_maps:
            maps = []
            for k in keys:
                if k[0] not in maps:
                    maps.append(k[0])
            width = 7 * len(files) + 3
            print(f"\n   per map (mean over seeds and salts), cells {' / '.join(f'[{k}]' for k in range(len(files)))}:")
            print(f"   {'map':<13}" + "".join(f"{c:>{width}}" for c in HEADLINE))
            for m in maps:
                line = f"   {m:<13}"
                for col in HEADLINE:
                    scale = next(s for c, _, _, s, _ in METRICS if c == col)
                    cells = []
                    for b in by_file:
                        v = mean(value(b[k], col) for k in keys if k[0] == m)
                        cells.append("-" if v is None else f"{v * scale:.1f}")
                    line += f"{' / '.join(cells):>{width}}"
                print(line)
    print("\n[k] = mean in file k over the runs every file has; diff = mean paired difference [k] - [0] "
          "(same map, seed and salt); ±95% = 1.96 standard errors of it; +/- = runs better / worse than in [0].")


if __name__ == "__main__":
    main()
