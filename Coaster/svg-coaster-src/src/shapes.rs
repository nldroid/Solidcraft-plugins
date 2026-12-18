//! The SVG's filled shapes, as the coaster needs them: each one a colour and closed loops of
//! lines and cubic curves, in millimetres, in the order they are painted. usvg reads the file
//! (styles, CSS, transforms, `use`, basic shapes and arcs all come out as plain paths). No host
//! calls here, so it is unit-tested.

use usvg::tiny_skia_path::{PathSegment, Point};

pub type P = [f64; 2];

#[derive(Clone, Debug, PartialEq)]
pub enum Seg {
    Line(P, P),
    Cubic(P, P, P, P),
}

impl Seg {
    pub fn start(&self) -> P {
        match self {
            Seg::Line(a, _) | Seg::Cubic(a, _, _, _) => *a,
        }
    }
    pub fn end(&self) -> P {
        match self {
            Seg::Line(_, b) | Seg::Cubic(_, _, _, b) => *b,
        }
    }
    /// The same segment starting at `p`; a curve's first control point moves along, so it
    /// leaves in the same direction.
    fn with_start(&self, p: P) -> Seg {
        match self {
            Seg::Line(_, b) => Seg::Line(p, *b),
            Seg::Cubic(a, c1, c2, b) => Seg::Cubic(p, [c1[0] + p[0] - a[0], c1[1] + p[1] - a[1]], *c2, *b),
        }
    }
    fn map(&self, f: &impl Fn(P) -> P) -> Seg {
        match self {
            Seg::Line(a, b) => Seg::Line(f(*a), f(*b)),
            Seg::Cubic(a, b, c, d) => Seg::Cubic(f(*a), f(*b), f(*c), f(*d)),
        }
    }
    /// Points along it, its start left out (a loop's points follow on from one another).
    fn flatten(&self, out: &mut Vec<P>) {
        match self {
            Seg::Line(_, b) => out.push(*b),
            Seg::Cubic(a, b, c, d) => {
                const N: usize = 32;
                for k in 1..=N {
                    let t = k as f64 / N as f64;
                    let u = 1.0 - t;
                    let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                    out.push([
                        w[0] * a[0] + w[1] * b[0] + w[2] * c[0] + w[3] * d[0],
                        w[0] * a[1] + w[1] * b[1] + w[2] * c[1] + w[3] * d[1],
                    ]);
                }
            }
        }
    }
}

/// A closed loop: each segment starts where the one before it ends, the last ends at the first's start.
pub type Loop = Vec<Seg>;

pub fn polygon(l: &Loop) -> Vec<P> {
    let mut out = Vec::new();
    for s in l {
        s.flatten(&mut out);
    }
    out
}

#[derive(Clone, Debug)]
pub struct Shape {
    pub colour: [u8; 3],
    /// Only the loops that bound material: a loop the fill rule fills on both sides is gone.
    pub loops: Vec<Loop>,
    /// For each loop, how many of the shape's other loops it lies in: 0 an outline, 1 a hole,
    /// 2 an island in a hole, and so on. Even depths bound material from outside.
    pub depth: Vec<usize>,
}

impl Shape {
    pub fn polygons(&self) -> Vec<Vec<P>> {
        self.loops.iter().map(polygon).collect()
    }
    /// Whether the point is in the shape's material (loops nested: inside, hole, inside again).
    pub fn contains(&self, p: P) -> bool {
        self.polygons().iter().filter(|poly| inside(poly, p)).count() % 2 == 1
    }
    /// The area its outlines enclose (holes not taken off).
    pub fn outline_area(&self) -> f64 {
        self.loops
            .iter()
            .zip(&self.depth)
            .filter(|(_, d)| **d == 0)
            .map(|(l, _)| area(&polygon(l)).abs())
            .sum()
    }
}

#[derive(Debug, Default)]
pub struct Notes {
    pub strokes: usize,
    pub gradients: usize,
    pub see_through: usize,
    pub texts: usize,
    pub images: usize,
    pub hidden: usize,
}

pub struct Drawing {
    pub shapes: Vec<Shape>,
    pub notes: Notes,
    /// The drawing's size as drawn, in the SVG's own units (for the report).
    pub drawn: [f64; 2],
}

