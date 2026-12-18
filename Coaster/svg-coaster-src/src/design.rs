//! The coaster as a SolidCraft design (plain JSON, the same document `file.save_as` writes as
//! .json): a sketch per shape, the base as the union of every outline, then each shape in paint
//! order cuts the colour layer out of what lies under it and fills it with a body of its colour.
//! Each colour is a component with that colour, so pieces a cut splits off keep it.
//! Thickness and colour layer are user parameters, so the coaster follows when they change.

use crate::shapes::{covers, Loop, Seg, Shape, P};
use serde_json::{json, Value};

/// The document format this writer follows; later SolidCraft versions migrate it.
pub const FORMAT: &str = "solidcraft/95";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Backing {
    /// The drawing's own outline is the coaster's.
    Outline,
    /// A disc of this diameter.
    Circle(f64),
    /// A square of this side with rounded corners of this radius.
    Square(f64, f64),
}

pub struct Options {
    pub name: String,
    pub backing: Backing,
    pub thickness: f64,
    pub colour_layer: f64,
    /// None: white under a circle or square, else the colour of the shape with the largest outline.
    pub base_colour: Option<[u8; 3]>,
}

pub struct Built {
    pub doc: Value,
    pub base_colour: [u8; 3],
    /// Bodies with their colour, base first.
    pub bodies: Vec<(String, [u8; 3])>,
    /// Shapes left out because later ones cover them completely.
    pub covered: usize,
}

