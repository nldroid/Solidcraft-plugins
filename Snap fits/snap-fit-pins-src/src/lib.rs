//! Snap Fit Pins: a SolidCraft command plugin.
//!
//! Click the flat end of a round boss. The plugin sizes a two-sided barbed snap pin for it, cuts a
//! hole with a barb groove into the face, and makes the pin as a separate body lying flat beside
//! the model (flattened top and bottom, slots vertical) so it prints horizontally, which makes
//! the prongs bend along the layers instead of across them.

wit_bindgen::generate!({ path: "wit", world: "command-plugin" });

mod sizing;

use craft::plugin::commands;
use craft::plugin::types::{FieldFailure, PluginError};
use serde_json::{Value, json};
use sizing::{Pin, Sizing};

struct Plugin;

impl exports::craft::plugin::entry::Guest for Plugin {
    fn execute(entry: String, params: String) -> Result<String, PluginError> {
        let params: Value = serde_json::from_str(&params).map_err(|e| invalid("params", e))?;
        match entry.as_str() {
            "snap-pin" => snap_pin(&params).map(|v| v.to_string()),
            _ => Err(invalid("entry", format!("no entry `{entry}`"))),
        }
    }
}

export!(Plugin);

// ---------------------------------------------------------------------------------------------
// The entry
// ---------------------------------------------------------------------------------------------

fn snap_pin(params: &Value) -> Result<Value, PluginError> {
    let make = params["make"].as_str().unwrap_or("hole_and_pin");
    let clearance: f64 = params["clearance"]
        .as_str()
        .unwrap_or("0.20")
        .parse()
        .map_err(|e| invalid("clearance", e))?;
    let material = params["material"].as_str().unwrap_or("pla");
    let strain = match material {
        "pla" => 0.020,
        "petg" | "abs" => 0.030,
        "nylon" => 0.040,
        other => return Err(invalid("material", format!("unknown material `{other}`"))),
    };
    let fixed_d: Option<f64> = match params["pin_diameter"].as_str().unwrap_or("auto") {
        "auto" => None,
        s => Some(s.parse().map_err(|e| invalid("pin_diameter", e))?),
    };

    let face = read_face(params)?;
    let mut notes: Vec<String> = Vec::new();

    // The face must be round for auto sizing; any flat face works when the pin is already known.
    let pin_known = make == "hole_for_last_pin" || fixed_d.is_some();
    if face.diameter.is_none() && !pin_known {
        return Err(invalid(
            "face",
            "pick the flat, round end face of a boss (this face is not a circle). On another flat face, choose a Pin diameter or Hole for the last pin, and the hole goes where you clicked",
        ));
    }
    if face.diameter.is_none() {
        notes.push("the face is not round: the hole is centred where you clicked, and the wall around it is not checked".into());
    }

    let mut storage = read_storage()?;

    // What to make: size it from the face, or take the pin made last time.
    let sizing: Sizing = if make == "hole_for_last_pin" {
        let pin = storage
            .get("last_pin")
            .and_then(Pin::from_json)
            .ok_or_else(|| invalid("make", "no pin made in this design yet: run Hole + pin on the first part first"))?;
        sizing::check_hole_for(&pin, clearance, face.diameter, face.depth).map_err(|m| invalid("face", m))?
    } else {
        sizing::size(face.diameter, face.depth, clearance, strain, fixed_d).map_err(|m| invalid("face", m))?
    };
    notes.extend(sizing.notes.iter().cloned());

    let run_no = storage.get("runs").and_then(Value::as_u64).unwrap_or(0) + 1;

    cut_hole(&face, &sizing, run_no)?;

    let mut pin_body = Value::Null;
    if make == "hole_and_pin" {
        pin_body = json!(make_pin(&sizing.pin, run_no)?);
    }

    // Remember the pin, so the mating part's hole can match it.
    let mut patch = json!({"runs": run_no});
    if make != "hole_for_last_pin" {
        patch["last_pin"] = sizing.pin.to_json();
    }
    run("storage.patch", json!({"patch": patch}))?;
    if let Some(obj) = storage.as_object_mut() {
        obj.insert("runs".into(), json!(run_no));
    }

    let p = &sizing.pin;
    Ok(json!({
        "make": make,
        "face": {
            "body": face.body,
            "diameter": face.diameter.map(r2),
            "depth_available": r2(face.depth),
            "centre": r3(face.centre),
            "normal": r3(face.normal),
        },
        "pin": {
            "body": pin_body,
            "diameter": r2(p.d),
            "length": r2(2.0 * p.e),
            "barb_diameter": r2(2.0 * p.rb()),
            "barb_height": r2(p.delta),
            "slot_width": r2(p.w),
            "prong_length": r2(p.e - p.x_root),
            "flat_thickness": r2(p.flat()),
            "prong_strain_percent": r2(100.0 * p.strain()),
        },
        "hole": {
            "diameter": r2(sizing.bore_d()),
            "depth": r2(sizing.hole_depth()),
            "groove_diameter": r2(2.0 * sizing.groove_r()),
            "wall": sizing.wall.map(r2),
        },
        "clearance": sizing.clearance,
        "notes": notes,
    }))
}

