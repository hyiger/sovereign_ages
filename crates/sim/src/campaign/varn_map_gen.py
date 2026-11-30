#!/usr/bin/env python3
"""Generates the Varn Expanse province geometry (Rust literal) from hand-placed
coastlines and province seeds. Coast/border refinement is deterministic."""
import math, sys, hashlib
from PIL import Image, ImageDraw, ImageFont

W, H = 1000, 700

# ---------------------------------------------------------------- landmasses
MAIN = [
    (150, 150), (205, 100), (262, 92), (300, 70), (352, 84), (392, 92), (432, 58), (488, 66), (528, 84),
    (582, 64), (636, 70), (690, 92), (742, 76), (800, 82), (852, 104), (896, 140), (912, 192), (944, 236),
    (930, 296), (958, 352), (948, 404), (918, 446), (884, 478), (862, 528), (818, 552), (776, 566),
    (738, 606), (690, 626), (640, 632), (598, 612), (566, 586), (548, 546), (520, 528), (488, 546),
    (468, 588), (440, 624), (400, 648), (356, 640), (322, 612), (292, 574), (248, 566), (204, 556),
    (168, 526), (136, 486), (148, 446), (122, 408), (84, 384), (62, 346), (84, 306), (132, 304),
    (166, 262), (136, 226), (118, 190),
]
ISLE_W = [(26, 440), (58, 418), (98, 428), (112, 466), (100, 508), (106, 548), (84, 586), (48, 596), (24, 566), (32, 520), (18, 480)]
ISLE_SE = [(792, 612), (842, 594), (896, 598), (948, 618), (972, 652), (944, 682), (888, 686), (836, 676), (800, 656)]
ISLE_NE = [(938, 44), (970, 38), (988, 70), (982, 112), (958, 134), (934, 118), (926, 80)]
ISLE_N = [(214, 22), (262, 14), (318, 20), (342, 38), (304, 54), (246, 56), (208, 44)]

LANDS = [MAIN, ISLE_W, ISLE_SE, ISLE_NE, ISLE_N]

# ---------------------------------------------------------------- provinces
# name, x, y, land, terrain, tribute, bonus, weight
P = [
    # north
    ("Skarnholt", 200, 170, 0, "Tundra", 2, None, 0),
    ("Vel Hadra", 320, 135, 0, "Tundra", 2, None, 0),
    ("Iskarrow", 450, 120, 0, "Mountains", 3, "Ore", 0),
    ("Thornwald", 580, 125, 0, "Forest", 3, "Timber", 0),
    ("Brannoch", 715, 130, 0, "Hills", 3, None, 0),
    ("Ulvan Reach", 845, 165, 0, "Tundra", 2, None, 0),
    # middle band
    ("Westerreach", 110, 345, 0, "Coast", 4, "Port", 0),
    ("Amberfield", 245, 270, 0, "Plains", 4, "Granary", 0),
    ("Durnhollow", 375, 240, 0, "Forest", 3, None, 0),
    ("Caer Venna", 505, 255, 0, "River", 5, "Rare", 0),
    ("Marrowfen", 630, 245, 0, "Marsh", 2, None, 0),
    ("Korvath", 760, 260, 0, "Steppe", 3, None, 0),
    ("Yssen Plain", 880, 310, 0, "Steppe", 3, "Rare", 0),
    # lower band
    ("Sallowmarch", 200, 420, 0, "Marsh", 3, None, 0),
    ("Greywater", 320, 375, 0, "Lakes", 4, "Granary", 0),
    ("Hesperon", 445, 380, 0, "Plains", 4, None, 0),
    ("Tamsin Vale", 570, 385, 0, "River", 4, "Academy", 0),
    ("Oronde", 700, 395, 0, "Hills", 3, "Ore", 0),
    ("Tarrow Steppe", 830, 420, 0, "Steppe", 3, None, 0),
    # south
    ("Duskmoor", 250, 515, 0, "Hills", 3, None, 0),
    ("Pellmar", 390, 575, 0, "Coast", 4, "Port", 0),
    ("Zarahd", 470, 480, 0, "Desert", 3, "Rare", 0),
    ("Qessra", 640, 545, 0, "Desert", 2, None, 0),
    ("Ashkaru", 770, 500, 0, "Desert", 3, "Ore", 0),
    ("Saltreach", 590, 470, 0, "Coast", 3, None, 0),
    # islands
    ("Gullhaven", 62, 465, 1, "Isles", 3, "Port", 0),
    ("Isle of Morrow", 62, 555, 1, "Isles", 2, None, 0),
    ("Kethra", 840, 640, 2, "Isles", 3, "Rare", 0),
    ("Lowen Keys", 930, 650, 2, "Isles", 2, None, 0),
    ("Ulmarch", 958, 88, 3, "Isles", 2, None, 0),
    ("Frostmere", 275, 36, 4, "Tundra", 2, None, 0),
]

