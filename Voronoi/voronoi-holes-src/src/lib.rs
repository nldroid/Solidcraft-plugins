//! Voronoi Holes: a SolidCraft command plugin.
//!
//! Click a flat face of a part. The plugin cuts a Voronoi pattern of round-cornered holes
//! through it, leaving a lattice of walls of one width. Holes keep a solid border clear of the
//! face's edges and of any hole already in it; cells that would cross that border are left out
//! whole, never clipped. The seed makes the pattern: the same seed gives the same holes.
//!
//! The holes are drawn on a sketch on the face, so they move with the face, and cut through the
//! part in one extrude.

wit_bindgen::generate!({ path: "wit", world: "command-plugin" });

mod lattice;
mod voronoi;

use craft::plugin::commands;
use craft::plugin::types::{CommandFailure, FieldFailure, PluginError};
use serde_json::{Value, json};
use lattice::Pattern;
use voronoi::{P, Rng};

struct Plugin;

impl exports::craft::plugin::entry::Guest for Plugin {
    fn execute(entry: String, params: String) -> Result<String, PluginError> {
        let params: Value = serde_json::from_str(&params).map_err(|e| invalid("params", e))?;
        match entry.as_str() {
            "cut-voronoi" => cut_voronoi(&params).map(|v| v.to_string()),
            _ => Err(invalid("entry", format!("no entry `{entry}`"))),
        }
    }
}

export!(Plugin);

type V3 = [f64; 3];

/// The host answers at most this many calls in one run.
const HOST_CALLS: usize = 256;
/// Calls kept back for everything but sampling and drawing.
const FIXED_CALLS: usize = 20;
/// Points per `inspect.classify_points` call.
const CHUNK: usize = 256;
/// Corners rounded, or lines fixed, in one call.
const PER_CALL: usize = 500;
/// Sample points the cells are evened out over: at most this many calls.
const MASK_CALLS: usize = 8;
/// The most cells one run makes: each hole is one call to draw.
const MAX_CELLS: u64 = 150;
/// The border is checked this far out at least, so a hole never touches an edge.
const MIN_CHECK: f64 = 0.05;
/// The holes along the edges are laid out this much past the border, so the check of the
/// border, made on sample points, has room to pass them, mm.
const MARGIN: f64 = 0.25;

struct Settings {
    pattern: Pattern,
    /// Regular patterns: from a cell's centre to the next one's (a triangle's side), and the
    /// grid's turn, degrees.
    size: f64,
    angle: f64,
    cells: usize,
    wall: f64,
    radius: f64,
    border: f64,
    relax: usize,
    seed: u64,
}

fn settings(params: &Value) -> Result<Settings, PluginError> {
    let num = |field: &str, default: f64| -> Result<f64, PluginError> {
        match &params[field] {
            Value::Null => Ok(default),
            Value::String(t) => t.trim().parse().map_err(|e| invalid(field, e)),
            v => v.as_f64().ok_or_else(|| invalid(field, "a number")),
        }
    };
    let whole = |field: &str, default: u64, lo: u64, hi: u64| -> Result<u64, PluginError> {
        let v = num(field, default as f64)?;
        if v.fract() != 0.0 || v < lo as f64 || v > hi as f64 {
            return Err(invalid(field, format!("a whole number from {lo} to {hi}")));
        }
        Ok(v as u64)
    };
    let pattern = match &params["pattern"] {
        Value::Null => Pattern::Voronoi,
        v => v
            .as_str()
            .and_then(Pattern::parse)
            .ok_or_else(|| invalid("pattern", "voronoi, honeycomb, square, diamond, triangle or round"))?,
    };
    let s = Settings {
        pattern,
        size: num("size", if pattern == Pattern::Round { 8.0 } else if pattern == Pattern::Triangle { 20.0 } else { 10.0 })?,
        angle: num("angle", 0.0)?,
        cells: whole("cells", 40, 2, MAX_CELLS)? as usize,
        wall: num("wall", 2.0)?,
        radius: num("radius", 2.0)?,
        border: num("border", 5.0)?,
        relax: whole("relax", 5, 0, 50)? as usize,
        seed: whole("seed", 1, 0, 999_999)?,
    };
    if !(s.wall >= 0.2 && s.wall <= 100.0) {
        return Err(invalid("wall", "from 0.2 to 100 mm"));
    }
    if !(s.radius >= 0.0 && s.radius <= 100.0) {
        return Err(invalid("radius", "from 0 to 100 mm"));
    }
    if !(s.border >= 0.0 && s.border <= 1000.0) {
        return Err(invalid("border", "from 0 to 1000 mm"));
    }
    if !(s.size >= 1.0 && s.size <= 1000.0) {
        return Err(invalid("size", "from 1 to 1000 mm"));
    }
    if !(s.angle.abs() <= 360.0) {
        return Err(invalid("angle", "from -360 to 360 degrees"));
    }
    if s.pattern == Pattern::Round && s.size - s.wall < 0.2 {
        return Err(invalid("size", "larger than the wall: a round hole is the cell size minus the wall across"));
    }
    Ok(s)
}