// ---------------------------------------------------------------------------------------------
// Reading the picked face
// ---------------------------------------------------------------------------------------------

struct Face {
    body: String,
    /// Where the hole's axis starts: the circle's centre, or the picked point on another face.
    centre: [f64; 3],
    /// Outward unit normal of the face: the hole goes in along `-normal`.
    normal: [f64; 3],
    /// The face's diameter when it is a full circle.
    diameter: Option<f64>,
    /// How much material lies under the centre along `-normal`, mm.
    depth: f64,
    /// A point on the face's round outer edge, when it has one: the hole is tied to it, so it
    /// follows the boss when the boss moves or changes height.
    rim: Option<[f64; 3]>,
}

fn read_face(params: &Value) -> Result<Face, PluginError> {
    let sel = params["face"]
        .as_array()
        .and_then(|a| a.first())
        .ok_or_else(|| invalid("face", "pick the flat, round end face where the pin goes in"))?
        .clone();
    if sel["type"] != "face" {
        return Err(invalid("face", "pick a face"));
    }
    let body = sel["body"].as_str().ok_or_else(|| invalid("face", "the pick names no body"))?.to_string();
    let index = sel["index"].as_u64().ok_or_else(|| invalid("face", "the pick names no face index"))?;
    let picked = vec3(&sel["point"]).ok_or_else(|| invalid("face", "the pick has no point"))?;

    // Area and perimeter: a full circle has P² = 4πA.
    let m = run("inspect.measure", json!({"items": [sel]}))?;
    let item = &m["items"][0];
    if item["planar"].as_bool() != Some(true) {
        return Err(invalid("face", "pick a flat face (the end of a round boss), not a curved one"));
    }
    let area = item["area_mm2"].as_f64().unwrap_or(0.0);
    let perim = item["perimeter_mm"].as_f64().unwrap_or(0.0);
    let round = area > 0.0 && perim > 0.0 && {
        let q = perim * perim / (4.0 * std::f64::consts::PI * area);
        (q - 1.0).abs() < 0.01
    };
    let diameter = round.then(|| 4.0 * area / perim);

    // The face's centroid (the circle's centre) and normal.
    let faces = run("model.faces", json!({"body": body}))?;
    let list = faces["faces"].as_array().or_else(|| faces.as_array()).cloned().unwrap_or_default();
    let info = list
        .iter()
        .find(|f| f["index"].as_u64() == Some(index))
        .ok_or_else(|| invalid("face", format!("face {index} of {body} not found")))?;
    let centre = if round { vec3(&info["centroid"]).unwrap_or(picked) } else { picked };

    // The outward normal, from the exact surface at the centre.
    let c = run("inspect.classify_points", json!({"body": body, "points": [centre], "face": picked}))?;
    let first = &c["results"][0];
    let normal = vec3(&first["normal"])
        .or_else(|| vec3(&info["plane_normal"]))
        .map(unit)
        .ok_or_else(|| invalid("face", "could not read the face's normal"))?;

    let depth = material_depth(&body, centre, normal)?;
    let rim = match diameter {
        Some(d) => rim_edge(&body, info["name"].as_str().unwrap_or_default(), centre, d / 2.0)?,
        None => None,
    };
    Ok(Face { body, centre, normal, diameter, depth, rim })
}

/// A point on the face's circular outer edge: a closed edge of the face at the circle's radius.
fn rim_edge(body: &str, face_name: &str, centre: [f64; 3], radius: f64) -> Result<Option<[f64; 3]>, PluginError> {
    if face_name.is_empty() {
        return Ok(None);
    }
    let edges = run("model.edges", json!({"body": body}))?;
    for e in edges["edges"].as_array().into_iter().flatten() {
        let name = e["name"].as_str().unwrap_or_default();
        if !name.split('|').any(|f| f == face_name) {
            continue;
        }
        let (Some(a), Some(b), Some(m)) = (vec3(&e["start"]), vec3(&e["end"]), vec3(&e["mid"])) else { continue };
        let closed = dist(a, b) < 1e-6;
        if closed && (dist(m, centre) - radius).abs() < 0.01 {
            return Ok(Some(m));
        }
    }
    Ok(None)
}