SEA = [  # extra adjacency across water
    ("Gullhaven", "Westerreach"), ("Gullhaven", "Sallowmarch"), ("Isle of Morrow", "Duskmoor"),
    ("Kethra", "Qessra"), ("Kethra", "Ashkaru"), ("Lowen Keys", "Ashkaru"),
    ("Ulmarch", "Ulvan Reach"), ("Frostmere", "Skarnholt"), ("Frostmere", "Vel Hadra"),
    ("Pellmar", "Qessra"),
]

# ---------------------------------------------------------------- geometry
def hsh(*vals):
    s = ",".join("%.2f" % v for v in vals)
    return int(hashlib.md5(s.encode()).hexdigest()[:8], 16) / 0xFFFFFFFF * 2 - 1


def refine_edge(a, b, iters, amp):
    """Midpoint displacement; identical result for (a,b) and (b,a) reversed."""
    flip = (b[0], b[1]) < (a[0], a[1])
    if flip:
        a, b = b, a
    pts = [a, b]
    for it in range(iters):
        out = [pts[0]]
        for i in range(len(pts) - 1):
            p, q = pts[i], pts[i + 1]
            mx, my = (p[0] + q[0]) / 2, (p[1] + q[1]) / 2
            dx, dy = q[0] - p[0], q[1] - p[1]
            L = math.hypot(dx, dy)
            if L > 4:
                d = hsh(p[0], p[1], q[0], q[1]) * amp * (0.75 ** it) * L
                mx += -dy / L * d
                my += dx / L * d
            out.append((mx, my))
            out.append(q)
        pts = out
    if flip:
        pts.reverse()
    return pts


def refine_poly(poly, iters, amp):
    out = []
    for i in range(len(poly)):
        e = refine_edge(poly[i], poly[(i + 1) % len(poly)], iters, amp)
        out.extend(e[:-1])
    return out


def clip(poly, nx, ny, c):
    """Keep x with nx*x + ny*y <= c."""
    out = []
    n = len(poly)
    for i in range(n):
        p, q = poly[i], poly[(i + 1) % n]
        dp = nx * p[0] + ny * p[1] - c
        dq = nx * q[0] + ny * q[1] - c
        if dp <= 0:
            out.append(p)
        if (dp <= 0) != (dq <= 0):
            t = dp / (dp - dq)
            out.append((p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t))
    return out


def area(poly):
    a = 0
    for i in range(len(poly)):
        x0, y0 = poly[i]
        x1, y1 = poly[(i + 1) % len(poly)]
        a += x0 * y1 - x1 * y0
    return a / 2


def centroid(poly):
    a = area(poly)
    cx = cy = 0
    for i in range(len(poly)):
        x0, y0 = poly[i]
        x1, y1 = poly[(i + 1) % len(poly)]
        f = x0 * y1 - x1 * y0
        cx += (x0 + x1) * f
        cy += (y0 + y1) * f
    return cx / (6 * a), cy / (6 * a)


def inside(poly, x, y):
    c = False
    n = len(poly)
    for i in range(n):
        x0, y0 = poly[i]
        x1, y1 = poly[(i + 1) % n]
        if (y0 > y) != (y1 > y):
            xi = x0 + (y - y0) * (x1 - x0) / (y1 - y0)
            if x < xi:
                c = not c
    return c


