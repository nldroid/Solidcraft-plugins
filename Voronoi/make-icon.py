"""Makes the plugin's icon: real Voronoi cells of relaxed seeds inside a rounded frame, walls of
one width, corners rounded, as the plugin cuts them. Writes the SVG and a PNG preview (plain Python).
The icon: python make-icon.py voronoi-holes/icons/voronoi-holes.svg preview.png 9 6 3  (cells, seed, relaxation)"""
import math, random, struct, zlib, sys
OUT_SVG, OUT_PNG = sys.argv[1], sys.argv[2]
FRAME = 3.0          # frame stroke centre from the icon's edge
INNER = (8.0, 56.0)  # the area the cells fill
WALL, ROUND = 3.2, 2.6
N, SEED, RELAX = int(sys.argv[3]), int(sys.argv[4]), int(sys.argv[5])

def clip(poly, n, c):
    out = []
    for i in range(len(poly)):
        a, b = poly[i], poly[(i+1) % len(poly)]
        da, db = a[0]*n[0]+a[1]*n[1]-c, b[0]*n[0]+b[1]*n[1]-c
        if da <= 0: out.append(a)
        if (da < 0 < db) or (db < 0 < da):
            t = da/(da-db); out.append((a[0]+t*(b[0]-a[0]), a[1]+t*(b[1]-a[1])))
    return out
lo, hi = INNER
box = [(lo, lo), (hi, lo), (hi, hi), (lo, hi)]
def cell(seeds, i):
    p = box[:]; s = seeds[i]
    for j, t in enumerate(seeds):
        if j != i:
            n = (t[0]-s[0], t[1]-s[1]); p = clip(p, n, (t[0]**2+t[1]**2-s[0]**2-s[1]**2)/2)
    return p
def centroid(p):
    a = cx = cy = 0
    for i in range(len(p)):
        (x0, y0), (x1, y1) = p[i], p[(i+1) % len(p)]; w = x0*y1-x1*y0; a += w; cx += (x0+x1)*w; cy += (y0+y1)*w
    return (cx/(3*a), cy/(3*a))
rng = random.Random(SEED)
seeds = [(rng.uniform(lo, hi), rng.uniform(lo, hi)) for _ in range(N)]
for _ in range(RELAX):
    seeds = [centroid(cell(seeds, i)) for i in range(N)]
def inset(p, d):
    q = p[:]
    for i in range(len(p)):
        a, b = p[i], p[(i+1) % len(p)]; e = (b[0]-a[0], b[1]-a[1]); l = math.hypot(*e)
        if l < 1e-9: continue
        n = (e[1]/l, -e[0]/l); q = clip(q, n, a[0]*n[0]+a[1]*n[1]-d)
    return q
def signed(p): return sum(p[i][0]*p[(i+1)%len(p)][1]-p[(i+1)%len(p)][0]*p[i][1] for i in range(len(p)))/2
# Cells touch the box's edges, so the walls to the frame are half a wall: inset the box first.
box = [(lo + WALL/2, lo + WALL/2), (hi - WALL/2, lo + WALL/2), (hi - WALL/2, hi - WALL/2), (lo + WALL/2, hi - WALL/2)]
paths, polys = [], []
for i in range(N):
    p = inset(cell(seeds, i), WALL/2)
    p = [v for k, v in enumerate(p) if math.dist(v, p[k-1]) > 0.3]
    if len(p) < 3: continue
    d, flat = [], []
    for k, v in enumerate(p):
        a, b = p[k-1], p[(k+1) % len(p)]
        ra = min(ROUND, 0.45*math.dist(a, v)); rb = min(ROUND, 0.45*math.dist(b, v))
        A = (v[0]+(a[0]-v[0])*ra/math.dist(a, v), v[1]+(a[1]-v[1])*ra/math.dist(a, v))
        B = (v[0]+(b[0]-v[0])*rb/math.dist(b, v), v[1]+(b[1]-v[1])*rb/math.dist(b, v))
        d.append(("M" if k == 0 else "L") + f" {A[0]:.1f} {A[1]:.1f} Q {v[0]:.1f} {v[1]:.1f} {B[0]:.1f} {B[1]:.1f}")
        for s in range(9):
            t = s/8; flat.append(((1-t)**2*A[0]+2*(1-t)*t*v[0]+t*t*B[0], (1-t)**2*A[1]+2*(1-t)*t*v[1]+t*t*B[1]))
    paths.append(" ".join(d) + " Z"); polys.append(flat)
fr = f"M 9 {FRAME} L 55 {FRAME} Q 61 {FRAME} 61 9 L 61 55 Q 61 61 55 61 L 9 61 Q {FRAME} 61 {FRAME} 55 L {FRAME} 9 Q {FRAME} {FRAME} 9 {FRAME} Z"
svg = ['<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">', '  <title>Voronoi Holes</title>',
       f'  <path d="{fr}" fill="none" stroke="currentColor" stroke-width="3"/>', '  <g fill="currentColor" fill-opacity="0.75">']
svg += [f'    <path d="{p}"/>' for p in paths] + ['  </g>', '</svg>', '']
open(OUT_SVG, "w").write("\n".join(svg))
# Preview: 256 px, 3x3 supersampling.
def inside(q, poly):
    c = False
    for i in range(len(poly)):
        (x1, y1), (x2, y2) = poly[i], poly[(i+1) % len(poly)]
        if (y1 > q[1]) != (y2 > q[1]) and q[0] < x1+(q[1]-y1)*(x2-x1)/(y2-y1): c = not c
    return c
def frame_d(q):
    # distance to the rounded square outline at FRAME, radius 6
    cx, cy = min(max(q[0], 9), 55), min(max(q[1], 9), 55)
    dd = math.hypot(q[0]-cx, q[1]-cy)
    if dd > 0: return abs(dd - 6)
    return min(q[0]-FRAME, 61-q[0], q[1]-FRAME, 61-q[1])
S = 256; rows = []
for y in range(S):
    row = bytearray([0])
    for x in range(S):
        acc = 0
        for sy in range(3):
            for sx in range(3):
                q = ((x+(sx+.5)/3)*64/S, (y+(sy+.5)/3)*64/S)
                if frame_d(q) <= 1.5: acc += 1
                elif any(inside(q, p) for p in polys): acc += 0.75
        v = int(255 - 215*acc/9); row += bytes([v, v, v])
    rows.append(bytes(row))
def chunk(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t+d) & 0xffffffff)
open(OUT_PNG, "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", S, S, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(b"".join(rows))) + chunk(b"IEND", b""))
print(len(paths), "cells")