/// Walk into the body from `centre` along `-normal` and return how far it stays solid.
fn material_depth(body: &str, centre: [f64; 3], n: [f64; 3]) -> Result<f64, PluginError> {
    const STEP: f64 = 0.25;
    const N: usize = 240; // 60 mm per call
    let mut start = 0.0;
    for _ in 0..4 {
        let pts: Vec<[f64; 3]> = (1..=N)
            .map(|k| {
                let t = start + STEP * k as f64;
                [centre[0] - n[0] * t, centre[1] - n[1] * t, centre[2] - n[2] * t]
            })
            .collect();
        let r = run("inspect.classify_points", json!({"body": body, "points": pts}))?;
        let res = r["results"].as_array().cloned().unwrap_or_default();
        if let Some(k) = res.iter().position(|v| v["class"] == "outside") {
            // Last point still in material (or on the far face).
            return Ok(start + STEP * k as f64);
        }
        start += STEP * N as f64;
    }
    Ok(start)
}

// ---------------------------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------------------------

/// The hole: a revolved profile cut into the picked body: lead-in chamfer, bore, 45° step out
/// (prints without support) and the groove the barbs click into.
fn cut_hole(face: &Face, s: &Sizing, run_no: u64) -> Result<(), PluginError> {
    let n = face.normal;
    let u = perpendicular(n);
    let r = s.bore_d() / 2.0;
    let rg = s.groove_r();
    let gtop = s.groove_top();
    let cone_start = gtop - (rg - r);
    let bottom = s.hole_depth();
    let ch = 0.4_f64.min(cone_start - 0.2).max(0.0);

    // Sketch x = radius (along u), sketch y = along the outward normal: negative is into the part.
    let pts = vec![
        [0.0, 0.5],
        [r + ch + 0.5, 0.5],
        [r, -ch],
        [r, -cone_start],
        [rg, -gtop],
        [rg, -bottom],
        [0.0, -bottom],
    ];
    let name = format!("Snap hole {run_no}");
    let cut = match face.rim {
        Some(rim) => cut_linked(face, rim, &pts, &name)?,
        None => {
            // A face that is not round: the hole stays where it was clicked.
            let sk = run(
                "sketch.create",
                json!({"plane": {"origin": face.centre, "x_dir": u, "y_dir": n}, "name": format!("{name} profile")}),
            )?;
            let sketch_id = sk["sketch"].clone();
            run("sketch.line", json!({"points": pts, "closed": true}))?;
            run("sketch.finish", json!({}))?;
            run(
                "solid.revolve",
                json!({
                    "sketch": sketch_id,
                    "axis": {"type": "sketch_axis", "axis": "y"},
                    "operation": "cut",
                    "targets": [face.body],
                    "name": name,
                }),
            )?
        }
    };
    let changed = cut["changed_bodies"].as_array().map(|a| !a.is_empty()).unwrap_or(true);
    if !changed {
        return Err(PluginError::CommandFailed(craft::plugin::types::CommandFailure {
            command: "solid.revolve".into(),
            reason: "the hole cut missed the body".into(),
        }));
    }
    Ok(())
}