def seg_cross(a, b, c, d):
    def o(p, q, r):
        return (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    d1, d2, d3, d4 = o(a, b, c), o(a, b, d), o(c, d, a), o(c, d, b)
    return ((d1 > 0) != (d2 > 0)) and ((d3 > 0) != (d4 > 0)) and abs(d1) > 1e-6 and abs(d2) > 1e-6 and abs(d3) > 1e-6 and abs(d4) > 1e-6


def build():
    lands = [refine_poly(l, 4, 0.15) for l in LANDS]
    cells = []
    for i, (name, x, y, land, *_rest) in enumerate(P):
        poly = lands[land][:]
        wi = P[i][7]
        for j, q in enumerate(P):
            if j == i or q[3] != land:
                continue
            sx, sy, wj = q[1], q[2], q[7]
            nx, ny = 2 * (sx - x), 2 * (sy - y)
            c = (sx * sx + sy * sy) - (x * x + y * y) + wi - wj
            poly = clip(poly, nx, ny, c)
        cells.append(poly)
    # merge vertices globally
    reps = []
    def rep(p):
        for r in reps:
            if abs(r[0] - p[0]) < 0.05 and abs(r[1] - p[1]) < 0.05:
                return r
        r = (round(p[0], 2), round(p[1], 2))
        reps.append(r)
        return r
    cells2 = []
    for c in cells:
        out = []
        for p in c:
            r = rep(p)
            if not out or out[-1] != r:
                out.append(r)
        while len(out) > 1 and out[0] == out[-1]:
            out.pop()
        cells2.append(out)
    cells = cells2
    # shared edges
    edges = {}
    for i, c in enumerate(cells):
        for k in range(len(c)):
            a, b = c[k], c[(k + 1) % len(c)]
            key = (min(a, b), max(a, b))
            edges.setdefault(key, set()).add(i)
    adj = [set() for _ in cells]
    shared_len = {}
    for key, s in edges.items():
        if len(s) == 2:
            i, j = sorted(s)
            L = math.dist(key[0], key[1])
            shared_len[(i, j)] = shared_len.get((i, j), 0) + L
    for (i, j), L in shared_len.items():
        if L > 6:
            adj[i].add(j)
            adj[j].add(i)
    # refine interior borders
    final = []
    for i, c in enumerate(cells):
        out = []
        for k in range(len(c)):
            a, b = c[k], c[(k + 1) % len(c)]
            key = (min(a, b), max(a, b))
            if len(edges[key]) == 2:
                e = refine_edge(a, b, 3, 0.11)
                out.extend(e[:-1])
            else:
                out.append(a)
        final.append([(round(p[0], 1), round(p[1], 1)) for p in out])
    # dedupe after rounding
    for i, c in enumerate(final):
        o = []
        for p in c:
            if not o or o[-1] != p:
                o.append(p)
        while len(o) > 1 and o[0] == o[-1]:
            o.pop()
        final[i] = o
    names = [p[0] for p in P]
    for a, b in SEA:
        i, j = names.index(a), names.index(b)
        adj[i].add(j)
        adj[j].add(i)
    lands_r = [[(round(p[0], 1), round(p[1], 1)) for p in l] for l in lands]
    return lands_r, final, adj


def validate(cells):
    ok = True
    for i, c in enumerate(cells):
        if area(c) <= 0:
            print("orientation/area problem", P[i][0], area(c))
        n = len(c)
        for a in range(n):
            for b in range(a + 2, n):
                if a == 0 and b == n - 1:
                    continue
                if seg_cross(c[a], c[(a + 1) % n], c[b], c[(b + 1) % n]):
                    print("self-intersection", P[i][0], a, b)
                    ok = False
                    break
    for i in range(len(cells)):
        for j in range(i + 1, len(cells)):
            ci, cj = cells[i], cells[j]
            for k in range(len(ci)):
                a, b = ci[k], ci[(k + 1) % len(ci)]
                for m in range(len(cj)):
                    c, d = cj[m], cj[(m + 1) % len(cj)]
                    if seg_cross(a, b, c, d):
                        print("cross", P[i][0], P[j][0])
                        ok = False
                        break
                else:
                    continue
                break
    return ok


def label_point(c, seed):
    cx, cy = centroid(c)
    if inside(c, cx, cy):
        return (round(cx, 1), round(cy, 1))
    return seed


def render(lands, cells, adj, path):
    img = Image.new("RGB", (W, H), (20, 40, 70))
    d = ImageDraw.Draw(img)
    cols = [(120, 150, 90), (160, 140, 90), (110, 130, 150), (170, 120, 110), (140, 110, 160), (110, 160, 150)]
    for i, c in enumerate(cells):
        d.polygon(c, fill=cols[i % len(cols)], outline=(30, 30, 30))
    for l in lands:
        d.line(l + [l[0]], fill=(230, 220, 190), width=2)
    for a, b in SEA:
        i, j = [p[0] for p in P].index(a), [p[0] for p in P].index(b)
        d.line([P[i][1:3], P[j][1:3]], fill=(200, 200, 255), width=1)
    for i, c in enumerate(cells):
        lp = label_point(c, P[i][1:3])
        d.text((lp[0] - 25, lp[1] - 5), P[i][0], fill=(0, 0, 0))
    img.save(path)


BONUS = {None: "None", "Ore": "Some(ProvinceBonus::Ore)", "Timber": "Some(ProvinceBonus::Timber)", "Granary": "Some(ProvinceBonus::Granary)",
         "Port": "Some(ProvinceBonus::Port)", "Academy": "Some(ProvinceBonus::Academy)", "Rare": "Some(ProvinceBonus::Rare)"}


def emit_rust(path):
    lands, cells, adj = build()
    assert validate(cells)
    names = [p[0] for p in P]
    out = []
    out.append("//! Province geometry and static data for the Varn Expanse (1000 x 700 map space).\n")
    out.append("//!\n//! Coordinates were hand-placed (coastline control points and province seeds) and\n")
    out.append("//! refined with deterministic midpoint displacement by `varn_map_gen.py`; provinces\n")
    out.append("//! tile each landmass exactly (shared borders use identical vertices). Edit the\n")
    out.append("//! script and regenerate rather than editing by hand so borders stay watertight.\n\n")
    out.append("use super::map::{ProvinceBonus, ProvinceDef, ProvinceTerrain};\n\n")
    out.append("#[rustfmt::skip]\n")
    out.append("pub(super) static PROVINCES: [ProvinceDef; %d] = [\n" % len(P))
    for i, p in enumerate(P):
        name, x, y, land, terr, trib, bonus, _w = p
        lp = label_point(cells[i], (x, y))
        out.append("    ProvinceDef {\n")
        out.append('        name: "%s",\n' % name)
        out.append("        terrain: ProvinceTerrain::%s,\n" % terr)
        out.append("        tribute: %d,\n" % trib)
        out.append("        bonus: %s,\n" % BONUS[bonus])
        out.append("        land: %d,\n" % land)
        out.append("        label: (%.1f, %.1f),\n" % lp)
        out.append("        adj: &[%s],\n" % ", ".join(str(j) for j in sorted(adj[i])))
        pts = cells[i]
        lines = []
        for k in range(0, len(pts), 8):
            lines.append("            " + " ".join("(%.1f, %.1f)," % q for q in pts[k:k + 8]))
        out.append("        outline: &[\n" + "\n".join(lines) + "\n        ],\n")
        out.append("    },\n")
    out.append("];\n\n")
    out.append("/// Adjacencies across water (drawn as dashed lines; also present in `adj`).\n")
    out.append("#[rustfmt::skip]\n")
    out.append("pub(super) static SEA_LINKS: [(u8, u8); %d] = [\n" % len(SEA))
    for a, b in SEA:
        out.append("    (%d, %d), // %s - %s\n" % (names.index(a), names.index(b), a, b))
    out.append("];\n")
    open(path, "w").write("".join(out))


if __name__ == "__main__":
    lands, cells, adj = build()
    ok = validate(cells)
    print("valid:", ok, "points:", sum(len(c) for c in cells), "coast pts", sum(len(l) for l in lands))
    for i, a in enumerate(adj):
        print(P[i][0], "->", sorted(P[j][0] for j in a))
    render(lands, cells, adj, sys.argv[1] if len(sys.argv) > 1 else "map.png")
    if len(sys.argv) > 2:
        emit_rust(sys.argv[2])
