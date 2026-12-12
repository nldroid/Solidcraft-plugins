//! The pattern itself, in the face's own 2D coordinates: no host calls, so it is unit-tested.
//!
//! Seeds are scattered over sample points that lie on the face, relaxed toward even cells
//! (Lloyd's method, run on those samples so the cells follow the face's real outline), and each
//! seed's Voronoi cell is cut out of a box round the face. A hole is its cell shrunk by half the
//! wall, with every corner rounded: shrinking a further corner radius and growing it back
//! drops the sides too short for the rounding, and the walls between holes stay the wall wide.

pub type P = [f64; 2];

/// A small, fixed random generator (SplitMix64): the same seed gives the same pattern on every
/// machine and in every version that keeps this code.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed ^ 0x5DEE_CE66_D1CE_4E5B)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// In [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn len(a: P) -> f64 {
    dot(a, a).sqrt()
}

/// Keeps the part of a convex polygon where `dot(x, n) <= c`.
pub fn clip(poly: &[P], n: P, c: f64) -> Vec<P> {
    let mut out = Vec::with_capacity(poly.len() + 1);
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let (da, db) = (dot(a, n) - c, dot(b, n) - c);
        if da <= 0.0 {
            out.push(a);
        }
        if (da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) {
            let t = da / (da - db);
            out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
        }
    }
    out
}

/// Signed area: positive for counter-clockwise.
pub fn area(poly: &[P]) -> f64 {
    let mut s = 0.0;
    for i in 0..poly.len() {
        s += cross(poly[i], poly[(i + 1) % poly.len()]);
    }
    s / 2.0
}

pub fn centroid(poly: &[P]) -> P {
    let (mut cx, mut cy, mut a) = (0.0, 0.0, 0.0);
    for i in 0..poly.len() {
        let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
        let w = cross(p, q);
        cx += (p[0] + q[0]) * w;
        cy += (p[1] + q[1]) * w;
        a += w;
    }
    if a.abs() < 1e-12 {
        return poly[0];
    }
    [cx / (3.0 * a), cy / (3.0 * a)]
}

/// The cell of seed `i`: the points of the box nearer to it than to any other seed.
pub fn cell(seeds: &[P], i: usize, lo: P, hi: P) -> Vec<P> {
    let mut poly = vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
    let s = seeds[i];
    for (j, &t) in seeds.iter().enumerate() {
        if j == i || poly.is_empty() {
            continue;
        }
        // Nearer to s than to t: dot(x, t - s) <= (|t|^2 - |s|^2) / 2.
        let n = sub(t, s);
        if dot(n, n) < 1e-18 {
            continue;
        }
        poly = clip(&poly, n, (dot(t, t) - dot(s, s)) / 2.0);
    }
    poly
}

/// Drops points closer than `eps` to the one before; the polygon stays counter-clockwise.
fn tidy(poly: Vec<P>, eps: f64) -> Vec<P> {
    let mut out: Vec<P> = Vec::with_capacity(poly.len());
    for p in poly {
        if out.last().map(|q| len(sub(p, *q)) >= eps).unwrap_or(true) {
            out.push(p);
        }
    }
    while out.len() > 1 && len(sub(out[0], out[out.len() - 1])) < eps {
        out.pop();
    }
    out
}

/// A convex counter-clockwise polygon moved in by `d` on every side; empty when nothing is left.
pub fn inset(poly: &[P], d: f64) -> Vec<P> {
    let mut out = poly.to_vec();
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let e = sub(b, a);
        let l = len(e);
        if l < 1e-12 {
            continue;
        }
        // Outward normal of a counter-clockwise polygon: (e.y, -e.x).
        let n = [e[1] / l, -e[0] / l];
        out = clip(&out, n, dot(a, n) - d);
        if out.len() < 3 {
            return Vec::new();
        }
    }
    let out = tidy(out, 1e-9);
    if out.len() < 3 || area(&out) <= 1e-12 { Vec::new() } else { out }
}