pub fn build(shapes: &[Shape], o: &Options) -> Built {
    // A shape that a later one covers completely never shows: leave it out, or its cut would
    // leave its body with nothing.
    let mut keep: Vec<&Shape> = Vec::new();
    for (i, s) in shapes.iter().enumerate() {
        if !shapes[i + 1..].iter().any(|t| covers(t, s)) {
            keep.push(s);
        }
    }
    let covered = shapes.len() - keep.len();
    let base_colour = o.base_colour.unwrap_or_else(|| {
        if o.backing != Backing::Outline {
            return [255, 255, 255];
        }
        keep.iter()
            .max_by(|a, b| a.outline_area().total_cmp(&b.outline_area()))
            .map(|s| s.colour)
            .unwrap_or([255, 255, 255])
    });

    // One component per colour, the colour set on it: every body in it shows that colour,
    // pieces a later cut splits off included, and a slicer gets the colour per part.
    let mut colours = vec![base_colour];
    for s in &keep {
        if !colours.contains(&s.colour) {
            colours.push(s.colour);
        }
    }
    let colour_name = colour_names(&colours);
    let n = colours.len() as i64;
    let component = |c: [u8; 3]| -> i64 { 1 + colours.iter().position(|x| *x == c).unwrap() as i64 };
    let components: Vec<Value> = (0..n)
        .map(|i| json!({"id": 1 + i, "identification_color_index": i, "name": colour_name[i as usize], "parent": 0}))
        .collect();
    let occurrences: Vec<Value> = (0..n)
        .map(|i| json!({"id": 1 + n + i, "component": 1 + i, "parent": 0,
                         "name": format!("{}:1", colour_name[i as usize]),
                         "transform": [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]],
                         "grounded": true}))
        .collect();
    let mut component_looks = serde_json::Map::new();
    for (i, c) in colours.iter().enumerate() {
        component_looks.insert((1 + i).to_string(), json!({"name": hex(*c), "color": c, "opacity": 1.0}));
    }
    let mut started: Vec<i64> = Vec::new();
    let mut into = |f: &mut Value, c: [u8; 3]| {
        let id = component(c);
        f["component"] = json!(id);
        if !started.contains(&id) {
            f["started_component"] = json!(id);
            started.push(id);
        }
    };

    let mut features: Vec<Value> = Vec::new();
    let mut next = 1 + 2 * n;
    let mut add = |mut f: Value, features: &mut Vec<Value>| -> i64 {
        f["id"] = json!(next);
        f["suppressed"] = json!(false);
        features.push(f);
        next += 1;
        next - 1
    };
    let mut counts: std::collections::HashMap<String, usize> = Default::default();
    let mut labels = Vec::new();
    for s in &keep {
        let n = &colour_name[component(s.colour) as usize - 1];
        let k = counts.entry(n.clone()).or_default();
        *k += 1;
        labels.push(format!("{n} {k}"));
    }

    // The backing, when there is one, is the base's only outline.
    let mut sketch = Vec::new();
    let mut outline = Vec::new();
    if let Some(l) = backing_loop(o.backing) {
        let (f, ids) = sketch_feature("Backing", &[l]);
        outline.push((add(f, &mut features), profiles(&ids, &[0])));
    }
    let own_outline = outline.is_empty();
    // One sketch per shape; a second with its outlines only when it has holes.
    for (s, label) in keep.iter().zip(&labels) {
        let (f, ids) = sketch_feature(label, &s.loops);
        let id = add(f, &mut features);
        sketch.push((id, profiles(&ids, &s.depth)));
        if !own_outline {
            continue;
        }
        if s.depth.iter().all(|d| *d == 0) {
            outline.push(sketch.last().unwrap().clone());
        } else {
            let outer: Vec<Loop> = s.loops.iter().zip(&s.depth).filter(|(_, d)| **d == 0).map(|(l, _)| l.clone()).collect();
            let (f, ids) = sketch_feature(&format!("{label} outline"), &outer);
            let zero = vec![0; outer.len()];
            outline.push((add(f, &mut features), profiles(&ids, &zero)));
        }
    }

    let full = json!({"distance": "thickness", "convention": "total_distance", "direction": "positive"});
    let top = json!({"distance": "colour_layer", "convention": "total_distance", "direction": "positive",
                     "start_offset": "thickness - colour_layer"});
    // The base: every outline, the whole thickness, one body.
    for (i, (sk, prof)) in outline.iter().enumerate() {
        let mut f = json!({"name": format!("Base {}", i + 1), "type": "extrude", "sketch": sk,
                           "profiles": prof, "extent": full});
        if i == 0 {
            f["operation"] = json!("new_body");
            f["body_names"] = json!(["Base"]);
            f["requested_body_names"] = json!(["Base"]);
        } else {
            f["operation"] = json!("join");
            f["targets"] = json!(["Base"]);
            f["touching"] = json!("one_body");
        }
        into(&mut f, base_colour);
        add(f, &mut features);
    }
    // The colour layer, in paint order: each shape cuts what lies under it, then fills its place.
    let mut bodies = vec![("Base".to_string(), base_colour)];
    for (i, s) in keep.iter().enumerate() {
        // No named targets: a cut can split a body into pieces with new names. It reaches only
        // into the colour layer, so it takes from every body there that lies under this shape, in
        // every component (participants "*").
        add(
            json!({"name": format!("{} cut", labels[i]), "type": "extrude", "sketch": sketch[i].0,
                   "profiles": sketch[i].1, "extent": top, "operation": "cut", "participants": ["*"]}),
            &mut features,
        );
        let mut f = json!({"name": labels[i], "type": "extrude", "sketch": sketch[i].0, "profiles": sketch[i].1,
                           "extent": top, "operation": "new_body", "body_names": [labels[i]], "requested_body_names": [labels[i]]});
        into(&mut f, s.colour);
        add(f, &mut features);
        bodies.push((labels[i].clone(), s.colour));
    }

    let doc = json!({
        "format": FORMAT,
        "name": o.name,
        "units": "mm",
        "params": [
            {"name": "thickness", "expr": format!("{} mm", num(o.thickness)), "unit": "mm",
             "comment": "Total thickness of the coaster", "model": false},
            {"name": "colour_layer", "expr": format!("{} mm", num(o.colour_layer)), "unit": "mm",
             "comment": "Height of the coloured top layer", "model": false}
        ],
        "features": features,
        "next_id": next,
        "components": components,
        "next_component_color_index": n,
        "occurrences": occurrences,
        "appearances": {"components": component_looks},
    });
    Built { doc, base_colour, bodies, covered }
}