impl Drawing {
    fn scale(&mut self, k: f64) {
        for s in &mut self.shapes {
            for l in &mut s.loops {
                for seg in l.iter_mut() {
                    *seg = seg.map(&|p: P| [p[0] * k, p[1] * k]);
                }
            }
        }
    }
    /// The farthest any shape reaches from the centre.
    pub fn radius(&self) -> f64 {
        self.shapes.iter().flat_map(|s| s.polygons()).flatten().map(|p| p[0].hypot(p[1])).fold(0.0, f64::max)
    }
    /// Its longest side.
    pub fn longest(&self) -> f64 {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in self.shapes.iter().flat_map(|s| s.polygons()).flatten() {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (hi[0] - lo[0]).max(hi[1] - lo[1])
    }
    /// Scaled so its longest side is `size`.
    pub fn fit_longest(&mut self, size: f64) {
        let k = size / self.longest();
        self.scale(k);
    }
    /// Scaled so it just fits in a circle of radius `r` about the centre.
    pub fn fit_radius(&mut self, r: f64) {
        let k = r / self.radius();
        self.scale(k);
    }
}

/// Read the SVG, centred on the origin with Y up, in the SVG's own units.
pub fn read(data: &[u8]) -> Result<Drawing, String> {
    let opt = usvg::Options::default();
    let tree = usvg::Tree::from_data(data, &opt).map_err(|e| format!("this is not an SVG file SolidCraft can read: {e}"))?;
    let mut notes = Notes::default();
    // Text needs fonts, which a plugin doesn't have: count it so the report can say to convert it.
    let text = String::from_utf8_lossy(data);
    notes.texts = text.matches("<text").count() + text.matches("<svg:text").count();
    let mut raw: Vec<(Option<[u8; 3]>, usvg::FillRule, Vec<Loop>)> = Vec::new();
    walk(tree.root(), &mut raw, &mut notes);
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for (_, _, loops) in &raw {
        for l in loops {
            for p in polygon(l) {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
    }
    if raw.is_empty() || hi[0] <= lo[0] && hi[1] <= lo[1] {
        return Err("the SVG has no filled shapes: a coaster is made from filled areas (convert strokes and text to paths first)".into());
    }
    let drawn = [hi[0] - lo[0], hi[1] - lo[1]];
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let place = |p: P| -> P { [p[0] - c[0], -(p[1] - c[1])] };
    let eps = drawn[0].max(drawn[1]) * 1e-5;
    // Lines this short are below what SolidCraft keeps as an edge (a 2 µm line on a 90 mm
    // coaster is dropped, and the loop around it opens); 1/1000 of the drawing is 0.09 mm there,
    // far below what a printer shows.
    let snap = drawn[0].max(drawn[1]) * 1e-3;
    let mut shapes = Vec::new();
    for (colour, rule, loops) in raw {
        let loops: Vec<Loop> =
            loops.iter().map(|l| tidy(l.iter().map(|s| s.map(&place)).collect(), snap)).collect();
        let colour = colour.unwrap_or([128, 128, 128]);
        if let Some(s) = boundaries(colour, rule, loops, eps) {
            shapes.push(s);
        }
    }
    Ok(Drawing { shapes, notes, drawn })
}

fn walk(g: &usvg::Group, out: &mut Vec<(Option<[u8; 3]>, usvg::FillRule, Vec<Loop>)>, notes: &mut Notes) {
    for node in g.children() {
        match node {
            usvg::Node::Group(g) => walk(g, out, notes),
            usvg::Node::Image(_) => notes.images += 1,
            usvg::Node::Text(_) => {}
            usvg::Node::Path(p) => {
                if p.stroke().is_some() {
                    notes.strokes += 1;
                }
                if !p.is_visible() {
                    notes.hidden += 1;
                    continue;
                }
                let Some(fill) = p.fill() else { continue };
                if fill.opacity().get() <= 0.0 {
                    continue;
                }
                if fill.opacity().get() < 1.0 {
                    notes.see_through += 1;
                }
                let colour = match fill.paint() {
                    usvg::Paint::Color(c) => Some([c.red, c.green, c.blue]),
                    usvg::Paint::LinearGradient(lg) => {
                        notes.gradients += 1;
                        lg.stops().first().map(|s| [s.color().red, s.color().green, s.color().blue])
                    }
                    usvg::Paint::RadialGradient(rg) => {
                        notes.gradients += 1;
                        rg.stops().first().map(|s| [s.color().red, s.color().green, s.color().blue])
                    }
                    usvg::Paint::Pattern(_) => {
                        notes.gradients += 1;
                        None
                    }
                };
                let Some(data) = p.data().clone().transform(p.abs_transform()) else { continue };
                let loops = loops_of(&data);
                if !loops.is_empty() {
                    out.push((colour, fill.rule(), loops));
                }
            }
        }
    }
}

fn pt(p: Point) -> P {
    [p.x as f64, p.y as f64]
}

/// The closed loops of a path; an open subpath is closed with a straight line, as a fill closes it.
fn loops_of(path: &usvg::tiny_skia_path::Path) -> Vec<Loop> {
    let mut loops = Vec::new();
    let mut cur: Loop = Vec::new();
    let mut start = [0.0; 2];
    let mut at = [0.0; 2];
    let close = |cur: &mut Loop, start: P, at: P, loops: &mut Vec<Loop>| {
        if !cur.is_empty() {
            if dist(at, start) > 0.0 {
                cur.push(Seg::Line(at, start));
            }
            let l = std::mem::take(cur);
            if l.len() >= 2 || matches!(l.first(), Some(Seg::Cubic(..))) {
                loops.push(l);
            }
        }
    };
    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(p) => {
                close(&mut cur, start, at, &mut loops);
                start = pt(p);
                at = start;
            }
            PathSegment::LineTo(p) => {
                let p = pt(p);
                if dist(p, at) > 0.0 {
                    cur.push(Seg::Line(at, p));
                }
                at = p;
            }
            PathSegment::QuadTo(c, p) => {
                let (c, p) = (pt(c), pt(p));
                let c1 = [at[0] + 2.0 / 3.0 * (c[0] - at[0]), at[1] + 2.0 / 3.0 * (c[1] - at[1])];
                let c2 = [p[0] + 2.0 / 3.0 * (c[0] - p[0]), p[1] + 2.0 / 3.0 * (c[1] - p[1])];
                cur.push(Seg::Cubic(at, c1, c2, p));
                at = p;
            }
            PathSegment::CubicTo(c1, c2, p) => {
                let p = pt(p);
                if !(dist(p, at) == 0.0 && dist(pt(c1), at) == 0.0 && dist(pt(c2), at) == 0.0) {
                    cur.push(Seg::Cubic(at, pt(c1), pt(c2), p));
                }
                at = p;
            }
            PathSegment::Close => {
                close(&mut cur, start, at, &mut loops);
                at = start;
            }
        }
    }
    close(&mut cur, start, at, &mut loops);
    // A loop with no area (a lone line drawn back on itself) bounds nothing.
    loops.retain(|l| area(&polygon(l)).abs() > 0.0);
    loops
}

/// Take out lines shorter than `snap`, the next segment starting where the line started. A path
/// that stops a hair short of its start (common in exported logos) gets such a line to close it.
/// Then give curves a direction at both ends.
fn tidy(mut l: Loop, snap: f64) -> Loop {
    let mut i = 0;
    while i < l.len() && l.len() > 2 {
        if matches!(l[i], Seg::Line(a, b) if dist(a, b) < snap) {
            let a = l[i].start();
            l.remove(i);
            let n = if i < l.len() { i } else { 0 };
            l[n] = l[n].with_start(a);
        } else {
            i += 1;
        }
    }
    // A curve whose control point sits on its end has no direction there, and SolidCraft's
    // booleans fail on it ("a vector of zero length has no direction"). Move the control point a
    // tenth of the way to the other one: the curve leaves in the same direction, barely changed.
    let on = snap * 1e-2;
    let toward = |p: P, q: P| [p[0] + (q[0] - p[0]) * 0.1, p[1] + (q[1] - p[1]) * 0.1];
    for s in l.iter_mut() {
        if let Seg::Cubic(a, c1, c2, b) = *s {
            let (s1, s2) = (dist(a, c1) < on, dist(b, c2) < on);
            *s = match (s1, s2) {
                (true, true) => Seg::Line(a, b),
                // Toward the other control point, or the far end if that one sits here too.
                (true, false) => Seg::Cubic(a, toward(a, if dist(a, c2) < on { b } else { c2 }), c2, b),
                (false, true) => Seg::Cubic(a, c1, toward(b, if dist(b, c1) < on { a } else { c1 }), b),
                _ => continue,
            };
        }
    }
    l
}

/// Keep the loops that bound material under the path's fill rule: one side filled, the other
/// not. Nested loops then alternate material and hole, as a sketch profile reads them.
fn boundaries(colour: [u8; 3], rule: usvg::FillRule, loops: Vec<Loop>, eps: f64) -> Option<Shape> {
    let polys: Vec<Vec<P>> = loops.iter().map(polygon).collect();
    let filled = |p: P| -> bool {
        match rule {
            usvg::FillRule::EvenOdd => polys.iter().filter(|q| inside(q, p)).count() % 2 == 1,
            usvg::FillRule::NonZero => polys.iter().map(|q| winding(q, p)).sum::<i32>() != 0,
        }
    };
    let mut keep = Vec::new();
    for i in 0..loops.len() {
        // Just either side of the middle of its longest flattened edge.
        let poly = &polys[i];
        let n = poly.len();
        let (mut best, mut at) = (0.0, 0);
        for j in 0..n {
            let d = dist(poly[j], poly[(j + 1) % n]);
            if d > best {
                best = d;
                at = j;
            }
        }
        let (a, b) = (poly[at], poly[(at + 1) % n]);
        let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let nrm = [-(b[1] - a[1]) / best, (b[0] - a[0]) / best];
        let e = eps.max(best * 1e-4);
        let one = filled([m[0] + nrm[0] * e, m[1] + nrm[1] * e]);
        let two = filled([m[0] - nrm[0] * e, m[1] - nrm[1] * e]);
        if one != two {
            keep.push(i);
        }
    }
    if keep.is_empty() {
        return None;
    }
    let loops: Vec<Loop> = keep.iter().map(|i| loops[*i].clone()).collect();
    let polys: Vec<Vec<P>> = keep.iter().map(|i| polys[*i].clone()).collect();
    let depth = (0..polys.len())
        .map(|i| (0..polys.len()).filter(|&j| j != i && polys[i].iter().all(|p| inside(&polys[j], *p))).count())
        .collect();
    Some(Shape { colour, loops, depth })
}

pub fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub fn area(poly: &[P]) -> f64 {
    let n = poly.len();
    (0..n).map(|i| poly[i][0] * poly[(i + 1) % n][1] - poly[(i + 1) % n][0] * poly[i][1]).sum::<f64>() / 2.0
}

pub fn inside(poly: &[P], p: P) -> bool {
    let n = poly.len();
    let mut c = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
            c = !c;
        }
    }
    c
}