/// A convex counter-clockwise polygon grown by `d`, its sides moved out and met again at sharp
/// corners.
pub fn grow_sharp(poly: &[P], d: f64) -> Vec<P> {
    let k = poly.len();
    let side = |i: usize| -> (P, P) {
        let (a, b) = (poly[i], poly[(i + 1) % k]);
        let e = sub(b, a);
        let l = len(e);
        let n = [e[1] / l, -e[0] / l];
        ([a[0] + n[0] * d, a[1] + n[1] * d], [e[0] / l, e[1] / l])
    };
    (0..k)
        .map(|i| {
            let (p, u) = side((i + k - 1) % k);
            let (q, v) = side(i);
            // p + s u = q + t v
            let w = sub(q, p);
            let den = cross(u, v);
            if den.abs() < 1e-12 {
                return q;
            }
            let s = cross(w, v) / den;
            [p[0] + s * u[0], p[1] + s * u[1]]
        })
        .collect()
}

/// A hole: the corners to draw (sharp, counter-clockwise) and the radius that rounds them all.
/// `core` is the hole with its corner radius taken off all round: the hole is every point
/// within `radius` of it.
#[derive(Clone, Debug)]
pub struct Hole {
    pub corners: Vec<P>,
    pub core: Vec<P>,
    pub radius: f64,
}

/// The shortest straight piece a side keeps between two roundings, mm.
pub const MIN_STRAIGHT: f64 = 0.05;

/// The hole in `cell`: shrunk by half the wall, every corner rounded by `radius`. None when the
/// cell is too small to hold one.
pub fn hole(cell: &[P], wall: f64, radius: f64) -> Option<Hole> {
    if cell.len() < 3 {
        return None;
    }
    let mut core = inset(cell, wall / 2.0 + radius);
    if core.is_empty() {
        return None;
    }
    // Sides of the core shorter than a sliver would leave the rounding nothing to stand on:
    // drop them (the corners each side of them merge).
    loop {
        let k = core.len();
        if k < 3 {
            return None;
        }
        let short = (0..k).find(|&i| len(sub(core[(i + 1) % k], core[i])) < MIN_STRAIGHT);
        match short {
            Some(i) if k > 3 => {
                let j = (i + 1) % k;
                let m = [(core[i][0] + core[j][0]) / 2.0, (core[i][1] + core[j][1]) / 2.0];
                core[i] = m;
                core.remove(j);
            }
            Some(_) => return None, // a triangle with a sliver side: too small
            None => break,
        }
    }
    // A hole needs some size: its core at least a sliver across.
    if area(&core) < MIN_STRAIGHT * MIN_STRAIGHT {
        return None;
    }
    let corners = grow_sharp(&core, radius);
    Some(Hole { corners, core, radius })
}

/// Distance from `p` to a convex counter-clockwise polygon (0 inside).
pub fn distance_to(poly: &[P], p: P) -> f64 {
    let k = poly.len();
    let mut inside = true;
    let mut best = f64::MAX;
    for i in 0..k {
        let (a, b) = (poly[i], poly[(i + 1) % k]);
        let e = sub(b, a);
        if cross(e, sub(p, a)) < 0.0 {
            inside = false;
        }
        let t = (dot(sub(p, a), e) / dot(e, e).max(1e-18)).clamp(0.0, 1.0);
        let q = [a[0] + t * e[0], a[1] + t * e[1]];
        best = best.min(len(sub(p, q)));
    }
    if inside { 0.0 } else { best }
}