// ---------------------------------------------------------------------------------------------
// The entry
// ---------------------------------------------------------------------------------------------

fn cut_voronoi(params: &Value) -> Result<Value, PluginError> {
    let s = settings(params)?;
    let mut calls = Calls(0);
    let face = read_face(params, &mut calls)?;
    let mut notes: Vec<String> = Vec::new();

    // Name this run after the Voronoi cuts the design already has (names are the design's own).
    let had = calls.run("model.body_features", json!({}))?;
    let names: Vec<String> = had["bodies"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|b| b["features"].as_array().cloned().unwrap_or_default())
        .filter_map(|f| f["name"].as_str().map(String::from))
        .collect();
    let base = match s.pattern {
        Pattern::Voronoi => "Voronoi holes",
        Pattern::Honeycomb => "Honeycomb holes",
        Pattern::Square => "Square holes",
        Pattern::Diamond => "Diamond holes",
        Pattern::Triangle => "Triangle holes",
        Pattern::Round => "Round holes",
    };
    let cut_name = (1..)
        .map(|k| if k == 1 { base.to_string() } else { format!("{base} {k}") })
        .find(|n| !names.contains(n))
        .unwrap_or_default();
    let sketch_name = format!("{cut_name} sketch");

    // The sketch lies on the face and moves with it; nothing of the face is projected into it,
    // so its only profiles are the holes.
    calls.run(
        "sketch.create",
        json!({"plane": {"face": face.picked, "body": face.body, "index": face.index}, "project_edges": false, "name": sketch_name}),
    )?;
    let frame = sketch_frame(&sketch_name, &mut calls)?;
    let to_2d = |q: V3| -> P {
        let d = sub(q, frame.origin);
        [dot(d, frame.x), dot(d, frame.y)]
    };
    let to_3d = |p: P| -> V3 { add(add(frame.origin, scale(frame.x, p[0])), scale(frame.y, p[1])) };

    // The face's extent and its edges, in the sketch's coordinates.
    let edges: Vec<[P; 3]> =
        face_edge_points(&face, &mut calls)?.into_iter().map(|e| [to_2d(e[0]), to_2d(e[1]), to_2d(e[2])]).collect();
    if edges.is_empty() {
        return Err(invalid("face", "could not find the face's edges"));
    }
    let edge_pts: Vec<P> = edges.iter().flatten().copied().collect();
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for e in &edges {
        let (a, b) = voronoi::edge_box(e[0], e[1], e[2]);
        for k in 0..2 {
            lo[k] = lo[k].min(a[k]);
            hi[k] = hi[k].max(b[k]);
        }
    }
    // Room round the face, so there are samples off it all the way round.
    let pad = 0.05 * (hi[0] - lo[0]).max(hi[1] - lo[1]);
    lo = [lo[0] - pad, lo[1] - pad];
    hi = [hi[0] + pad, hi[1] + pad];
    let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);

    // Sample points on the face: where seeds go, and what the cells are evened out over.
    let budget = MASK_CALLS * CHUNK;
    let spacing = (w * h / budget as f64).sqrt();
    let (nx, ny) = ((w / spacing).floor() as usize, (h / spacing).floor() as usize);
    let grid: Vec<P> = (0..nx)
        .flat_map(|i| (0..ny).map(move |j| [lo[0] + (i as f64 + 0.5) * spacing, lo[1] + (j as f64 + 0.5) * spacing]))
        .collect();
    let on = on_face(&face, &grid.iter().map(|p| to_3d(*p)).collect::<Vec<_>>(), &mut calls)?;
    let outs: Vec<P> = grid.iter().zip(&on).filter(|(_, ok)| !**ok).map(|(p, _)| *p).collect();
    let mask = Grid { lo, spacing, nx, ny, on: on.clone() };
    let reach = s.radius + s.border.max(MIN_CHECK);
    let round = s.pattern == Pattern::Round;
    // A round hole is everything within its radius of its centre: a speck of a core.
    let round_r = (s.size - s.wall) / 2.0;
    let reach = if round { round_r + s.border.max(MIN_CHECK) } else { reach };

    let (mut holes, cells_count, too_small) = if s.pattern == Pattern::Voronoi {
        voronoi_holes(&s, &face, &grid, &on, &outs, &mask, spacing, lo, hi, &to_3d, &mut calls)?
    } else {
        // The grid centred on the face. Cells whose middle is off the face are not counted;
        // those that run off it, or into the border, are left out on the sample grid first (no
        // host calls), then checked exactly below.
        let centre = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        let mut count = 0;
        let mut small = 0;
        let mut out = Vec::new();
        for c in lattice::cells(s.pattern, s.size, s.angle, centre, lo, hi) {
            let middle = if round { c[0] } else { voronoi::centroid(&c) };
            if !mask.on(middle) {
                continue;
            }
            count += 1;
            let h = if round {
                let e = 1e-4;
                Some(voronoi::Hole {
                    corners: Vec::new(),
                    core: vec![[middle[0] - e, middle[1] - e], [middle[0] + e, middle[1] - e], [middle[0], middle[1] + 2.0 * e]],
                    radius: round_r,
                })
            } else {
                voronoi::hole(&c, s.wall, s.radius)
            };
            match h {
                Some(h) => {
                    // Only the clear misses: the grid is a sample apart, so a ring one spacing in
                    // stands for the real one. Close calls go on to the exact check.
                    if voronoi::ring(&h.core, (reach - spacing).max(0.0), spacing).iter().all(|p| mask.on(*p)) {
                        out.push(h);
                    }
                }
                None => small += 1,
            }
        }
        (out, count, small)
    };

    // Whole cells only: a hole stays when everything within the border of it is on the face.
    // The face's own edges (an existing hole's too) must stay out of that ring...
    // Every hole is one call to draw: refuse before the check uses up the calls.
    let room = HOST_CALLS.saturating_sub(calls.0 + FIXED_CALLS + 4);
    if holes.len() > room {
        let hint = if s.pattern == Pattern::Voronoi {
            "use fewer cells".to_string()
        } else {
            format!("use a larger cell size (about {} mm or more)", r2(s.size * (holes.len() as f64 / room as f64).sqrt() + 0.05))
        };
        return Err(invalid(
            if s.pattern == Pattern::Voronoi { "cells" } else { "size" },
            format!("{} holes are too many for one run (at most about {room}): {hint}", holes.len()),
        ));
    }
    holes.retain(|h| edge_pts.iter().all(|p| voronoi::distance_to(&h.core, *p) >= reach));
    // ...and the ring itself must lie on the face. Sample it as finely as the calls left allow.
    let left = HOST_CALLS.saturating_sub(calls.0 + FIXED_CALLS + holes.len());
    let perimeter: f64 = holes.iter().map(|h| ring_length(&h.core, reach)).sum();
    let step = (perimeter / (left.max(1) * CHUNK) as f64).max(0.25);
    if step > 2.0 {
        notes.push(format!("the border was checked at points {} mm apart: look along the face's edges", r2(step)));
    }
    let rings: Vec<Vec<P>> = holes.iter().map(|h| voronoi::ring(&h.core, reach, step)).collect();
    let flat: Vec<V3> = rings.iter().flatten().map(|p| to_3d(*p)).collect();
    let on = on_face(&face, &flat, &mut calls)?;
    let mut k = 0;
    let mut keep = Vec::with_capacity(holes.len());
    for r in &rings {
        keep.push(on[k..k + r.len()].iter().all(|b| *b));
        k += r.len();
    }
    let mut it = keep.iter();
    holes.retain(|_| *it.next().unwrap_or(&false));
    let crossing = cells_count - too_small - holes.len();

    if holes.is_empty() {
        return Err(invalid(
            "face",
            format!(
                "no cell fits inside the border: of {} cells, {} are too small for the wall and corners and {} would cross the border. Use {}, a thinner wall or a narrower border",
                cells_count, too_small, crossing,
                if s.pattern == Pattern::Voronoi { "fewer cells" } else { "a smaller cell size" }
            ),
        ));
    }
    if calls.0 + holes.len() + 2 * holes.len().div_ceil(PER_CALL / 4) + 6 > HOST_CALLS {
        return Err(invalid(
            if s.pattern == Pattern::Voronoi { "cells" } else { "size" },
            "too many holes to draw in one run: use fewer cells, or a larger cell size",
        ));
    }

    // Draw: one closed outline per hole, then every corner rounded at once and the outlines
    // fixed where they are.
    let mut corners: Vec<String> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    for h in holes.iter().filter(|_| round) {
        let c = middle_of(h);
        let drawn = calls.run("sketch.circle.center", json!({"center": [r6v(c[0]), r6v(c[1])], "radius": r6v(h.radius)}))?;
        let made = ids(&drawn["created"]["curves"]);
        if made.len() != 1 {
            return Err(failed("sketch.circle.center", format!("a round hole came out wrong: {drawn}")));
        }
        lines.extend(made);
    }
    for h in holes.iter().filter(|_| !round) {
        let pts: Vec<[f64; 2]> = h.corners.iter().map(|p| [r6v(p[0]), r6v(p[1])]).collect();
        let drawn = calls.run("sketch.line", json!({"points": pts, "closed": true, "connect": false}))?;
        let c = ids(&drawn["created"]["curves"]);
        let p = ids(&drawn["created"]["points"]);
        if c.len() != h.corners.len() || p.len() != h.corners.len() {
            return Err(failed("sketch.line", format!("a hole's outline came out wrong: {drawn}")));
        }
        lines.extend(c);
        corners.extend(p);
    }
    // The host takes at most 500 corners a call.
    if s.radius > 0.0 && !round {
        for part in corners.chunks(PER_CALL) {
            calls.run("sketch.fillet", json!({"points": part, "radius": r6v(s.radius)}))?;
        }
    }
    for part in lines.chunks(PER_CALL) {
        calls.run("sketch.constraint.fix", json!({"entities": part, "fixed": true}))?;
    }
    let solve = calls.run("sketch.solve", json!({}))?;
    if solve["dof"].as_i64() != Some(0) || solve["profiles"].as_u64() != Some(holes.len() as u64) {
        return Err(failed("sketch.solve", format!("the holes did not come out as {} closed outlines: {solve}", holes.len())));
    }
    calls.run("sketch.finish", json!({}))?;

    // Through the part, away from the face.
    let into = if dot(frame.normal, face.normal) > 0.0 { "negative" } else { "positive" };
    let cut = calls.run(
        "solid.extrude",
        json!({
            "sketch": sketch_name,
            "through_all": true,
            "direction": into,
            "operation": "cut",
            "targets": [face.body],
            "name": cut_name,
        }),
    )?;
    let changed = cut["changed_bodies"].as_array().map(|a| a.iter().any(|b| b == &json!(face.body))).unwrap_or(false);
    if !changed {
        return Err(failed("solid.extrude", "the holes did not cut the part"));
    }
    let pieces = cut["created_bodies"].as_array().map(|a| a.len()).unwrap_or(0);
    if pieces > 0 {
        notes.push(format!("the cut split the part into {} more bodies", pieces));
    }

    let open: f64 = if round {
        holes.len() as f64 * std::f64::consts::PI * round_r * round_r
    } else {
        holes.iter().map(|h| rounded_area(&h.core, h.radius)).sum()
    };
    let mut centres: Vec<Value> = holes.iter().map(|h| json!(r3(to_3d(middle_of(h))))).collect();
    centres.truncate(400);
    if too_small > 0 {
        notes.push(format!("{too_small} cell(s) were too small for the wall and corners"));
    }
    if crossing > 0 {
        notes.push(format!("{crossing} cell(s) would cross the border and were left out"));
    }
    Ok(json!({
        "body": face.body,
        "holes": holes.len(),
        "pattern": base.split(' ').next().unwrap_or_default().to_lowercase(),
        "cells": cells_count,
        "too_small": too_small,
        "left_out": crossing,
        "open_area_mm2": r2(open),
        "seed": (s.pattern == Pattern::Voronoi).then_some(s.seed),
        "relax": (s.pattern == Pattern::Voronoi).then_some(s.relax),
        "size": (s.pattern != Pattern::Voronoi).then_some(s.size),
        "angle": (s.pattern != Pattern::Voronoi).then_some(s.angle),
        "wall": s.wall,
        "radius": if round { round_r } else { s.radius },
        "border": s.border,
        "features": [sketch_name, cut_name],
        "centres": centres,
        "host_calls": calls.0,
        "notes": notes,
    }))
}