/// A circle or rounded square about the origin, as cubic curves and lines.
fn backing_loop(b: Backing) -> Option<Loop> {
    const K: f64 = 0.552_284_749_830_793_6; // a quarter circle's control arm, per unit radius
    let quarter = |c: P, r: f64, from: f64| -> Seg {
        let (a0, a1) = (from.to_radians(), (from + 90.0).to_radians());
        let p0 = [c[0] + r * a0.cos(), c[1] + r * a0.sin()];
        let p3 = [c[0] + r * a1.cos(), c[1] + r * a1.sin()];
        let t0 = [-a0.sin(), a0.cos()];
        let t1 = [-a1.sin(), a1.cos()];
        Seg::Cubic(p0, [p0[0] + K * r * t0[0], p0[1] + K * r * t0[1]], [p3[0] - K * r * t1[0], p3[1] - K * r * t1[1]], p3)
    };
    match b {
        Backing::Outline => None,
        Backing::Circle(d) => Some((0..4).map(|k| quarter([0.0, 0.0], d / 2.0, 90.0 * k as f64)).collect()),
        Backing::Square(side, r) => {
            let h = side / 2.0;
            let r = r.clamp(0.0, h);
            let mut l = Vec::new();
            // Corners anticlockwise from the top right, each followed by the side after it.
            for (k, c) in [[h - r, h - r], [-h + r, h - r], [-h + r, -h + r], [h - r, -h + r]].iter().enumerate() {
                let from = 90.0 * k as f64;
                if r > 0.0 {
                    l.push(quarter(*c, r, from));
                }
                let end = if r > 0.0 { l.last().unwrap().end() } else { [c[0], c[1]] };
                let next = [[-h + r, h], [-h, -h + r], [h - r, -h], [h, h - r]][k];
                let next = if r > 0.0 { next } else { [[-h, h], [-h, -h], [h, -h], [h, h]][k] };
                if crate::shapes::dist(end, next) > 0.0 {
                    l.push(Seg::Line(end, next));
                }
            }
            // Start the loop at the first corner's start.
            Some(l)
        }
    }
}