/// Points round `core` at distance `d`, at most `step` apart: the outline of everything within
/// `d` of it (straight pieces along each side, arcs round each corner).
pub fn ring(core: &[P], d: f64, step: f64) -> Vec<P> {
    let k = core.len();
    let mut out = Vec::new();
    for i in 0..k {
        let (a, b) = (core[i], core[(i + 1) % k]);
        let e = sub(b, a);
        let l = len(e);
        let n = [e[1] / l, -e[0] / l];
        // The side, moved out.
        let pieces = (l / step).ceil().max(1.0) as usize;
        for s in 0..pieces {
            let t = s as f64 / pieces as f64;
            out.push([a[0] + t * e[0] + n[0] * d, a[1] + t * e[1] + n[1] * d]);
        }
        // The arc round corner b, from this side's normal to the next one's.
        let (c, f) = (b, core[(i + 2) % k]);
        let g = sub(f, c);
        let gl = len(g);
        let m = [g[1] / gl, -g[0] / gl];
        let a0 = n[1].atan2(n[0]);
        let mut a1 = m[1].atan2(m[0]);
        while a1 < a0 {
            a1 += std::f64::consts::TAU;
        }
        let sweep = a1 - a0;
        let pieces = ((sweep * d) / step).ceil().max(1.0) as usize;
        for s in 0..pieces {
            let t = a0 + sweep * s as f64 / pieces as f64;
            out.push([c[0] + d * t.cos(), c[1] + d * t.sin()]);
        }
    }
    out
}

/// Lloyd's method on sample points: each seed moves to the middle of the samples nearest to
/// it. `samples` lie on the face, so the cells even out over the face's real shape.
pub fn relax(seeds: &mut [P], samples: &[P], rounds: usize) {
    if samples.is_empty() || seeds.is_empty() {
        return;
    }
    for _ in 0..rounds {
        let mut sum = vec![[0.0f64; 2]; seeds.len()];
        let mut count = vec![0usize; seeds.len()];
        for &q in samples {
            let mut best = (f64::MAX, 0);
            for (j, &s) in seeds.iter().enumerate() {
                let d = dot(sub(q, s), sub(q, s));
                if d < best.0 {
                    best = (d, j);
                }
            }
            sum[best.1][0] += q[0];
            sum[best.1][1] += q[1];
            count[best.1] += 1;
        }
        for j in 0..seeds.len() {
            if count[j] > 0 {
                seeds[j] = [sum[j][0] / count[j] as f64, sum[j][1] / count[j] as f64];
            }
        }
    }
}

/// The way out of the face from `p`, and roughly how far its edge is: from the sample points
/// that are off the face (`outs`, a grid `spacing` apart). The way is the mean of the ways to
/// the nearest of them within 45° of the very nearest, so on a straight edge it points square
/// across it, not at one grid point, and in a corner it points at one edge, not between two.
/// With `other`, only the samples more than 60° off each of those ways count: the nearest edge
/// that runs another way.
pub fn to_edge(p: P, outs: &[P], spacing: f64, other: &[P]) -> Option<(P, f64)> {
    let counts = |o: &P| -> bool {
        let d = sub(*o, p);
        let l = len(d);
        l > 1e-12 && other.iter().all(|w| dot(d, *w) / l < 0.5)
    };
    let (nearest, first) = outs
        .iter()
        .filter(|o| counts(o))
        .map(|o| (len(sub(*o, p)), *o))
        .fold((f64::MAX, p), |a, b| if b.0 < a.0 { b } else { a });
    if nearest == f64::MAX {
        return None;
    }
    let toward = [(first[0] - p[0]) / nearest, (first[1] - p[1]) / nearest];
    let mut way = [0.0, 0.0];
    for o in outs.iter().filter(|o| counts(o)) {
        let d = sub(*o, p);
        let l = len(d);
        if l <= nearest + 1.5 * spacing && dot(d, toward) / l > std::f64::consts::FRAC_1_SQRT_2 {
            // Nearer ones count more.
            let w = 1.0 / (l * l);
            way[0] += d[0] / l * w;
            way[1] += d[1] / l * w;
        }
    }
    let l = len(way);
    if l < 1e-12 {
        return None;
    }
    Some(([way[0] / l, way[1] / l], (nearest - spacing / 2.0).max(0.0)))
}