/// The Voronoi pattern's holes: seeds scattered and relaxed over the face inside the border,
/// mirrored across the border line so the cells along the edges close on it. Returns the holes,
/// how many cells there were, and how many were too small for a hole.
#[allow(clippy::too_many_arguments)]
fn voronoi_holes(
    s: &Settings,
    face: &Face,
    grid: &[P],
    on: &[bool],
    outs: &[P],
    mask: &Grid,
    spacing: f64,
    lo: P,
    hi: P,
    to_3d: &dyn Fn(P) -> V3,
    calls: &mut Calls,
) -> Result<(Vec<voronoi::Hole>, usize, usize), PluginError> {
    // The cells end on a line `line` in from the face's edges (and round holes in it): the
    // holes, half a wall inside their cells, then keep the border and a little more.
    let line = s.border + MARGIN - s.wall / 2.0;
    let samples: Vec<P> = grid
        .iter()
        .zip(on)
        .filter(|(_, ok)| **ok)
        .map(|(p, _)| *p)
        .filter(|p| voronoi::to_edge(*p, outs, spacing, &[]).map(|(_, d)| d > line.max(0.0)).unwrap_or(true))
        .collect();
    // A cell needs a few samples to take a shape.
    if samples.len() < 4 * s.cells {
        return Err(invalid(
            "cells",
            format!(
                "inside the border the face is too small for {} cells: use fewer (at most about {}), or a narrower border",
                s.cells,
                samples.len() / 4
            ),
        ));
    }

    let mut rng = Rng::new(s.seed);
    let mut seeds = voronoi::scatter(&samples, s.cells, spacing, &mut rng);
    voronoi::relax(&mut seeds, &samples, s.relax);

    // Each seed mirrored across that line, where the face's edge is nearest: the cells along
    // the edge close on the line, whole, instead of running off the face.
    let cell_size = (samples.len() as f64 * spacing * spacing / s.cells as f64).sqrt();
    let ghosts = mirrored(face, &seeds, mask, outs, line, 1.5 * cell_size, to_3d, calls)?;
    let mut all = seeds.clone();
    all.extend(ghosts);

    // A hole per cell, where the cell holds one.
    let (blo, bhi) = ([lo[0] - spacing, lo[1] - spacing], [hi[0] + spacing, hi[1] + spacing]);
    let mut holes: Vec<voronoi::Hole> = Vec::new();
    let mut too_small = 0;
    for i in 0..seeds.len() {
        match voronoi::hole(&voronoi::cell(&all, i, blo, bhi), s.wall, s.radius) {
            Some(h) => holes.push(h),
            None => too_small += 1,
        }
    }
    Ok((holes, s.cells, too_small))
}