/// The hole on a round boss, tied to it: the profile lies on a plane through the boss's axis,
/// held as one rigid group whose top centre sits on the boss's end and whose side runs along the
/// axis, and it turns about that axis. Move the boss or change its height and the hole goes along.
/// `profile` is in (radius, along the outward normal) from the face's centre.
fn cut_linked(face: &Face, rim: [f64; 3], profile: &[[f64; 2]], name: &str) -> Result<Value, PluginError> {
    let n = face.normal;
    let axis_name = format!("{name} axis");
    let centre_name = format!("{name} centre");
    let plane_name = format!("{name} plane");
    let sketch_name = format!("{name} profile");
    run("construct.axis.through_cylinder", json!({"face": {"edge": r3(rim)}, "name": axis_name}))?;
    run("construct.point.center", json!({"of": {"edge": r3(rim)}, "name": centre_name}))?;
    // The world plane the axis lies most in, turned to hold the axis: it follows the axis.
    let bases = [("XY", [0.0, 0.0, 1.0]), ("XZ", [0.0, 1.0, 0.0]), ("YZ", [1.0, 0.0, 0.0])];
    let base = bases.iter().min_by(|a, b| dot(a.1, n).abs().total_cmp(&dot(b.1, n).abs())).map(|b| b.0).unwrap_or("XZ");
    run(
        "construct.plane.at_angle",
        json!({"axis": axis_name, "base": base, "angle": "0 deg", "through_axis": true, "name": plane_name}),
    )?;
    run("sketch.create", json!({"plane": plane_name, "name": sketch_name}))?;
    let sk = run("sketch.inspect", json!({"sketch": sketch_name}))?;
    let w = &sk["world_plane"];
    let (Some(origin), Some(x), Some(y)) = (vec3(&w["origin"]), vec3(&w["x_dir"]), vec3(&w["y_dir"])) else {
        return Err(failed("sketch.inspect", "the hole's sketch has no plane"));
    };
    let (x, y) = (unit(x), unit(y));
    // Across the boss, in the sketch plane.
    let across = {
        let a = sub(x, scale(n, dot(x, n)));
        if dot(a, a) > 1e-6 { unit(a) } else { unit(sub(y, scale(n, dot(y, n)))) }
    };
    let to_sketch = |rho: f64, h: f64| -> [f64; 2] {
        let q = add(add(face.centre, scale(across, rho)), scale(n, h));
        let d = sub(q, origin);
        [r3v(dot(d, x)), r3v(dot(d, y))]
    };

    let linked = run("sketch.project", json!({"refs": [{"point": centre_name}, {"axis": axis_name}], "construction": true}))?;
    let (Some(centre_pt), Some(axis_line)) =
        (linked["created"]["points"][0].as_str(), linked["created"]["curves"][0].as_str())
    else {
        return Err(failed("sketch.project", format!("the boss's centre and axis did not project: {linked}")));
    };
    let pts: Vec<[f64; 2]> = profile.iter().map(|p| to_sketch(p[0], p[1])).collect();
    let drawn = run("sketch.line", json!({"points": pts, "closed": true}))?;
    let mut curves: Vec<String> = ids(&drawn["created"]["curves"]);
    // The last line runs back up the axis to the start.
    let Some(on_axis) = curves.last().cloned() else {
        return Err(failed("sketch.line", "the hole's profile came out empty"));
    };
    // From the face's centre to the profile's top: the point that sits on the boss's end.
    let stub = run(
        "sketch.line",
        json!({"points": [to_sketch(0.0, 0.0), pts[0]], "construction": true}),
    )?;
    let stub_start = stub["created"]["points"][0].as_str().map(String::from);
    curves.extend(ids(&stub["created"]["curves"]));
    let Some(stub_start) = stub_start else {
        return Err(failed("sketch.line", format!("the hole's centre line came out wrong: {stub}")));
    };
    run("sketch.group.make", json!({"curves": curves, "origin": stub_start, "name": format!("{name} shape")}))?;
    run("sketch.constraint.coincident", json!({"a": stub_start, "b": centre_pt}))?;
    run("sketch.constraint.collinear", json!({"a": on_axis, "b": axis_line}))?;
    let solve = run("sketch.solve", json!({}))?;
    if solve["dof"].as_i64().unwrap_or(0) != 0 || solve["profiles"].as_i64() != Some(1) {
        return Err(failed("sketch.solve", format!("the hole's profile is not tied down: {solve}")));
    }
    run("sketch.finish", json!({}))?;
    let cut = run(
        "solid.revolve",
        json!({"sketch": sketch_name, "axis": axis_name, "operation": "cut", "targets": [face.body], "name": name}),
    )?;
    // Helpers only: keep them out of sight.
    let _ = run("browser.visibility", json!({"visible": false, "items": [axis_name, centre_name, plane_name]}));
    Ok(cut)
}

fn ids(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|c| c.as_str().map(String::from)).collect()
}