/// A box round an edge given by its start, middle and end. A curved one may bulge past those
/// three points, a whole circle (start and end in one place) most of all: then the box is
/// round the whole circle through them.
pub fn edge_box(a: P, m: P, b: P) -> (P, P) {
    let mut lo = [a[0].min(m[0]).min(b[0]), a[1].min(m[1]).min(b[1])];
    let mut hi = [a[0].max(m[0]).max(b[0]), a[1].max(m[1]).max(b[1])];
    let circle = if len(sub(a, b)) < 1e-9 {
        // A whole circle: start and middle lie across it from each other.
        Some(([(a[0] + m[0]) / 2.0, (a[1] + m[1]) / 2.0], len(sub(a, m)) / 2.0))
    } else {
        // The circle through the three points, unless they lie on a line.
        let (u, v) = (sub(m, a), sub(b, a));
        let den = 2.0 * cross(u, v);
        if den.abs() < 1e-9 * dot(v, v) {
            None
        } else {
            let (uu, vv) = (dot(u, u), dot(v, v));
            let c = [a[0] + (v[1] * uu - u[1] * vv) / den, a[1] + (u[0] * vv - v[0] * uu) / den];
            Some((c, len(sub(a, c))))
        }
    };
    if let Some((c, r)) = circle {
        lo = [lo[0].min(c[0] - r), lo[1].min(c[1] - r)];
        hi = [hi[0].max(c[0] + r), hi[1].max(c[1] + r)];
    }
    (lo, hi)
}

/// `p` mirrored across the line through `a` and `b`, moved `d` toward `p`; None when `p` is not
/// on its near side.
pub fn mirror_chord(p: P, a: P, b: P, d: f64) -> Option<P> {
    let e = sub(b, a);
    let l = len(e);
    if l < 1e-9 {
        return None;
    }
    let mut n = [e[1] / l, -e[0] / l];
    if dot(sub(a, p), n) < 0.0 {
        n = [-n[0], -n[1]];
    }
    let gap = dot(sub(a, p), n) - d;
    (gap > 1e-3).then(|| mirror(p, n, gap))
}

/// `p` mirrored across the line square to `way` at distance `d` from it.
pub fn mirror(p: P, way: P, d: f64) -> P {
    [p[0] + 2.0 * d * way[0], p[1] + 2.0 * d * way[1]]
}