/// Halvings of the gap a ray leaves the face in: from a few grid spacings to under 0.01 mm.
const EDGE_STEPS: usize = 10;
/// Rays from each seed: either side of the way to its nearest edge, this many, this far apart.
const RAYS_EACH_SIDE: i32 = 3;
const RAY_TURN_DEG: f64 = 30.0;

/// The sample grid: which of its points are on the face.
struct Grid {
    lo: P,
    spacing: f64,
    nx: usize,
    ny: usize,
    on: Vec<bool>,
}

impl Grid {
    /// Whether the grid point nearest to `p` is on the face; off the grid is off the face.
    fn on(&self, p: P) -> bool {
        let i = ((p[0] - self.lo[0]) / self.spacing - 0.5).round();
        let j = ((p[1] - self.lo[1]) / self.spacing - 0.5).round();
        if i < 0.0 || j < 0.0 || i >= self.nx as f64 || j >= self.ny as f64 {
            return false;
        }
        self.on[i as usize * self.ny + j as usize]
    }
}

/// Mirror images of the seeds, so the cells along the face's edges close on the line `line` in
/// from them instead of running off the face. From each seed, rays fan out round the way to its
/// nearest edge; where each leaves the face is found on the grid, then exactly, for every ray at
/// once. The seed is mirrored across the line through each two neighbouring exits (moved in by
/// `line`), and across the line square to the nearest edge. On a straight edge those lines are
/// the edge's own; on a curve they cut just inside it, never out.
fn mirrored(
    face: &Face,
    seeds: &[P],
    grid: &Grid,
    outs: &[P],
    line: f64,
    reach: f64,
    to_3d: &dyn Fn(P) -> V3,
    calls: &mut Calls,
) -> Result<Vec<P>, PluginError> {
    let s = grid.spacing;
    // Rays: (seed index, fan position, way, on the face at lo, off it at hi).
    let mut rays: Vec<(usize, i32, P, f64, f64)> = Vec::new();
    for (si, p) in seeds.iter().enumerate() {
        let Some((way0, _)) = voronoi::to_edge(*p, outs, s, &[]) else { continue };
        for k in -RAYS_EACH_SIDE..=RAYS_EACH_SIDE {
            let a = (k as f64 * RAY_TURN_DEG).to_radians();
            let way = [way0[0] * a.cos() - way0[1] * a.sin(), way0[0] * a.sin() + way0[1] * a.cos()];
            // Out along the grid to the first sample off the face, no further than a cell reaches.
            let mut t = 0.0;
            let limit = line + reach + 2.0 * s;
            while t <= limit && grid.on([p[0] + way[0] * t, p[1] + way[1] * t]) {
                t += s / 2.0;
            }
            if t > limit {
                continue;
            }
            rays.push((si, k, way, (t - 1.5 * s).max(0.0), t + s));
        }
    }
    let at = |r: &(usize, i32, P, f64, f64), t: f64| -> V3 {
        let p = seeds[r.0];
        to_3d([p[0] + r.2[0] * t, p[1] + r.2[1] * t])
    };
    for _ in 0..EDGE_STEPS {
        let mids: Vec<V3> = rays.iter().map(|r| at(r, (r.3 + r.4) / 2.0)).collect();
        let on = on_face(face, &mids, calls)?;
        for (r, on) in rays.iter_mut().zip(on) {
            let m = (r.3 + r.4) / 2.0;
            if on { r.3 = m } else { r.4 = m }
        }
    }
    let mut ghosts = Vec::new();
    for (i, r) in rays.iter().enumerate() {
        let p = seeds[r.0];
        let exit = [p[0] + r.2[0] * r.3, p[1] + r.2[1] * r.3];
        if r.1 == 0 && r.3 - line > 1e-3 {
            ghosts.push(voronoi::mirror(p, r.2, r.3 - line));
        }
        // The next ray of the same seed's fan, when it found the edge too.
        if let Some(n) = rays.get(i + 1).filter(|n| n.0 == r.0 && n.1 == r.1 + 1) {
            let next = [p[0] + n.2[0] * n.3, p[1] + n.2[1] * n.3];
            if let Some(g) = voronoi::mirror_chord(p, exit, next, line) {
                ghosts.push(g);
            }
        }
    }
    Ok(ghosts)
}