fn winding(poly: &[P], p: P) -> i32 {
    let n = poly.len();
    let mut w = 0;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let cross = (b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1]);
        if a[1] <= p[1] {
            if b[1] > p[1] && cross > 0.0 {
                w += 1;
            }
        } else if b[1] <= p[1] && cross < 0.0 {
            w -= 1;
        }
    }
    w
}

/// Whether two shapes' material may overlap: their outlines cross, or one lies in the other.
pub fn overlap(a: &Shape, b: &Shape) -> bool {
    let (pa, pb) = (a.polygons(), b.polygons());
    let bbox = |ps: &[Vec<P>]| {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in ps.iter().flatten() {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    };
    let ((la, ha), (lb, hb)) = (bbox(&pa), bbox(&pb));
    if ha[0] < lb[0] || hb[0] < la[0] || ha[1] < lb[1] || hb[1] < la[1] {
        return false;
    }
    if pa.iter().flatten().any(|p| b.contains(*p)) || pb.iter().flatten().any(|p| a.contains(*p)) {
        return true;
    }
    // Edges crossing with no point of either inside the other (two bars in a cross).
    let edges = |ps: &[Vec<P>]| -> Vec<(P, P)> {
        ps.iter().flat_map(|q| (0..q.len()).map(move |i| (q[i], q[(i + 1) % q.len()]))).collect()
    };
    let (ea, eb) = (edges(&pa), edges(&pb));
    ea.iter().any(|(a1, a2)| eb.iter().any(|(b1, b2)| crosses(*a1, *a2, *b1, *b2)))
}

fn crosses(a: P, b: P, c: P, d: P) -> bool {
    let o = |p: P, q: P, r: P| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    let (d1, d2, d3, d4) = (o(c, d, a), o(c, d, b), o(a, b, c), o(a, b, d));
    (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
}

/// Whether `top`'s material covers all of `under`'s: then `under` shows nowhere. Points on
/// either's edge count as covered: shapes drawn edge to edge are common, and the flattened
/// curves stand off the true ones by a little.
pub fn covers(top: &Shape, under: &Shape) -> bool {
    let (pt, pu) = (top.polygons(), under.polygons());
    let eps = tolerance(&pt).max(tolerance(&pu));
    pu.iter().flatten().all(|p| top.contains(*p) || near_edge(&pt, *p, eps))
        // No hole or edge of `top` inside `under`, where `under` would show through.
        && !pt.iter().flatten().any(|p| under.contains(*p) && !near_edge(&pu, *p, eps))
}

fn tolerance(ps: &[Vec<P>]) -> f64 {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in ps.iter().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    dist(lo, hi) * 1e-3
}

fn near_edge(ps: &[Vec<P>], p: P, eps: f64) -> bool {
    ps.iter().any(|q| {
        (0..q.len()).any(|i| {
            let (a, b) = (q[i], q[(i + 1) % q.len()]);
            let e = [b[0] - a[0], b[1] - a[1]];
            let l2 = e[0] * e[0] + e[1] * e[1];
            let t = if l2 > 0.0 { (((p[0] - a[0]) * e[0] + (p[1] - a[1]) * e[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
            dist(p, [a[0] + t * e[0], a[1] + t * e[1]]) < eps
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(data: &[u8], size: f64) -> Result<Drawing, String> {
        let mut d = super::read(data)?;
        d.fit_longest(size);
        Ok(d)
    }

    fn svg(body: &str) -> Vec<u8> {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">{body}</svg>"#).into_bytes()
    }

    #[test]
    fn scaled_centred_and_y_up() {
        let d = read(&svg(r##"<rect x="10" y="20" width="40" height="20" fill="#ff0000"/>"##), 80.0).unwrap();
        assert_eq!(d.shapes.len(), 1);
        let s = &d.shapes[0];
        assert_eq!(s.colour, [255, 0, 0]);
        let poly = polygon(&s.loops[0]);
        let xs: Vec<f64> = poly.iter().map(|p| p[0]).collect();
        let ys: Vec<f64> = poly.iter().map(|p| p[1]).collect();
        let r = |v: &[f64], f: fn(f64, f64) -> f64, s: f64| v.iter().cloned().fold(s, f);
        assert!((r(&xs, f64::max, -1e9) - 40.0).abs() < 1e-6 && (r(&xs, f64::min, 1e9) + 40.0).abs() < 1e-6);
        assert!((r(&ys, f64::max, -1e9) - 20.0).abs() < 1e-6 && (r(&ys, f64::min, 1e9) + 20.0).abs() < 1e-6);
        // The rect's top edge (y = 20 in the SVG) is the coaster's top (y up).
        assert!(s.contains([0.0, 19.0]) && !s.contains([0.0, 21.0]));
    }

    #[test]
    fn holes_follow_the_fill_rule() {
        // A ring drawn as two circles the same way round: non-zero fills the middle, even-odd not.
        let same = "M 10 50 A 40 40 0 1 0 90 50 A 40 40 0 1 0 10 50 Z M 30 50 A 20 20 0 1 0 70 50 A 20 20 0 1 0 30 50 Z";
        let back = "M 10 50 A 40 40 0 1 0 90 50 A 40 40 0 1 0 10 50 Z M 30 50 A 20 20 0 1 1 70 50 A 20 20 0 1 1 30 50 Z";
        for (d, rule, holes) in [(same, "nonzero", false), (same, "evenodd", true), (back, "nonzero", true)] {
            let s = &read(&svg(&format!(r#"<path d="{d}" fill-rule="{rule}"/>"#)), 80.0).unwrap().shapes[0];
            assert_eq!(s.loops.len(), if holes { 2 } else { 1 }, "{rule}");
            assert_eq!(s.contains([0.0, 0.0]), !holes);
            assert!(s.contains([30.0, 0.0]));
            assert_eq!(s.depth.iter().filter(|d| **d == 0).count(), 1);
        }
    }

    #[test]
    fn a_path_that_stops_just_short_closes_without_a_tiny_line() {
        // The hole's path ends 0.01 short of its start and has no Z, as in an exported logo's R.
        let d = "M 10 10 H 90 V 90 H 10 Z M 40.01 60 H 40 V 40 H 60 V 60 H 40.02";
        let s = &read(&svg(&format!(r#"<path d="{d}" fill-rule="evenodd"/>"#)), 80.0).unwrap().shapes[0];
        assert_eq!(s.loops.len(), 2);
        assert!(!s.contains([0.0, 0.0]) && s.contains([30.0, 0.0]));
        for l in &s.loops {
            for (i, seg) in l.iter().enumerate() {
                assert!(dist(seg.start(), seg.end()) > 0.1, "a tiny segment is left");
                assert_eq!(seg.end(), l[(i + 1) % l.len()].start(), "the loop is not closed");
            }
        }
    }

    #[test]
    fn curves_get_a_direction_at_both_ends() {
        // First curve: control point on its start. Second: control point on its end. Third: both
        // control points on the ends, a straight line.
        let d = "M 10 50 C 10 50 30 10 50 10 C 70 10 90 50 90 50 C 90 50 10 50 10 50 Z";
        let s = &read(&svg(&format!(r#"<path d="{d}"/>"#)), 80.0).unwrap().shapes[0];
        let l = &s.loops[0];
        assert_eq!(l.len(), 3);
        for seg in l {
            if let Seg::Cubic(a, c1, c2, b) = seg {
                assert!(dist(*a, *c1) > 1.0 && dist(*b, *c2) > 1.0, "{seg:?}");
            }
        }
        assert!(matches!(l[2], Seg::Line(..)));
        // The curve still leaves in the same direction: toward the other control point.
        let Seg::Cubic(a, c1, c2, _) = l[0] else { panic!() };
        let (u, v) = ([c1[0] - a[0], c1[1] - a[1]], [c2[0] - a[0], c2[1] - a[1]]);
        assert!((u[0] * v[1] - u[1] * v[0]).abs() < 1e-9);
    }

    #[test]
    fn styles_groups_and_order() {
        let d = read(
            &svg(r##"<style>.r{fill:#ee222f}</style>
            <g transform="translate(50 50)"><circle r="40" fill="white"/><path class="r" d="M0 -40 A40 40 0 0 0 0 40 Z"/></g>
            <line x1="0" y1="0" x2="100" y2="100" stroke="black"/>"##),
            100.0,
        )
        .unwrap();
        assert_eq!(d.shapes.iter().map(|s| s.colour).collect::<Vec<_>>(), vec![[255, 255, 255], [0xee, 0x22, 0x2f]]);
        assert_eq!(d.notes.strokes, 1);
        assert!(overlap(&d.shapes[0], &d.shapes[1]));
        assert!(covers(&d.shapes[0], &d.shapes[1]) && !covers(&d.shapes[1], &d.shapes[0]));
    }

    #[test]
    fn separate_shapes_do_not_overlap() {
        let d = read(&svg(r#"<rect x="0" y="0" width="10" height="10"/><rect x="20" y="0" width="10" height="10"/><rect x="5" y="-5" width="2" height="30"/>"#), 30.0).unwrap();
        assert!(!overlap(&d.shapes[0], &d.shapes[1]));
        // A bar across the first square with no corner inside it: still an overlap.
        assert!(overlap(&d.shapes[0], &d.shapes[2]));
    }

    #[test]
    fn fits_a_circle_by_its_farthest_point() {
        let mut d = super::read(&svg(r#"<circle cx="50" cy="50" r="40"/><rect x="45" y="45" width="10" height="10" fill="red"/>"#)).unwrap();
        d.fit_radius(42.0);
        assert!((d.radius() - 42.0).abs() < 1e-9);
        assert!((d.longest() - 84.0).abs() < 0.1, "{}", d.longest());
    }

    #[test]
    fn nothing_filled_is_refused() {
        assert!(read(&svg(r#"<line x1="0" y1="0" x2="10" y2="10" stroke="black"/>"#), 80.0).is_err());
        assert!(read(b"not svg", 80.0).is_err());
    }
}
