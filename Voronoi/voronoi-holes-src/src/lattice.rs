//! The regular patterns: cells of one shape on a grid, centred on the face and turned by an
//! angle. No host calls, so it is unit-tested. Each cell comes counter-clockwise, ready for
//! the same inset, rounding and border check as the Voronoi cells.

use crate::voronoi::{P, area};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pattern {
    Voronoi,
    Honeycomb,
    Square,
    Diamond,
    Triangle,
    Round,
}

impl Pattern {
    pub fn parse(s: &str) -> Option<Pattern> {
        Some(match s {
            "voronoi" => Pattern::Voronoi,
            "honeycomb" => Pattern::Honeycomb,
            "square" => Pattern::Square,
            "diamond" => Pattern::Diamond,
            "triangle" => Pattern::Triangle,
            "round" => Pattern::Round,
            _ => return None,
        })
    }
}

const R3: f64 = 1.732_050_807_568_877_2; // √3

/// The cells of a regular pattern that reach into the box `lo`..`hi`, the grid centred on
/// `centre` and turned by `angle` degrees. `size` is the distance between the centres of
/// neighbouring cells; for triangles, the length of a side. Round holes come as their centres,
/// each a one-point "cell".
pub fn cells(pattern: Pattern, size: f64, angle: f64, centre: P, lo: P, hi: P) -> Vec<Vec<P>> {
    let s = size;
    // Far enough out to cover the box whatever the angle.
    let reach = ((hi[0] - lo[0]).hypot(hi[1] - lo[1])) / 2.0 + 2.0 * s;
    let (sin, cos) = angle.to_radians().sin_cos();
    let place = |p: P| -> P { [centre[0] + p[0] * cos - p[1] * sin, centre[1] + p[0] * sin + p[1] * cos] };
    let mut out: Vec<Vec<P>> = Vec::new();
    let mut push = |local: Vec<P>| {
        // Keep it when it reaches into the box.
        let world: Vec<P> = local.iter().map(|p| place(*p)).collect();
        let (mut a, mut b) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in &world {
            for k in 0..2 {
                a[k] = a[k].min(p[k]);
                b[k] = b[k].max(p[k]);
            }
        }
        if b[0] >= lo[0] && a[0] <= hi[0] && b[1] >= lo[1] && a[1] <= hi[1] {
            out.push(world);
        }
    };
    match pattern {
        Pattern::Voronoi => {}
        Pattern::Square => {
            let n = (reach / s).ceil() as i64;
            for i in -n..=n {
                for j in -n..=n {
                    let (x, y, h) = (i as f64 * s, j as f64 * s, s / 2.0);
                    push(vec![[x - h, y - h], [x + h, y - h], [x + h, y + h], [x - h, y + h]]);
                }
            }
        }
        Pattern::Honeycomb | Pattern::Round => {
            // Rows of centres s apart, every other row shifted half a step: each centre has six
            // neighbours s away. A honeycomb cell is the hexagon round its centre.
            let row = s * R3 / 2.0;
            let (n, m) = ((reach / s).ceil() as i64 + 1, (reach / row).ceil() as i64 + 1);
            for j in -m..=m {
                let shift = if j.rem_euclid(2) == 1 { s / 2.0 } else { 0.0 };
                for i in -n..=n {
                    let c = [i as f64 * s + shift, j as f64 * row];
                    if pattern == Pattern::Round {
                        push(vec![c]);
                    } else {
                        let r = s / R3;
                        push((0..6)
                            .map(|k| {
                                let a = (30.0 + 60.0 * k as f64).to_radians();
                                [c[0] + r * a.cos(), c[1] + r * a.sin()]
                            })
                            .collect());
                    }
                }
            }
        }
        Pattern::Diamond => {
            // Rhombi with 60° and 120° corners: s wide, s·√3 tall, rows half a height apart.
            let (hw, hh) = (s / 2.0, s * R3 / 2.0);
            let (n, m) = ((reach / s).ceil() as i64 + 1, (reach / hh).ceil() as i64 + 1);
            for j in -m..=m {
                let shift = if j.rem_euclid(2) == 1 { hw } else { 0.0 };
                for i in -n..=n {
                    let c = [i as f64 * s + shift, j as f64 * hh];
                    push(vec![[c[0], c[1] - hh], [c[0] + hw, c[1]], [c[0], c[1] + hh], [c[0] - hw, c[1]]]);
                }
            }
        }
        Pattern::Triangle => {
            // Rows of triangles pointing up and down, side s; every other row shifted half a side.
            // A corner where six triangles meet sits on the centre: a half turn maps the grid
            // onto itself there (about a triangle's middle it would not).
            let h = s * R3 / 2.0;
            let (n, m) = ((reach / s).ceil() as i64 + 1, (reach / h).ceil() as i64 + 1);
            for j in -m..=m {
                let y0 = j as f64 * h;
                let shift = if j.rem_euclid(2) == 1 { s / 2.0 } else { 0.0 };
                for i in -n..=n {
                    let x0 = i as f64 * s + shift;
                    push(vec![[x0, y0], [x0 + s, y0], [x0 + s / 2.0, y0 + h]]);
                    push(vec![[x0 + s, y0], [x0 + 1.5 * s, y0 + h], [x0 + s / 2.0, y0 + h]]);
                }
            }
        }
    }
    // Counter-clockwise, as the inset needs (a turn keeps it so; this is for safety).
    for c in out.iter_mut() {
        if c.len() >= 3 && area(c) < 0.0 {
            c.reverse();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every pattern tiles the plane: the cells inside a window cover it once. Checked by the
    /// area of the cells clipped to the window.
    fn covers(pattern: Pattern, size: f64, angle: f64) {
        let (lo, hi) = ([-30.0, -20.0], [30.0, 20.0]);
        let cells = cells(pattern, size, angle, [1.3, -0.7], lo, hi);
        let mut sum = 0.0;
        for c in &cells {
            let mut p = c.clone();
            for (n, k) in [([1.0, 0.0], hi[0]), ([-1.0, 0.0], -lo[0]), ([0.0, 1.0], hi[1]), ([0.0, -1.0], -lo[1])] {
                p = crate::voronoi::clip(&p, n, k);
                if p.len() < 3 {
                    break;
                }
            }
            if p.len() >= 3 {
                sum += area(&p);
            }
        }
        assert!((sum - 2400.0).abs() < 1e-6, "{pattern:?} at {angle}°: {sum}");
        assert!(cells.iter().all(|c| area(c) > 0.0));
    }

    #[test]
    fn patterns_tile_the_plane() {
        for p in [Pattern::Square, Pattern::Honeycomb, Pattern::Diamond, Pattern::Triangle] {
            for a in [0.0, 17.0, 90.0] {
                covers(p, 7.0, a);
            }
        }
    }

    #[test]
    fn cell_sizes() {
        let one = |p: Pattern| cells(p, 10.0, 0.0, [0.0, 0.0], [-1.0, -1.0], [1.0, 1.0]);
        // A square 10 x 10, a hexagon 10 across its flats, a 60° rhombus 10 wide, triangles of side 10.
        assert!(one(Pattern::Square).iter().any(|c| (area(c) - 100.0).abs() < 1e-9));
        assert!(one(Pattern::Honeycomb).iter().any(|c| (area(c) - 100.0 * R3 / 2.0).abs() < 1e-9));
        assert!(one(Pattern::Diamond).iter().any(|c| (area(c) - 100.0 * R3 / 2.0).abs() < 1e-9));
        assert!(one(Pattern::Triangle).iter().any(|c| (area(c) - 100.0 * R3 / 4.0).abs() < 1e-9));
        // Round holes: centres, six neighbours at 10.
        let r = cells(Pattern::Round, 10.0, 0.0, [0.0, 0.0], [-25.0, -25.0], [25.0, 25.0]);
        let o = r.iter().find(|c| c[0][0].abs() < 1e-9 && c[0][1].abs() < 1e-9).unwrap()[0];
        let near = r.iter().filter(|c| ((c[0][0] - o[0]).hypot(c[0][1] - o[1]) - 10.0).abs() < 1e-9).count();
        assert_eq!(near, 6);
    }

    #[test]
    fn centred_on_the_face() {
        // A half turn about the centre maps the grid onto itself, so a face that is symmetric
        // gets a symmetric pattern: every cell has its twin across the centre.
        for p in [Pattern::Square, Pattern::Honeycomb, Pattern::Diamond, Pattern::Triangle, Pattern::Round] {
            for a in [0.0, 17.0] {
                let c = [5.0, 3.0];
                let cs = cells(p, 10.0, a, c, [-25.0, -27.0], [35.0, 33.0]);
                let same = |x: &[P], y: &[P]| {
                    x.len() == y.len() && x.iter().all(|q| y.iter().any(|t| (q[0] - t[0]).hypot(q[1] - t[1]) < 1e-9))
                };
                for x in &cs {
                    let twin: Vec<P> = x.iter().map(|q| [2.0 * c[0] - q[0], 2.0 * c[1] - q[1]]).collect();
                    assert!(cs.iter().any(|y| same(&twin, y)), "{p:?} at {a}°: {x:?}");
                }
            }
        }
    }

    /// The walls come out the width asked for: between neighbouring holes (each its core
    /// grown by the corner radius) the narrowest gap is the wall, never less.
    #[test]
    fn walls_are_even() {
        use crate::voronoi::{distance_to, hole};
        let gap = |a: &[P], b: &[P]| {
            let one = a.iter().map(|p| distance_to(b, *p)).fold(f64::MAX, f64::min);
            let two = b.iter().map(|p| distance_to(a, *p)).fold(f64::MAX, f64::min);
            one.min(two)
        };
        for p in [Pattern::Square, Pattern::Honeycomb, Pattern::Diamond, Pattern::Triangle] {
            for (wall, r) in [(2.0, 2.0), (1.0, 0.5), (2.0, 0.0)] {
                let cs = cells(p, 12.0, 17.0, [0.0, 0.0], [-15.0, -15.0], [15.0, 15.0]);
                let holes: Vec<Vec<P>> = cs.iter().filter_map(|c| hole(c, wall, r)).map(|h| h.core).collect();
                assert_eq!(holes.len(), cs.len(), "{p:?}");
                let mut least = f64::MAX;
                for i in 0..holes.len() {
                    for j in i + 1..holes.len() {
                        least = least.min(gap(&holes[i], &holes[j]) - 2.0 * r);
                    }
                }
                assert!((least - wall).abs() < 1e-9, "{p:?} wall {wall} r {r}: {least}");
            }
        }
    }
}