/// Area of everything within `r` of a convex polygon.
fn rounded_area(core: &[P], r: f64) -> f64 {
    voronoi::area(core) + perimeter(core) * r + std::f64::consts::PI * r * r
}

fn perimeter(poly: &[P]) -> f64 {
    let k = poly.len();
    (0..k)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % k]);
            ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
        })
        .sum()
}

fn ring_length(core: &[P], d: f64) -> f64 {
    perimeter(core) + std::f64::consts::TAU * d
}

// ---------------------------------------------------------------------------------------------
// Reading the picked face
// ---------------------------------------------------------------------------------------------

struct Face {
    body: String,
    /// Its name, as edges list the two faces they border and classify_points names it.
    name: String,
    index: u64,
    picked: V3,
    /// Outward unit normal.
    normal: V3,
}

fn read_face(params: &Value, calls: &mut Calls) -> Result<Face, PluginError> {
    let sel = params["face"]
        .as_array()
        .and_then(|a| a.first())
        .ok_or_else(|| invalid("face", "pick the flat face to cut the holes through"))?
        .clone();
    if sel["type"] != "face" {
        return Err(invalid("face", "pick a face"));
    }
    let body = sel["body"].as_str().ok_or_else(|| invalid("face", "the pick names no body"))?.to_string();
    let index = sel["index"].as_u64().ok_or_else(|| invalid("face", "the pick names no face index"))?;
    let picked = vec3(&sel["point"]).ok_or_else(|| invalid("face", "the pick has no point"))?;

    let m = calls.run("inspect.measure", json!({"items": [sel]}))?;
    if m["items"][0]["planar"].as_bool() != Some(true) {
        return Err(invalid("face", "pick a flat face: the holes are cut straight through a flat face"));
    }
    let faces = calls.run("model.faces", json!({"body": body}))?;
    let info = faces["faces"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|f| f["index"].as_u64() == Some(index))
        .ok_or_else(|| invalid("face", format!("face {index} of {body} not found")))?;
    let name = info["name"].as_str().unwrap_or_default().to_string();
    let c = calls.run("inspect.classify_points", json!({"body": body, "points": [picked]}))?;
    let normal = vec3(&c["results"][0]["normal"])
        .or_else(|| vec3(&info["plane_normal"]))
        .map(unit)
        .ok_or_else(|| invalid("face", "could not read the face's normal"))?;
    Ok(Face { body, name, index, picked, normal })
}