/// `count` seeds on the sample points, each nudged within half a sample spacing so seeds on one
/// grid row do not line up. Samples are taken without repeats while there are enough.
pub fn scatter(samples: &[P], count: usize, spacing: f64, rng: &mut Rng) -> Vec<P> {
    let mut pool: Vec<P> = samples.to_vec();
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if pool.is_empty() {
            pool = samples.to_vec();
        }
        let i = (rng.unit() * pool.len() as f64) as usize % pool.len();
        let p = pool.swap_remove(i);
        let jx = (rng.unit() - 0.5) * spacing;
        let jy = (rng.unit() - 0.5) * spacing;
        out.push([p[0] + jx, p[1] + jy]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(s: f64) -> Vec<P> {
        vec![[0.0, 0.0], [s, 0.0], [s, s], [0.0, s]]
    }

    #[test]
    fn rng_repeats() {
        let (mut a, mut b) = (Rng::new(7), Rng::new(7));
        for _ in 0..10 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        let x = Rng::new(8).unit();
        assert!((0.0..1.0).contains(&x));
        assert_ne!(Rng::new(7).next_u64(), Rng::new(8).next_u64());
    }

    #[test]
    fn two_seeds_split_the_box_in_half() {
        let seeds = vec![[25.0, 50.0], [75.0, 50.0]];
        let c = cell(&seeds, 0, [0.0, 0.0], [100.0, 100.0]);
        assert!((area(&c) - 5000.0).abs() < 1e-9);
        assert!(c.iter().all(|p| p[0] <= 50.0 + 1e-9));
    }

    #[test]
    fn cells_cover_the_box() {
        let mut rng = Rng::new(3);
        let seeds: Vec<P> = (0..30).map(|_| [rng.unit() * 80.0, rng.unit() * 50.0]).collect();
        let total: f64 = (0..30).map(|i| area(&cell(&seeds, i, [0.0, 0.0], [80.0, 50.0]))).sum();
        assert!((total - 4000.0).abs() < 1e-6, "{total}");
    }

    #[test]
    fn inset_square() {
        let i = inset(&square(10.0), 2.0);
        assert!((area(&i) - 36.0).abs() < 1e-9);
        assert!(inset(&square(10.0), 5.0).is_empty());
    }

    #[test]
    fn hole_in_a_square_cell() {
        // 20 mm cell, 2 mm wall, 3 mm corners: the hole is 18 mm square with 3 mm rounding.
        let h = hole(&square(20.0), 2.0, 3.0).unwrap();
        assert_eq!(h.corners.len(), 4);
        let a = area(&h.corners);
        assert!((a - 18.0 * 18.0).abs() < 1e-6, "{a}");
        assert!((area(&h.core) - 12.0 * 12.0).abs() < 1e-6);
        assert!(h.corners.iter().all(|p| p[0] >= 1.0 - 1e-9 && p[0] <= 19.0 + 1e-9));
        // Too small for a hole: the wall and both roundings fill it.
        assert!(hole(&square(8.0), 2.0, 3.0).is_none());
    }

    #[test]
    fn short_sides_are_dropped() {
        // A square with one corner cut off by a sliver: the core loses that side.
        let cell = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 19.99], [19.99, 20.0], [0.0, 20.0]];
        let h = hole(&cell, 2.0, 3.0).unwrap();
        assert_eq!(h.corners.len(), 4);
        // Every side of the drawn hole is long enough for both of its roundings.
        let k = h.corners.len();
        for i in 0..k {
            let l = len(sub(h.corners[(i + 1) % k], h.corners[i]));
            assert!(l > 2.0 * h.radius, "{l}");
        }
    }

    #[test]
    fn walls_between_neighbours_are_the_wall() {
        let seeds = vec![[25.0, 50.0], [75.0, 50.0]];
        let a = hole(&cell(&seeds, 0, [0.0, 0.0], [100.0, 100.0]), 3.0, 2.0).unwrap();
        let b = hole(&cell(&seeds, 1, [0.0, 0.0], [100.0, 100.0]), 3.0, 2.0).unwrap();
        let ax = a.corners.iter().map(|p| p[0]).fold(f64::MIN, f64::max);
        let bx = b.corners.iter().map(|p| p[0]).fold(f64::MAX, f64::min);
        assert!((bx - ax - 3.0).abs() < 1e-9);
    }

    #[test]
    fn ring_keeps_its_distance() {
        let core = square(10.0);
        let r = ring(&core, 4.0, 0.5);
        assert!(r.len() > 40);
        for p in &r {
            assert!((distance_to(&core, *p) - 4.0).abs() < 1e-9);
        }
        // Spacing: no gap wider than the step.
        for i in 0..r.len() {
            assert!(len(sub(r[(i + 1) % r.len()], r[i])) <= 0.5 + 1e-9);
        }
    }

    #[test]
    fn chord_mirror() {
        // The edge y = 0 seen from (3, 10); the line 2 mm in: the image is at y = -6.
        let g = mirror_chord([3.0, 10.0], [0.0, 0.0], [8.0, 0.0], 2.0).unwrap();
        assert!(len(sub(g, [3.0, -6.0])) < 1e-9, "{g:?}");
        // Past the line: no image.
        assert!(mirror_chord([3.0, 1.0], [0.0, 0.0], [8.0, 0.0], 2.0).is_none());
    }

    #[test]
    fn edge_boxes() {
        // A whole circle of radius 15 round (200, 40), given by start and middle.
        let (lo, hi) = edge_box([215.0, 40.0], [185.0, 40.0], [215.0, 40.0]);
        assert!(len(sub(lo, [185.0, 25.0])) < 1e-9 && len(sub(hi, [215.0, 55.0])) < 1e-9, "{lo:?} {hi:?}");
        // A half circle of radius 10 round the origin.
        let (lo, hi) = edge_box([10.0, 0.0], [0.0, 10.0], [-10.0, 0.0]);
        assert!(len(sub(lo, [-10.0, -10.0])) < 1e-9 && len(sub(hi, [10.0, 10.0])) < 1e-9, "{lo:?} {hi:?}");
        // A line: its ends.
        let (lo, hi) = edge_box([0.0, 0.0], [5.0, 1.0], [10.0, 2.0]);
        assert!(len(sub(lo, [0.0, 0.0])) < 1e-9 && len(sub(hi, [10.0, 2.0])) < 1e-9);
    }

    #[test]
    fn mirrored_seeds_close_the_cells_on_the_line() {
        // A 100 x 50 face, sampled every 1 mm, the samples off it out to 5 mm round it.
        let mut outs = Vec::new();
        for i in -5..105 {
            for j in -5..55 {
                let p = [i as f64 + 0.5, j as f64 + 0.5];
                if !(p[0] > 0.0 && p[0] < 100.0 && p[1] > 0.0 && p[1] < 50.0) {
                    outs.push(p);
                }
            }
        }
        let p = [30.3, 8.0];
        let (way, d) = to_edge(p, &outs, 1.0, &[]).unwrap();
        // In the corner, nearer the left edge: the way points at it, not between the two.
        let (w1, _) = to_edge([6.0, 8.0], &outs, 1.0, &[]).unwrap();
        assert!(w1[0] < -0.99, "{w1:?}");
        // Near the corner, the other edge: square to the first.
        let (w2, d2) = to_edge([6.0, 8.0], &outs, 1.0, &[[0.0, -1.0]]).unwrap();
        assert!(w2[0] < -0.99 && (d2 - 6.0).abs() <= 0.5, "{w2:?} {d2}");
        assert!(way[0].abs() < 0.05 && way[1] < -0.99, "{way:?}");
        assert!((d - 8.0).abs() <= 0.5, "{d}");
        // Mirrored across a line 3 mm in from the edge, the seed's cell ends on that line.
        let seeds = vec![p, [60.0, 25.0], mirror(p, [0.0, -1.0], 8.0 - 3.0)];
        let c = cell(&seeds, 0, [-10.0, -10.0], [110.0, 60.0]);
        let low = c.iter().map(|q| q[1]).fold(f64::MAX, f64::min);
        assert!((low - 3.0).abs() < 1e-9, "{low}");
    }

    #[test]
    fn relax_evens_out_the_cells() {
        let mut samples = Vec::new();
        for i in 0..100 {
            for j in 0..50 {
                samples.push([i as f64 + 0.5, j as f64 + 0.5]);
            }
        }
        let mut rng = Rng::new(1);
        let mut seeds = scatter(&samples, 20, 1.0, &mut rng);
        let spread = |seeds: &[P]| {
            let areas: Vec<f64> = (0..seeds.len()).map(|i| area(&cell(seeds, i, [0.0, 0.0], [100.0, 50.0]))).collect();
            let max = areas.iter().cloned().fold(f64::MIN, f64::max);
            let min = areas.iter().cloned().fold(f64::MAX, f64::min);
            max / min
        };
        let before = spread(&seeds);
        relax(&mut seeds, &samples, 10);
        let after = spread(&seeds);
        assert!(after < before / 2.0, "{before} -> {after}");
    }
}