/// The pin: a revolved barbed profile along X, flattened top and bottom so it lies on the bed,
/// with a slot in each end so the prongs flex sideways (in the plane of the layers).
fn make_pin(p: &Pin, run_no: u64) -> Result<String, PluginError> {
    // Place it beside everything that is already there, lying on the lowest level.
    let m = run("inspect.measure", json!({}))?;
    let bodies = m["bodies"].as_array().cloned().unwrap_or_default();
    let (mut min, mut max) = ([f64::MAX; 3], [f64::MIN; 3]);
    let mut names: Vec<String> = Vec::new();
    for b in &bodies {
        if let Some(n) = b["name"].as_str() {
            names.push(n.to_string());
        }
        if let (Some(lo), Some(hi)) = (vec3(&b["bbox"]["min"]), vec3(&b["bbox"]["max"])) {
            for i in 0..3 {
                min[i] = min[i].min(lo[i]);
                max[i] = max[i].max(hi[i]);
            }
        }
    }
    if bodies.is_empty() || min[0] > max[0] {
        min = [0.0; 3];
        max = [0.0; 3];
    }
    let rb = p.rb();
    let f = p.flat();
    let origin = [r2((min[0] + max[0]) / 2.0), r2(max[1] + 5.0 + rb), r2(min[2] + f / 2.0)];

    let body_name = {
        let mut k = 1;
        loop {
            let cand = if k == 1 { "Snap pin".to_string() } else { format!("Snap pin {k}") };
            if !names.contains(&cand) {
                break cand;
            }
            k += 1;
        }
    };
    let name = format!("Snap pin {run_no}");

    // Profile: x along the pin, y = radius.
    let (e, xs, r0, rt) = (p.e, p.e - p.t_b, p.d / 2.0, p.d / 2.0 - 0.2);
    let pts = vec![
        [-e, 0.0],
        [-e, rt],
        [-xs, rb],
        [-xs, r0],
        [xs, r0],
        [xs, rb],
        [e, rt],
        [e, 0.0],
    ];
    let sk = run(
        "sketch.create",
        json!({"plane": {"origin": origin, "x_dir": [1, 0, 0], "y_dir": [0, 0, 1]}, "name": format!("{name} profile")}),
    )?;
    let sketch_id = sk["sketch"].clone();
    run("sketch.line", json!({"points": pts, "closed": true}))?;
    run("sketch.finish", json!({}))?;
    let rev = run(
        "solid.revolve",
        json!({
            "sketch": sketch_id,
            "axis": {"type": "sketch_axis", "axis": "x"},
            "operation": "new",
            "body_name": body_name,
            "name": name,
        }),
    )?;
    let body = rev["created_bodies"][0].as_str().unwrap_or(&body_name).to_string();

    // Flats: keep a slab `f` thick around the axis.
    run(
        "solid.box",
        json!({
            "center": origin,
            "length": r2(2.0 * e + 2.0),
            "width": r2(2.0 * rb + 2.0),
            "height": r2(f),
            "operation": "intersect",
            "targets": [body],
            "name": format!("{name} flats"),
        }),
    )?;

    // Slots, one per end, round at the root to spread the bending stress.
    let sk = run(
        "sketch.create",
        json!({"plane": {"origin": origin, "x_dir": [1, 0, 0], "y_dir": [0, 1, 0]}, "name": format!("{name} slots")}),
    )?;
    let slot_sketch = sk["sketch"].clone();
    let far = r2(e + p.w + 1.0);
    run("sketch.slot.overall", json!({"p0": [r2(p.x_root), 0.0], "p1": [far, 0.0], "width": r2(p.w)}))?;
    run("sketch.slot.overall", json!({"p0": [-r2(p.x_root), 0.0], "p1": [-far, 0.0], "width": r2(p.w)}))?;
    run("sketch.finish", json!({}))?;
    run(
        "solid.extrude",
        json!({
            "sketch": slot_sketch,
            "distance": r2(p.d + 2.0),
            "direction": "symmetric",
            "operation": "cut",
            "targets": [body],
            "name": format!("{name} slots"),
        }),
    )?;
    Ok(body)
}

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

fn read_storage() -> Result<Value, PluginError> {
    let r = run("storage.get", json!({}))?;
    Ok(match r.get("document") {
        Some(d) if d.is_object() => d.clone(),
        _ => json!({}),
    })
}

fn run(command: &str, args: Value) -> Result<Value, PluginError> {
    let reply = commands::run(command, &args.to_string())?;
    serde_json::from_str(&reply).map_err(|e| invalid(command, e))
}

fn invalid(field: &str, reason: impl ToString) -> PluginError {
    PluginError::InvalidInput(FieldFailure { field: field.into(), reason: reason.to_string() })
}

fn vec3(v: &Value) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / l, v[1] / l, v[2] / l]
}

/// A unit vector perpendicular to `n`.
fn perpendicular(n: [f64; 3]) -> [f64; 3] {
    let a = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    unit([n[1] * a[2] - n[2] * a[1], n[2] * a[0] - n[0] * a[2], n[0] * a[1] - n[1] * a[0]])
}

fn failed(command: &str, reason: impl ToString) -> PluginError {
    PluginError::CommandFailed(craft::plugin::types::CommandFailure { command: command.into(), reason: reason.to_string() })
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}
fn r3v(x: f64) -> f64 {
    let r = (x * 1000.0).round() / 1000.0;
    if r == 0.0 { 0.0 } else { r }
}

fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn r3(v: [f64; 3]) -> [f64; 3] {
    [(v[0] * 1000.0).round() / 1000.0, (v[1] * 1000.0).round() / 1000.0, (v[2] * 1000.0).round() / 1000.0]
}