/// The face's edges, each as its start, middle and end.
fn face_edge_points(face: &Face, calls: &mut Calls) -> Result<Vec<[V3; 3]>, PluginError> {
    let edges = calls.run("model.edges", json!({"body": face.body}))?;
    let mut out = Vec::new();
    for e in edges["edges"].as_array().into_iter().flatten() {
        let name = e["name"].as_str().unwrap_or_default();
        if !name.split('|').any(|f| f == face.name) {
            continue;
        }
        if let (Some(a), Some(m), Some(b)) = (vec3(&e["start"]), vec3(&e["mid"]), vec3(&e["end"])) {
            out.push([a, m, b]);
        }
    }
    Ok(out)
}

/// Whether each point lies on the picked face.
fn on_face(face: &Face, pts: &[V3], calls: &mut Calls) -> Result<Vec<bool>, PluginError> {
    let mut out = Vec::with_capacity(pts.len());
    for chunk in pts.chunks(CHUNK) {
        let r = calls.run("inspect.classify_points", json!({"body": face.body, "points": chunk}))?;
        let results = r["results"].as_array().cloned().unwrap_or_default();
        out.extend((0..chunk.len()).map(|i| {
            let res = results.get(i).cloned().unwrap_or(Value::Null);
            res["class"] == "on" && res["face"].as_str().map(|f| f == face.name).unwrap_or(true)
        }));
    }
    Ok(out)
}