fn num(x: f64) -> String {
    let s = format!("{:.4}", x);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// A sketch on XY with the loops, every point fixed (the sketch is fully defined), and the
/// curve ids of each loop.
fn sketch_feature(name: &str, loops: &[Loop]) -> (Value, Vec<Vec<String>>) {
    let mut ids: Vec<Vec<String>> = Vec::new();
    let mut points = vec![json!({"id": "origin", "pos": [0.0, 0.0], "fixed": true})];
    let mut curves = Vec::new();
    let (mut nl, mut ns) = (0, 0);
    let point = |p: P, points: &mut Vec<Value>| -> usize {
        points.push(json!({"id": format!("p{}", points.len()), "pos": [r9(p[0]), r9(p[1])], "fixed": true}));
        points.len() - 1
    };
    for l in loops {
        ids.push(Vec::new());
        let first = point(l[0].start(), &mut points);
        let mut at = first;
        for (k, s) in l.iter().enumerate() {
            let last = k + 1 == l.len();
            match s {
                Seg::Line(_, b) => {
                    let end = if last { first } else { point(*b, &mut points) };
                    nl += 1;
                    curves.push(json!({"id": format!("l{nl}"), "type": "line", "a": at, "b": end, "construction": false}));
                    ids.last_mut().unwrap().push(format!("l{nl}"));
                    at = end;
                }
                Seg::Cubic(_, c1, c2, d) => {
                    let p1 = point(*c1, &mut points);
                    let p2 = point(*c2, &mut points);
                    let end = if last { first } else { point(*d, &mut points) };
                    ns += 1;
                    curves.push(json!({"id": format!("s{ns}"), "type": "spline", "pts": [at, p1, p2, end],
                                       "control": true, "degree": 3, "construction": false}));
                    ids.last_mut().unwrap().push(format!("s{ns}"));
                    at = end;
                }
            }
        }
    }
    let np = points.len() - 1;
    let f = json!({"name": name, "type": "sketch", "plane": {"type": "origin", "name": "XY"},
           "sketch": {"points": points, "curves": curves, "constraints": [],
                      "counters": {"l": nl, "p": np, "s": ns}}});
    (f, ids)
}

/// The profiles to extrude: each loop at an even depth with the loops just inside it as its holes.
fn profiles(ids: &[Vec<String>], depth: &[usize]) -> Value {
    let outlines: Vec<&Vec<String>> = ids.iter().zip(depth).filter(|(_, d)| *d % 2 == 0).map(|(i, _)| i).collect();
    json!({"type": "curves", "loops": outlines})
}

fn r9(x: f64) -> f64 {
    (x * 1e9).round() / 1e9
}

/// Plain names for the colours, so the bodies read "White 1", "Red 2": the nearest of a few
/// common colours; two different colours that would share a name get their code added.
fn colour_names(colours: &[[u8; 3]]) -> Vec<String> {
    const NAMED: [(&str, [u8; 3]); 14] = [
        ("White", [255, 255, 255]), ("Black", [0, 0, 0]), ("Grey", [128, 128, 128]), ("Red", [220, 30, 40]),
        ("Orange", [250, 140, 20]), ("Yellow", [250, 220, 30]), ("Green", [40, 160, 60]), ("Blue", [30, 80, 200]),
        ("Light blue", [100, 180, 240]), ("Purple", [130, 50, 160]), ("Pink", [240, 130, 180]),
        ("Brown", [120, 70, 30]), ("Gold", [200, 160, 60]), ("Silver", [192, 192, 192]),
    ];
    let name = |c: [u8; 3]| {
        NAMED.iter()
            .min_by_key(|(_, n)| (0..3).map(|k| (c[k] as i32 - n[k] as i32).pow(2)).sum::<i32>())
            .map(|(s, _)| s.to_string())
            .unwrap()
    };
    let mut distinct: Vec<[u8; 3]> = Vec::new();
    for c in colours {
        if !distinct.contains(c) {
            distinct.push(*c);
        }
    }
    colours
        .iter()
        .map(|c| {
            let n = name(*c);
            if distinct.iter().any(|d| d != c && name(*d) == n) {
                format!("{n} {}", hex(*c))
            } else {
                n
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(svg: &[u8], size: f64) -> Result<crate::shapes::Drawing, String> {
        let mut d = crate::shapes::read(svg)?;
        d.fit_longest(size);
        Ok(d)
    }

    fn logo() -> Vec<Shape> {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
            <circle cx="50" cy="50" r="48" fill="#000"/>
            <circle cx="50" cy="50" r="45" fill="#fff"/>
            <path d="M50 5 A45 45 0 0 0 50 95 Z" fill="#ee222f"/>
            <path d="M40 30 h20 v40 h-20 Z M45 35 v30 h10 v-30 Z" fill="#000"/>
            <rect x="70" y="40" width="5" height="5" fill="#fff"/>
            </svg>"##;
        read(svg, 90.0).unwrap().shapes
    }

    #[test]
    fn coaster_features() {
        let b = build(&logo(), &Options { name: "t".into(), backing: Backing::Outline, thickness: 4.0, colour_layer: 1.0, base_colour: None });
        // The small white square sits on white: still its own body; nothing is fully covered.
        assert_eq!(b.covered, 0);
        assert_eq!(b.base_colour, [0, 0, 0]);
        let names: Vec<&str> = b.bodies.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(names, ["Base", "Black 1", "White 1", "Red 1", "Black 2", "White 2"]);
        let f = b.doc["features"].as_array().unwrap();
        // 5 shapes, one with a hole: 6 sketches, 5 base extrudes, 5 cuts and 5 bodies.
        assert_eq!(f.len(), 6 + 5 + 10);
        let ids: Vec<i64> = f.iter().map(|x| x["id"].as_i64().unwrap()).collect();
        // Three colours: components 1-3 and their placements 4-6, then the features.
        assert_eq!(ids, (7..=27).collect::<Vec<_>>());
        assert_eq!(b.doc["components"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Black", "White", "Red"]);
        // The black frame: two loops in its sketch, one outline with the other as its hole.
        let frame = f.iter().find(|x| x["name"] == "Black 2" && x["type"] == "extrude").unwrap();
        assert_eq!(frame["profiles"]["loops"].as_array().unwrap().len(), 1);
        let sk = f.iter().find(|x| x["id"] == frame["sketch"]).unwrap();
        assert_eq!(sk["sketch"]["curves"].as_array().unwrap().len(), 8);
        assert_eq!(frame["profiles"]["loops"][0].as_array().unwrap().len(), 4);
        assert_eq!(b.doc["appearances"]["components"]["3"]["color"], json!([238, 34, 47]));
        let red = f.iter().find(|x| x["name"] == "Red 1" && x["type"] == "extrude").unwrap();
        assert_eq!((red["component"].as_i64(), red["started_component"].as_i64()), (Some(3), Some(3)));
        let black2 = f.iter().find(|x| x["name"] == "Black 2" && x["type"] == "extrude").unwrap();
        assert_eq!((black2["component"].as_i64(), black2.get("started_component")), (Some(1), None));
    }

    #[test]
    fn covered_shapes_are_left_out() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <rect x="2" y="2" width="2" height="2" fill="red"/><rect width="10" height="10" fill="blue"/></svg>"##;
        let b = build(&read(svg, 50.0).unwrap().shapes, &Options { name: "t".into(), backing: Backing::Outline, thickness: 3.0, colour_layer: 0.6, base_colour: Some([1, 2, 3]) });
        assert_eq!(b.covered, 1);
        assert_eq!(b.bodies.len(), 2);
        assert_eq!(b.doc["params"][1]["expr"], "0.6 mm");
    }

    #[test]
    fn backings_are_closed_and_the_right_size() {
        use crate::shapes::{area, polygon};
        let c = backing_loop(Backing::Circle(90.0)).unwrap();
        assert!((area(&polygon(&c)) - std::f64::consts::PI * 45.0 * 45.0).abs() < 2.0);
        let sq = backing_loop(Backing::Square(90.0, 10.0)).unwrap();
        let want = 90.0 * 90.0 - (4.0 - std::f64::consts::PI) * 100.0;
        assert!((area(&polygon(&sq)) - want).abs() < 1.0, "{}", area(&polygon(&sq)));
        for l in [&c, &sq, &backing_loop(Backing::Square(50.0, 0.0)).unwrap()] {
            for i in 0..l.len() {
                assert!(crate::shapes::dist(l[i].end(), l[(i + 1) % l.len()].start()) < 1e-9);
            }
        }
        // With a backing the base is that one outline, and white unless told otherwise.
        let b = build(&logo(), &Options { name: "t".into(), backing: Backing::Circle(100.0), thickness: 4.0, colour_layer: 1.0, base_colour: None });
        assert_eq!(b.base_colour, [255, 255, 255]);
        let f = b.doc["features"].as_array().unwrap();
        assert_eq!(f.iter().filter(|x| x["name"].as_str().unwrap().starts_with("Base ")).count(), 1);
        assert_eq!(f.iter().filter(|x| x["type"] == "sketch").count(), 6);
    }

    #[test]
    fn sketch_loops_close() {
        let s = &logo()[3];
        let (f, ids) = sketch_feature("x", &s.loops);
        assert_eq!(ids.iter().map(|i| i.len()).sum::<usize>(), f["sketch"]["curves"].as_array().unwrap().len());
        let curves = f["sketch"]["curves"].as_array().unwrap();
        // Each point index is used as a start once and an end once per loop: closed loops.
        let mut starts = std::collections::HashMap::new();
        let mut ends = std::collections::HashMap::new();
        for c in curves {
            let (a, b) = if c["type"] == "line" { (c["a"].as_u64().unwrap(), c["b"].as_u64().unwrap()) } else {
                let p = c["pts"].as_array().unwrap();
                (p[0].as_u64().unwrap(), p[3].as_u64().unwrap())
            };
            *starts.entry(a).or_insert(0) += 1;
            *ends.entry(b).or_insert(0) += 1;
        }
        assert_eq!(starts, ends);
        assert_eq!(f["sketch"]["counters"]["p"].as_u64().unwrap() as usize + 1, f["sketch"]["points"].as_array().unwrap().len());
    }
}