struct Frame {
    origin: V3,
    x: V3,
    y: V3,
    normal: V3,
}

/// Where the open sketch lies in the world.
fn sketch_frame(sketch: &str, calls: &mut Calls) -> Result<Frame, PluginError> {
    let s = calls.run("sketch.inspect", json!({"sketch": sketch}))?;
    let w = &s["world_plane"];
    let (Some(origin), Some(x), Some(y)) = (vec3(&w["origin"]), vec3(&w["x_dir"]), vec3(&w["y_dir"])) else {
        return Err(failed("sketch.inspect", "the sketch has no plane"));
    };
    let (x, y) = (unit(x), unit(y));
    Ok(Frame { origin, x, y, normal: unit(cross(x, y)) })
}

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

/// Host calls, counted: the host refuses a run's calls past its limit.
struct Calls(usize);

impl Calls {
    fn run(&mut self, command: &str, args: Value) -> Result<Value, PluginError> {
        self.0 += 1;
        let reply = commands::run(command, &args.to_string())?;
        serde_json::from_str(&reply).map_err(|e| invalid(command, e))
    }
}

fn ids(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|c| c.as_str().map(String::from)).collect()
}

fn invalid(field: &str, reason: impl ToString) -> PluginError {
    PluginError::InvalidInput(FieldFailure { field: field.into(), reason: reason.to_string() })
}

fn failed(command: &str, reason: impl ToString) -> PluginError {
    PluginError::CommandFailed(CommandFailure { command: command.into(), reason: reason.to_string() })
}

fn vec3(v: &Value) -> Option<V3> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn unit(v: V3) -> V3 {
    scale(v, 1.0 / dot(v, v).sqrt())
}

fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}
/// A hole's middle. A round hole's core is a speck: the plain mean of its points, since the
/// area-weighted centroid of so small a triangle loses its digits far from the origin.
fn middle_of(h: &voronoi::Hole) -> P {
    if h.corners.is_empty() {
        let n = h.core.len() as f64;
        [h.core.iter().map(|p| p[0]).sum::<f64>() / n, h.core.iter().map(|p| p[1]).sum::<f64>() / n]
    } else {
        voronoi::centroid(&h.core)
    }
}

fn r3v(x: f64) -> f64 {
    let r = (x * 1000.0).round() / 1000.0;
    if r == 0.0 { 0.0 } else { r }
}
fn r3(v: V3) -> V3 {
    [r3v(v[0]), r3v(v[1]), r3v(v[2])]
}
fn r6v(x: f64) -> f64 {
    let r = (x * 1e6).round() / 1e6;
    if r == 0.0 { 0.0 } else { r }
}
