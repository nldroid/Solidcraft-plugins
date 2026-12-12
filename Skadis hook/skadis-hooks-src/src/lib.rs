//! SKÅDIS Hooks: a SolidCraft command plugin.
//!
//! Click the back face of a part. The plugin puts IKEA SKÅDIS pegboard hooks on it: a stem that
//! runs through the board's slot and a tooth that hangs down behind the board.
//!
//! "Up" is the world's +Z laid onto the face, so nobody has to pick edges to say which way the
//! part hangs; another direction can be chosen for a face that lies flat. The hooks are one side
//! profile, extruded across, in a rectangular pattern whose counts, spacing and every size are
//! `skadis_*` parameters of the design: add a column or a row later by changing a number.

wit_bindgen::generate!({ path: "wit", world: "command-plugin" });

mod fit;

use craft::plugin::commands;
use craft::plugin::types::{CommandFailure, FieldFailure, PluginError};
use fit::{FaceSpan, HookSize};
use serde_json::{Value, json};

struct Plugin;

impl exports::craft::plugin::entry::Guest for Plugin {
    fn execute(entry: String, params: String) -> Result<String, PluginError> {
        let params: Value = serde_json::from_str(&params).map_err(|e| invalid("params", e))?;
        match entry.as_str() {
            "add-hooks" => add_hooks(&params).map(|v| v.to_string()),
            _ => Err(invalid("entry", format!("no entry `{entry}`"))),
        }
    }
}

export!(Plugin);

type V3 = [f64; 3];

// ---------------------------------------------------------------------------------------------
// The entry
// ---------------------------------------------------------------------------------------------

fn add_hooks(params: &Value) -> Result<Value, PluginError> {
    let cols = count_param(params, "columns", 0)?;
    let rows = count_param(params, "rows", 1)?;
    let top = params["from_top"].as_f64().unwrap_or(5.0);
    if !(top >= 0.0) {
        return Err(invalid("from_top", "must be 0 or more"));
    }
    let staggered = match params["layout"].as_str().unwrap_or("grid") {
        "grid" => false,
        "staggered" => true,
        other => return Err(invalid("layout", format!("unknown layout `{other}`"))),
    };
    let clearance: f64 = match &params["clearance"] {
        Value::Null => 0.1,
        Value::String(t) => t.parse().map_err(|e| invalid("clearance", e))?,
        v => v.as_f64().ok_or_else(|| invalid("clearance", "a number of mm"))?,
    };
    if !(0.0..1.0).contains(&clearance) {
        return Err(invalid("clearance", "between 0 and 1 mm"));
    }
    let mut notes: Vec<String> = Vec::new();

    let face = read_face(params)?;
    let (up, up_label) = up_direction(params["up"].as_str().unwrap_or("auto"), face.normal, &mut notes)?;
    let n = face.normal;
    // The sketch plane's normal: sketch x runs out of the face, sketch y up, so this runs across.
    let m = cross(n, up);
    let right = neg(m); // the way the columns count: from the plane's first column across

    // Parameters: shared sizes are reused when the design has them (the user may have tuned
    // them), each run's own counts get a suffix after the first run.
    let existing = list_parameters()?;
    let size = HookSize { width: SLOT - 2.0 * clearance, ..hook_size(&existing) };
    size.check().map_err(|m| invalid("face", m))?;
    let run_no = next_run(&existing);
    let sfx = if run_no == 1 { String::new() } else { format!("_{run_no}") };
    let label = if run_no == 1 { String::new() } else { format!(" {run_no}") };

    // A tube or rod first gets a flat pad; the hooks go on its back.
    let padded = face.cylinder.is_some();
    let (face, cols, rows) = match face.cylinder {
        Some(c) => build_pad(&face, &c, &size, top, cols, rows, right, up, &label, &mut notes)?,
        None => (face, cols, rows),
    };

    // The face's extent, in its own directions.
    let (amin, amax, umin, umax) = face_extent(&face, right, up)?;
    let span = FaceSpan { width: amax - amin, height: umax - umin };
    let mid = (amin + amax) / 2.0;
    // Counts that cannot fit even the face's bounding box are refused right away.
    let boxed = fit::layout(span, &size, top, cols, rows, staggered).map_err(|m| invalid("face", m))?;

    // The face's outline need not be a rectangle: `From top` counts from the face's own edge
    // above the hooks, where that edge is lowest. With "fill", the most columns (then rows) whose
    // every stem lies on the face are used.
    let mut outline = Outline::new(&face, right, up, umin, umax, &size);
    let least = if staggered { 2 } else { 1 };
    let col_tries: Vec<usize> = if cols == 0 { (least..=boxed.cols).rev().collect() } else { vec![boxed.cols] };
    let mut chosen: Option<(fit::Layout, f64, V3)> = None;
    let mut refusal: Option<PluginError> = None;
    'cols: for n in col_tries {
        let positions: Vec<f64> = (0..n).map(|i| mid + (i as f64 - (n as f64 - 1.0) / 2.0) * size.pitch).collect();
        let tops = outline.tops(&positions)?;
        let Some(mut uref) = tops.iter().copied().reduce(|x, y| match (x, y) {
            (Some(x), Some(y)) => Some(x.min(y)),
            _ => None,
        }).flatten() else {
            let i = tops.iter().position(|t| t.is_none()).unwrap_or(0);
            refusal = Some(invalid(
                "face",
                format!("with {n} column(s), column {} has no room for a hook on the face: use fewer columns", i + 1),
            ));
            continue;
        };
        if umax - uref < 0.01 {
            uref = umax;
        }
        let l = match fit::layout(FaceSpan { width: span.width, height: uref - umin }, &size, top, n, rows, staggered) {
            Ok(l) => l,
            Err(m) => {
                refusal = Some(invalid("face", m));
                continue;
            }
        };
        let p = face.picked;
        let origin = add(add(p, scale(right, mid - dot(p, right))), scale(up, uref - dot(p, up)));
        let row_tries: Vec<usize> = if rows == 0 { (1..=l.rows).rev().collect() } else { vec![l.rows] };
        for k in row_tries {
            let lk = fit::Layout { rows: k, ..l };
            // Every stem must sit on the picked face: a hole, a notch or a step under it leaves
            // the hook hanging in the air or in the wrong body.
            let gaps = backing_gaps(&face, &lk, &size, top, origin, right, up)?;
            if gaps.is_empty() {
                chosen = Some((lk, uref, origin));
                break 'cols;
            }
            refusal = Some(invalid(
                "face",
                format!(
                    "the face does not reach under every hook ({}): it has a hole, notch or step there. Use fewer columns or rows, or change From top",
                    gaps.join("; ")
                ),
            ));
        }
    }
    let Some((layout, uref, origin)) = chosen else {
        return Err(refusal.unwrap_or_else(|| invalid("face", "no hook fits on the face")));
    };
    let layout = fit::Layout { cols_fit: boxed.cols_fit, rows_fit: layout.rows_fit, ..layout };
    if cols == 0 && !padded {
        notes.push(format!("{} columns fill the face", layout.cols));
    }
    if uref < umax {
        notes.push(format!(
            "the face's top edge is not straight: the first row is From top below the edge where it is lowest over the hooks, {} mm below the face's highest point",
            r2(umax - uref)
        ));
    }

    let p_cols = format!("skadis_cols{sfx}");
    let p_rows = format!("skadis_rows{sfx}");
    let p_top = format!("skadis_top{sfx}");

    let mut added: Vec<String> = Vec::new();
    // The clearance sets the hook's width in the slot, for every set of hooks in the design.
    let had_clearance = existing.iter().find(|(n, _)| n == "skadis_clearance").map(|(_, v)| *v);
    match had_clearance {
        None => {
            add_parameter("skadis_clearance", &format!("{} mm", r3v(clearance)), "Gap each side of a hook in its 5 mm slot")?;
            added.push("skadis_clearance".into());
        }
        Some(v) if (v - clearance).abs() > 1e-9 => {
            run("parameters.change", json!({"changes": {"skadis_clearance": format!("{} mm", r3v(clearance))}}))?;
            notes.push(format!("skadis_clearance is now {clearance} mm (was {v} mm): every set of hooks in this design takes it"));
        }
        Some(_) => {}
    }
    for (name, value, comment) in shared_parameters(&size) {
        if !existing.iter().any(|(n, _)| n == name) {
            add_parameter(name, &value, comment)?;
            added.push(name.to_string());
        } else if name == "skadis_width" && had_clearance.is_none() {
            // A design from before the clearance setting: its width now follows the clearance.
            run("parameters.change", json!({"changes": {"skadis_width": value}}))?;
        }
    }
    add_parameter(&p_cols, &layout.cols.to_string(), "SKÅDIS hook columns (40 mm apart)")?;
    let rows_comment = if staggered {
        "SKÅDIS hook rows, staggered: 20 mm apart, every other row between the columns"
    } else {
        "SKÅDIS hook rows (40 mm apart)"
    };
    add_parameter(&p_rows, &layout.rows.to_string(), rows_comment)?;
    add_parameter(&p_top, &format!("{} mm", r2(top)), "SKÅDIS hooks: from the face's top to the first row")?;
    added.extend([p_cols.clone(), p_rows.clone(), p_top.clone()]);

    // The side profile lies in a plane across the face, on the first column; the pattern counts
    // across from there. That plane is the midplane between the face's two side faces when it
    // has them, so the hooks stay centred when the part gets wider or narrower.
    let plane_name = format!("Skadis hook plane{label}");
    let base = match side_faces(&face, right, amin, amax)? {
        Some((left_pt, right_pt)) => {
            run(
                "construct.plane.midplane",
                json!({"a": {"face": r3(left_pt), "body": face.body}, "b": {"face": r3(right_pt), "body": face.body}, "name": plane_name}),
            )?;
            json!(plane_name)
        }
        None => {
            notes.push(
                "the face has no parallel side faces: the hooks follow the face in and out and its top edge, but not a change in its width"
                    .into(),
            );
            json!({"origin": r3(origin), "x_dir": r6(n), "y_dir": r6(up)})
        }
    };
    let centred = base.is_string();
    let ctx = SetContext { face: &face, size: &size, n, up, origin, uref, top, base, p_top: &p_top };

    let mut features: Vec<String> = if centred { vec![plane_name.clone()] } else { Vec::new() };
    let main_rows = if staggered { format!("ceil({p_rows} / 2)") } else { p_rows.clone() };
    features.extend(hook_set(
        &ctx,
        &HookSet {
            label: label.clone(),
            offset: format!("({p_cols} - 1) * skadis_pitch / 2"),
            down: 0.0,
            down_expr: String::new(),
            count1: p_cols.clone(),
            count2: main_rows,
        },
    )?);
    if staggered && layout.rows > 1 {
        // The in-between rows: half a pitch lower and between the columns, one hook fewer.
        features.extend(hook_set(
            &ctx,
            &HookSet {
                label: format!("{label} between"),
                offset: format!("({p_cols} - 2) * skadis_pitch / 2"),
                down: size.pitch / 2.0,
                down_expr: " + skadis_pitch / 2".into(),
                count1: format!("{p_cols} - 1"),
                count2: format!("floor({p_rows} / 2)"),
            },
        )?);
        notes.push(format!("staggered: keep {p_rows} at 2 or more, the in-between rows need at least one row"));
    }

    // The midplane only carries the sketch: keep it out of sight.
    // (SolidCraft 0.62.0 reports this as done inside a plugin run, then shows the plane anyway.)
    if centred {
        run("browser.visibility", json!({"visible": false, "items": [plane_name]}))?;
    }

    // Every hook is part of the picked body: no copy may float apart.
    let m = run("inspect.measure", json!({}))?;
    let stray: Vec<String> = m["bodies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| b["name"].as_str())
        .filter(|name| name.starts_with(&format!("{} (", face.body)))
        .map(String::from)
        .collect();
    if !stray.is_empty() {
        return Err(failed("solid.pattern.rectangular", format!("hooks came out as separate bodies: {}", stray.join(", "))));
    }

    let hooks: Vec<Value> = layout
        .hooks()
        .into_iter()
        .map(|(col, row)| {
            let (across, down) = fit::stem_centre(&layout, &size, top, col, row);
            json!(r3(add(add(origin, scale(right, across)), scale(up, -down))))
        })
        .collect();

    Ok(json!({
        "body": face.body,
        "face": {
            "width": r2(span.width),
            "height": r2(span.height),
            "normal": r3(n),
        },
        "up": {"choice": up_label, "direction": r3(up)},
        "columns": layout.cols,
        "rows": layout.rows,
        "room_for": {"columns": layout.cols_fit, "rows": layout.rows_fit},
        "hooks": hooks,
        "layout": if staggered { "staggered" } else { "grid" },
        "clearance": clearance,
        "features": features,
        "follows_face": {"depth_and_top": true, "width": centred},
        "pad": padded,
        "parameters_added": added,
        "notes": notes,
    }))
}

/// SKÅDIS slots are 5 mm wide.
const SLOT: f64 = 5.0;

/// What every set of hooks of one run shares.
struct SetContext<'a> {
    face: &'a Face,
    size: &'a HookSize,
    n: V3,
    up: V3,
    /// On the face, centred across it, at the edge the rows count From top from.
    origin: V3,
    uref: f64,
    top: f64,
    /// The plane the profile sketches are offset from: the midplane's name, or an explicit plane.
    base: Value,
    p_top: &'a str,
}

/// One rectangular set of hooks: a profile on its first column, extruded, rounded and patterned.
struct HookSet {
    label: String,
    /// From the base plane to the set's first column.
    offset: String,
    /// How much lower than the first row the set starts, mm, and the same as an expression to add.
    down: f64,
    down_expr: String,
    count1: String,
    count2: String,
}

/// Builds one set; returns its features.
fn hook_set(c: &SetContext, set: &HookSet) -> Result<Vec<String>, PluginError> {
    let (face, size, n, up, origin) = (c.face, c.size, c.n, c.up, c.origin);
    let label = &set.label;
    let top = c.top + set.down;
    let sketch_name = format!("Skadis hook profile{label}");
    run("sketch.create", json!({"plane": c.base, "offset": set.offset, "name": sketch_name}))?;
    let plane = sketch_frame(&sketch_name)?;
    let to_sketch = |q: V3| -> [f64; 2] {
        let d = sub(q, plane.origin);
        [r3v(dot(d, plane.x)), r3v(dot(d, plane.y))]
    };

    // The face, cut by the sketch plane: a line linked to the face, so the hook follows it.
    let cut = run("sketch.intersect", json!({"refs": [{"face": r3(face.picked), "body": face.body}], "construction": true}))?;
    let face_line = face_section(&sketch_name, &cut, up)?;

    // The profile, drawn where it belongs and then tied to the face line.
    let (b, h, d, t) = (size.board, size.height, size.drop, size.tooth);
    // Projecting onto the plane drops the part across it, so `origin` serves every column.
    let at = |out: f64, down: f64| to_sketch(add(add(origin, scale(n, out)), scale(up, -down)));
    let pts = vec![
        at(0.0, top),
        at(b + t, top),
        at(b + t, top + h + d),
        at(b, top + h + d),
        at(b, top + h),
        at(0.0, top + h),
    ];
    let drawn = run("sketch.line", json!({"points": pts, "closed": true}))?;
    let ids: Vec<String> = drawn["created"]["curves"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c.as_str().map(String::from))
        .collect();
    let first_point = drawn["created"]["points"][0].as_str().map(String::from);
    let (Some(start), true) = (first_point, ids.len() == 6) else {
        return Err(failed("sketch.line", format!("the hook outline came out wrong: {drawn}")));
    };
    let fl = face_line.curve.as_str();
    // out, down, in, up, in, back: the back lies on the face.
    run("sketch.constraint.collinear", json!({"a": ids[5], "b": fl}))?;
    for (i, rel) in [(0, "perpendicular"), (1, "parallel"), (2, "perpendicular"), (3, "parallel"), (4, "perpendicular")] {
        run(&format!("sketch.constraint.{rel}"), json!({"a": ids[i], "b": fl}))?;
    }
    // The face line's top is the face's edge right above the set's first column; the rows count
    // From top from the edge where it is lowest over the hooks, which can be further down.
    let above = dot(face_line.top, up) - c.uref;
    let p_top = c.p_top;
    let mut top_value = if above.abs() < 0.005 { p_top.to_string() } else { format!("{p_top} + {} mm", r3v(above)) };
    top_value.push_str(&set.down_expr);
    run("sketch.dimension", json!({"entities": [face_line.top_point, start], "value": top_value}))?;
    run("sketch.dimension", json!({"entities": [ids[0]], "value": "skadis_board + skadis_tooth"}))?;
    run("sketch.dimension", json!({"entities": [ids[5]], "value": "skadis_height"}))?;
    run("sketch.dimension", json!({"entities": [ids[1]], "value": "skadis_height + skadis_drop"}))?;
    run("sketch.dimension", json!({"entities": [ids[2]], "value": "skadis_tooth"}))?;
    run(
        "sketch.fillet",
        json!({"points": [{"a": ids[0], "b": ids[1]}, {"a": ids[1], "b": ids[2]}, {"a": ids[2], "b": ids[3]}], "radius": "skadis_round"}),
    )?;
    // The inside corner too: then each side's outline is one smooth chain, which one 3D
    // fillet pick rounds from the face round to the face.
    run("sketch.fillet", json!({"points": [{"a": ids[3], "b": ids[4]}], "radius": "skadis_round"}))?;
    let solve = run("sketch.solve", json!({}))?;
    if solve["dof"].as_i64().unwrap_or(0) != 0 || solve["profiles"].as_i64() != Some(1) {
        return Err(failed("sketch.solve", format!("the hook profile did not close: {solve}")));
    }
    run("sketch.finish", json!({}))?;

    let hook_name = format!("Skadis hook{label}");
    let ext = run(
        "solid.extrude",
        json!({
            "sketch": sketch_name,
            "distance": "skadis_width",
            "direction": "symmetric",
            "operation": "join",
            "targets": [face.body],
            "name": hook_name,
        }),
    )?;
    if ext["changed_bodies"].as_array().map(|a| a.is_empty()).unwrap_or(true)
        || ext["created_bodies"].as_array().map(|a| !a.is_empty()).unwrap_or(false)
    {
        return Err(failed("solid.extrude", "the hook did not join the part"));
    }

    // Round both sides of the hook, so it slides into the slot. A pick on the stem's top edge,
    // on each side of the first column's plane, takes that side's whole outline.
    let on_top = add(add(origin, scale(n, size.reach() / 2.0)), scale(up, -top));
    let on_plane = add(on_top, scale(plane.normal, dot(sub(plane.origin, on_top), plane.normal)));
    let half = size.width / 2.0;
    let rounds_name = format!("Skadis hook rounds{label}");
    let rounds = run(
        "solid.fillet",
        json!({
            "edges": [r3(add(on_plane, scale(plane.normal, half))), r3(add(on_plane, scale(plane.normal, -half)))],
            "radius": "skadis_round",
            "body": face.body,
            "name": rounds_name,
        }),
    )?;
    if rounds["changed_bodies"].as_array().map(|a| a.is_empty()).unwrap_or(true) {
        return Err(failed("solid.fillet", "the hook's edges were not rounded"));
    }

    let pattern_name = format!("Skadis hooks{label}");
    run(
        "solid.pattern.rectangular",
        json!({
            "features": [hook_name, rounds_name],
            // The offset moved the plane along its normal to the first column: count back.
            "dir1": r6(neg(plane.normal)),
            "count1": set.count1,
            "spacing1": "skadis_pitch",
            "dir2": r6(neg(up)),
            "count2": set.count2,
            "spacing2": "skadis_pitch",
            "name": pattern_name,
        }),
    )?;
    Ok(vec![sketch_name, hook_name, rounds_name, pattern_name])
}

// ---------------------------------------------------------------------------------------------
// Reading the picked face
// ---------------------------------------------------------------------------------------------

struct Face {
    body: String,
    /// Its name, as edges list the two faces they border: "F2:side:l1".
    name: String,
    picked: V3,
    /// Outward unit normal.
    normal: V3,
    /// The round face it is, when it is the outside of a tube or rod: it gets a flat pad.
    cylinder: Option<Cylinder>,
}

#[derive(Clone, Copy)]
struct Cylinder {
    origin: V3,
    axis: V3,
    radius: f64,
}

fn read_face(params: &Value) -> Result<Face, PluginError> {
    let sel = params["face"]
        .as_array()
        .and_then(|a| a.first())
        .ok_or_else(|| invalid("face", "pick the flat back face that rests against the board"))?
        .clone();
    if sel["type"] != "face" {
        return Err(invalid("face", "pick a face"));
    }
    let body = sel["body"].as_str().ok_or_else(|| invalid("face", "the pick names no body"))?.to_string();
    let index = sel["index"].as_u64().ok_or_else(|| invalid("face", "the pick names no face index"))?;
    let picked = vec3(&sel["point"]).ok_or_else(|| invalid("face", "the pick has no point"))?;

    let m = run("inspect.measure", json!({"items": [sel]}))?;
    let planar = m["items"][0]["planar"].as_bool() == Some(true);

    let faces = run("model.faces", json!({"body": body}))?;
    let info = faces["faces"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|f| f["index"].as_u64() == Some(index))
        .ok_or_else(|| invalid("face", format!("face {index} of {body} not found")))?;
    let name = info["name"].as_str().unwrap_or_default().to_string();

    if planar {
        // The exact outward normal, where the face was picked.
        let c = run("inspect.classify_points", json!({"body": body, "points": [picked]}))?;
        let normal = vec3(&c["results"][0]["normal"])
            .or_else(|| vec3(&info["plane_normal"]))
            .map(unit)
            .ok_or_else(|| invalid("face", "could not read the face's normal"))?;
        return Ok(Face { body, name, picked, normal, cylinder: None });
    }

    // A round face: the outside of a tube or rod, which gets a flat pad first.
    let not_round = || {
        invalid("face", "pick a flat face: the hooks need a flat back to rest against the board. On a round part, model a flat face for them first")
    };
    // Round faces are not supported: model a flat face for the hooks first.
    if info["surface_type"] != "cylinder" || ROUND_FACES_OFF {
        return Err(not_round());
    }
    let cyl = &info["cylinder"];
    let (Some(origin), Some(axis), Some(radius)) = (vec3(&cyl["origin"]), vec3(&cyl["axis"]), cyl["radius"].as_f64())
    else {
        return Err(not_round());
    };
    let axis = unit(axis);
    let cylinder = Cylinder { origin, axis, radius };
    // Straight out from the axis through the pick: the outside's normal.
    let normal = unit(radial(&cylinder, picked));
    // A click in the app lands on the drawn mesh, a little inside the true round face: move it
    // onto the face, or the pad's back (which touches the true face) is not where it was picked.
    let picked = add(sub(picked, radial(&cylinder, picked)), scale(normal, radius));
    let c = run("inspect.classify_points", json!({"body": body, "points": [add(picked, scale(normal, 0.05))]}))?;
    if c["results"][0]["class"] != "outside" {
        return Err(invalid("face", "pick the outside of the tube, not its inside"));
    }
    Ok(Face { body, name, picked, normal, cylinder: Some(cylinder) })
}

/// From the cylinder's axis to `p`, square to the axis.
fn radial(c: &Cylinder, p: V3) -> V3 {
    let d = sub(p, c.origin);
    sub(d, scale(c.axis, dot(d, c.axis)))
}

// ---------------------------------------------------------------------------------------------
// A flat pad on a tube
// ---------------------------------------------------------------------------------------------

/// The tube pad is switched off: on round parts the user models a flat face instead.
const ROUND_FACES_OFF: bool = true;

/// Room left round the hooks on the pad, mm.
const PAD_MARGIN: f64 = 3.0;
/// How far into the tube the pad reaches past the curve at its edges, mm.
const PAD_GRIP: f64 = 1.5;

/// Gives a round face a flat pad on the board side: a slab on the plane that touches the face
/// where it was picked, reaching into the tube, with the tube's bore cut back out of it so the
/// inside stays clear. Returns the pad's flat back face, and the hook counts the pad was sized
/// for (columns across a standing tube, rows across a lying one).
#[allow(clippy::too_many_arguments)]
fn build_pad(
    face: &Face,
    c: &Cylinder,
    size: &HookSize,
    top: f64,
    cols: usize,
    rows: usize,
    right: V3,
    up: V3,
    label: &str,
    notes: &mut Vec<String>,
) -> Result<(Face, usize, usize), PluginError> {
    let standing = dot(c.axis, up).abs() > 0.98;
    let lying = dot(c.axis, right).abs() > 0.98;
    if !standing && !lying {
        return Err(invalid(
            "up",
            "the tube must stand along Up or lie across it: choose Up so that it does",
        ));
    }
    let (amin, amax, umin, umax) = face_extent(face, right, up)?;
    let (pa, pu) = (dot(face.picked, right), dot(face.picked, up));
    // Across the curve the pad may reach 80 % of the radius either side of the pick.
    let room = 2.0 * 0.8 * c.radius;
    let diameter = r2(2.0 * c.radius);
    let (pad_cols, pad_rows, a0, a1, u0, u1, half);
    if standing {
        let need = |k: usize| (k as f64 - 1.0) * size.pitch + size.width + 2.0 * PAD_MARGIN;
        let fit = fit::fit_count(room, size.width + 2.0 * PAD_MARGIN, size.pitch);
        let k = if cols == 0 { fit } else { cols };
        if k == 0 || need(k) > room + 1e-9 {
            return Err(invalid(
                "face",
                format!("a {diameter} mm tube has room for {fit} column(s) of hooks: a flat pad wider than that would stand off the tube"),
            ));
        }
        let w = need(k);
        (pad_cols, pad_rows, a0, a1, u0, u1, half) = (k, rows, pa - w / 2.0, pa + w / 2.0, umin, umax, w / 2.0);
    } else {
        let need = |k: usize| top + (k as f64 - 1.0) * size.pitch + size.height + PAD_MARGIN;
        let fit = if room > top { fit::fit_count(room - top - PAD_MARGIN, size.height, size.pitch) } else { 0 };
        let k = if rows == 0 { fit } else { rows };
        if k == 0 || need(k) > room + 1e-9 {
            return Err(invalid(
                "face",
                format!("a {diameter} mm tube has room for {fit} row(s) of hooks {top} mm from the pad's top"),
            ));
        }
        let h = need(k);
        (pad_cols, pad_rows, a0, a1, u0, u1, half) = (cols, k, amin, amax, pu - h / 2.0, pu + h / 2.0, h / 2.0);
    }
    let r = c.radius;
    let depth = r - (r * r - half * half).sqrt() + PAD_GRIP;

    // The board's plane: touching the tube where it was picked. It follows the tube.
    let plane_name = format!("Skadis pad plane{label}");
    let sketch_name = format!("Skadis pad{label} sketch");
    let pad_name = format!("Skadis pad{label}");
    run(
        "construct.plane.tangent",
        json!({"face": {"face": r3(face.picked), "body": face.body}, "at": r3(face.picked), "name": plane_name}),
    )?;
    run("sketch.create", json!({"plane": plane_name, "name": sketch_name}))?;
    let frame = sketch_frame(&sketch_name)?;
    let corner = |a: f64, u: f64| {
        let q = add(add(face.picked, scale(right, a - pa)), scale(up, u - pu));
        let d = sub(q, frame.origin);
        [r3v(dot(d, frame.x)), r3v(dot(d, frame.y))]
    };
    run("sketch.line", json!({"points": [corner(a0, u0), corner(a1, u0), corner(a1, u1), corner(a0, u1)], "closed": true}))?;
    run("sketch.finish", json!({}))?;
    let into = if dot(frame.normal, face.normal) > 0.0 { "negative" } else { "positive" };
    run(
        "solid.extrude",
        json!({"sketch": sketch_name, "distance": r2(depth), "direction": into, "operation": "new", "body_name": pad_name, "name": pad_name}),
    )?;

    // Cut every bore of the tube back out of the pad, so what the tube holds still fits.
    let bores = bores(face, c)?;
    let probes: Vec<V3> = bores
        .iter()
        .map(|(_, br)| r3(add(add(c.origin, scale(c.axis, dot(sub(face.picked, c.origin), c.axis))), scale(face.normal, br - 0.05))))
        .collect();
    let probes_before = classify(&face.body, &probes)?;
    for (i, (edge_pt, _)) in bores.iter().enumerate() {
        let on_axis = add(c.origin, scale(c.axis, dot(sub(*edge_pt, c.origin), c.axis)));
        let x = perpendicular(c.axis);
        let bore_sketch = format!("Skadis pad{label} bore{}", if i == 0 { String::new() } else { format!(" {}", i + 1) });
        run(
            "sketch.create",
            json!({"plane": {"origin": r3(on_axis), "x_dir": r6(x), "y_dir": r6(cross(c.axis, x))}, "name": bore_sketch}),
        )?;
        run("sketch.project", json!({"refs": [{"edge": r3(*edge_pt), "body": face.body}]}))?;
        run("sketch.finish", json!({}))?;
        run(
            "solid.extrude",
            json!({"sketch": bore_sketch, "through_all": true, "direction": "symmetric", "operation": "cut", "targets": [pad_name], "name": bore_sketch}),
        )?;
    }

    run(
        "solid.combine",
        json!({"target": face.body, "tools": [pad_name], "operation": "join", "name": format!("Skadis pad{label} join")}),
    )?;
    // (SolidCraft 0.62.0 shows planes a plugin hides again; try anyway.)
    run("browser.visibility", json!({"visible": false, "items": [plane_name]}))?;

    // The bores are still clear, just inside their walls, where the pad is.
    let after = classify(&face.body, &probes)?;
    if probes_before.iter().zip(&after).any(|(b, a)| b == "outside" && a != "outside") {
        return Err(failed("solid.combine", "the pad reached into the tube's bore"));
    }

    // The pad's flat back is the face the hooks go on. The pick is on it only to within the
    // rounding of the numbers, which on a slanted plane can land a hair off it: try the pick and
    // a few points either side of it along the normal.
    let on_plane = sub(face.picked, scale(frame.normal, dot(sub(face.picked, frame.origin), frame.normal)));
    let tries: Vec<V3> = [0.0, -0.0005, 0.0005, -0.002, 0.002].iter().map(|t| add(on_plane, scale(face.normal, *t))).collect();
    let k = run("inspect.classify_points", json!({"body": face.body, "points": tries}))?;
    let found = k["results"].as_array().into_iter().flatten().zip(&tries).find_map(|(res, p)| {
        let name = res["face"].as_str().unwrap_or_default();
        (res["class"] == "on" && !name.is_empty()).then(|| (name.to_string(), p))
    });
    let Some((name, _)) = found else {
        return Err(failed("solid.extrude", "the pad's back is not where the tube was picked"));
    };
    notes.push(format!(
        "the tube got a flat pad {} x {} mm for the hooks{}",
        r2(a1 - a0),
        r2(u1 - u0),
        if bores.is_empty() { String::new() } else { ", with its bore cut back out".into() }
    ));
    Ok((Face { body: face.body.clone(), name, picked: on_plane, normal: face.normal, cylinder: None }, pad_cols, pad_rows))
}

/// The tube's bores: the round faces inside it on the same axis, each as a point on one of its
/// circular edges and its radius.
fn bores(face: &Face, c: &Cylinder) -> Result<Vec<(V3, f64)>, PluginError> {
    let faces = run("model.faces", json!({"body": face.body}))?;
    let edges = run("model.edges", json!({"body": face.body}))?;
    let mut out = Vec::new();
    for f in faces["faces"].as_array().into_iter().flatten() {
        if f["surface_type"] != "cylinder" {
            continue;
        }
        let cyl = &f["cylinder"];
        let (Some(o), Some(a), Some(r)) = (vec3(&cyl["origin"]), vec3(&cyl["axis"]), cyl["radius"].as_f64()) else {
            continue;
        };
        let on_axis = dot(unit(a), c.axis).abs() > 0.9999 && dot(radial(c, o), radial(c, o)).sqrt() < 1e-3;
        if !on_axis || r >= c.radius - 1e-6 {
            continue;
        }
        let fname = f["name"].as_str().unwrap_or_default();
        // A whole circle: an edge that ends where it starts.
        let circle = edges["edges"].as_array().into_iter().flatten().find(|e| {
            let name = e["name"].as_str().unwrap_or_default();
            let (Some(s), Some(t)) = (vec3(&e["start"]), vec3(&e["end"])) else { return false };
            name.split('|').any(|n| n == fname) && dot(sub(s, t), sub(s, t)) < 1e-8
        });
        if let Some(e) = circle.and_then(|e| vec3(&e["mid"])) {
            out.push((e, r));
        }
    }
    Ok(out)
}

fn classify(body: &str, points: &[V3]) -> Result<Vec<String>, PluginError> {
    if points.is_empty() {
        return Ok(Vec::new());
    }
    let k = run("inspect.classify_points", json!({"body": body, "points": points}))?;
    Ok(k["results"].as_array().into_iter().flatten().map(|r| r["class"].as_str().unwrap_or_default().to_string()).collect())
}

fn perpendicular(n: V3) -> V3 {
    let a = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    unit(cross(n, a))
}

/// Which way is up on the face: a world axis laid onto the face.
fn up_direction(choice: &str, n: V3, notes: &mut Vec<String>) -> Result<(V3, String), PluginError> {
    let axis = |s: &str| -> Option<V3> {
        Some(match s {
            "+z" => [0.0, 0.0, 1.0],
            "-z" => [0.0, 0.0, -1.0],
            "+y" => [0.0, 1.0, 0.0],
            "-y" => [0.0, -1.0, 0.0],
            "+x" => [1.0, 0.0, 0.0],
            "-x" => [-1.0, 0.0, 0.0],
            _ => return None,
        })
    };
    // Within about 18° of the face's normal an axis says too little about "up" on the face.
    const STEEP: f64 = 0.95;
    let label = if choice == "auto" {
        if dot(n, [0.0, 0.0, 1.0]).abs() < STEEP {
            "+z"
        } else {
            notes.push(
                "the face lies flat, so +Z cannot be up: +Y is up (the part hangs with its +Y side on top). Choose Up to change it"
                    .into(),
            );
            "+y"
        }
    } else {
        choice
    };
    let a = axis(label).ok_or_else(|| invalid("up", format!("unknown direction `{choice}`")))?;
    if dot(n, a).abs() >= STEEP {
        return Err(invalid("up", format!("{label} points out of this face: choose a direction that runs along it")));
    }
    let up = unit(sub(a, scale(n, dot(a, n))));
    Ok((up, label.to_uppercase()))
}

/// The face's extent across (`right`) and up: from its edges, which name the faces they border.
fn face_extent(face: &Face, right: V3, up: V3) -> Result<(f64, f64, f64, f64), PluginError> {
    let edges = run("model.edges", json!({"body": face.body}))?;
    let (mut amin, mut amax, mut umin, mut umax) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    let mut found = 0;
    for e in edges["edges"].as_array().into_iter().flatten() {
        let name = e["name"].as_str().unwrap_or_default();
        if !name.split('|').any(|f| f == face.name) {
            continue;
        }
        found += 1;
        for key in ["start", "end", "mid"] {
            if let Some(q) = vec3(&e[key]) {
                let (a, u) = (dot(q, right), dot(q, up));
                amin = amin.min(a);
                amax = amax.max(a);
                umin = umin.min(u);
                umax = umax.max(u);
            }
        }
    }
    if found == 0 || amin > amax {
        return Err(invalid("face", "could not find the face's edges"));
    }
    Ok((amin, amax, umin, umax))
}

/// The faces that bound the picked face on its left and right, when both are flat and face
/// straight across: a point on each, for the midplane between them.
fn side_faces(face: &Face, right: V3, amin: f64, amax: f64) -> Result<Option<(V3, V3)>, PluginError> {
    let edges = run("model.edges", json!({"body": face.body}))?;
    let faces = run("model.faces", json!({"body": face.body}))?;
    let faces = faces["faces"].as_array().cloned().unwrap_or_default();
    // The neighbour across the edge of the face that runs along `at`, and its point.
    let neighbour = |at: f64| -> Option<V3> {
        let mut found: Option<V3> = None;
        for e in edges["edges"].as_array().into_iter().flatten() {
            let name = e["name"].as_str().unwrap_or_default();
            let parts: Vec<&str> = name.split('|').collect();
            if parts.len() != 2 || !parts.contains(&face.name.as_str()) {
                continue;
            }
            let on_side = ["start", "end", "mid"]
                .iter()
                .all(|k| vec3(&e[*k]).map(|q| (dot(q, right) - at).abs() < 1e-3).unwrap_or(false));
            if !on_side {
                continue;
            }
            let other = if parts[0] == face.name { parts[1] } else { parts[0] };
            let info = faces.iter().find(|f| f["name"].as_str() == Some(other))?;
            let normal = vec3(&info["plane_normal"])?;
            if info["surface_type"] != "plane" || dot(unit(normal), right).abs() < 0.9999 {
                return None;
            }
            let p = vec3(&info["point"])?;
            if found.is_some() {
                return None; // more than one face along that side
            }
            found = Some(p);
        }
        found
    };
    Ok(match (neighbour(amin), neighbour(amax)) {
        (Some(l), Some(r)) => Some((l, r)),
        _ => None,
    })
}

struct Frame {
    origin: V3,
    x: V3,
    y: V3,
    normal: V3,
}

/// Where the open sketch lies in the world.
fn sketch_frame(sketch: &str) -> Result<Frame, PluginError> {
    let s = run("sketch.inspect", json!({"sketch": sketch}))?;
    let w = &s["world_plane"];
    let (Some(origin), Some(x), Some(y)) = (vec3(&w["origin"]), vec3(&w["x_dir"]), vec3(&w["y_dir"])) else {
        return Err(failed("sketch.inspect", "the sketch has no plane"));
    };
    let (x, y) = (unit(x), unit(y));
    Ok(Frame { origin, x, y, normal: unit(cross(x, y)) })
}

struct FaceLine {
    curve: String,
    /// Its upper end: the face's top edge, where the first row is measured from.
    top_point: String,
    /// Where that end is.
    top: V3,
}

/// The line `sketch.intersect` made from the face: the one reaching highest, should a hole in
/// the face split it.
fn face_section(sketch: &str, cut: &Value, up: V3) -> Result<FaceLine, PluginError> {
    let made: Vec<String> =
        cut["created"]["curves"].as_array().into_iter().flatten().filter_map(|c| c.as_str().map(String::from)).collect();
    let s = run("sketch.inspect", json!({"sketch": sketch}))?;
    let world_of = |id: &str| -> Option<V3> {
        s["points"].as_array()?.iter().find(|p| p["id"].as_str() == Some(id)).and_then(|p| vec3(&p["world"]))
    };
    let mut best: Option<(f64, FaceLine)> = None;
    for c in s["curves"].as_array().into_iter().flatten() {
        let id = c["id"].as_str().unwrap_or_default();
        if !made.iter().any(|m| m == id) || c["type"] != "line" {
            continue;
        }
        for key in ["start", "end"] {
            let Some(pid) = c[key].as_str() else { continue };
            let Some(w) = world_of(pid) else { continue };
            let height = dot(w, up);
            if best.as_ref().map(|(h, _)| height > *h + 1e-9).unwrap_or(true) {
                best = Some((height, FaceLine { curve: id.to_string(), top_point: pid.to_string(), top: w }));
            }
        }
    }
    best.map(|(_, l)| l).ok_or_else(|| failed("sketch.intersect", "the sketch plane does not cut the face"))
}

/// The hooks whose stem does not lie on the picked face, as "column c, row r": checked at its
/// corners just inside it, the middles of its sides, and its centre.
fn backing_gaps(
    face: &Face,
    l: &fit::Layout,
    s: &HookSize,
    top: f64,
    origin: V3,
    right: V3,
    up: V3,
) -> Result<Vec<String>, PluginError> {
    let inset = 0.1;
    let (hw, hh) = (s.width / 2.0 - inset, s.height / 2.0 - inset);
    let mut pts: Vec<V3> = Vec::new();
    let mut which: Vec<(usize, usize)> = Vec::new();
    for (col, row) in l.hooks() {
        let (across, down) = fit::stem_centre(l, s, top, col, row);
        let c = add(add(origin, scale(right, across)), scale(up, -down));
        for da in [-hw, 0.0, hw] {
            for du in [-hh, 0.0, hh] {
                // Unrounded: on a slanted face rounding can put a point a hair off it.
                pts.push(add(add(c, scale(right, da)), scale(up, du)));
                which.push((col, row));
            }
        }
    }
    let on = on_face(face, &pts)?;
    let mut bad: Vec<String> = Vec::new();
    for (i, ok) in on.iter().enumerate() {
        if !ok {
            let (col, row) = which[i];
            let tag = format!("column {}, row {}", col + 1, row + 1);
            if !bad.contains(&tag) {
                bad.push(tag);
            }
        }
    }
    Ok(bad)
}

/// Whether each point lies on the picked face.
fn on_face(face: &Face, pts: &[V3]) -> Result<Vec<bool>, PluginError> {
    if pts.is_empty() {
        return Ok(Vec::new());
    }
    // The host takes at most 256 points a call.
    let mut out = Vec::with_capacity(pts.len());
    for chunk in pts.chunks(256) {
        let r = run("inspect.classify_points", json!({"body": face.body, "points": chunk}))?;
        let results = r["results"].as_array().cloned().unwrap_or_default();
        out.extend((0..chunk.len()).map(|i| {
            let res = results.get(i).cloned().unwrap_or(Value::Null);
            res["class"] == "on" && res["face"].as_str().map(|f| f == face.name).unwrap_or(true)
        }));
    }
    Ok(out)
}

/// The face's own top edge, column by column: where a stem's width first fits on the face, going
/// down from its highest point, with a stem's height of face below it.
struct Outline<'a> {
    face: &'a Face,
    right: V3,
    up: V3,
    umin: f64,
    umax: f64,
    /// Across the stem, from its centre line: its two sides, just inside, and the centre.
    across: [f64; 3],
    height: f64,
    known: Vec<(f64, Option<f64>)>,
}

impl<'a> Outline<'a> {
    fn new(face: &'a Face, right: V3, up: V3, umin: f64, umax: f64, s: &HookSize) -> Self {
        let hw = s.width / 2.0 - 0.1;
        Outline { face, right, up, umin, umax, across: [-hw, 0.0, hw], height: s.height, known: Vec::new() }
    }

    fn at(&self, a: f64, u: f64) -> V3 {
        let p = self.face.picked;
        add(add(p, scale(self.right, a - dot(p, self.right))), scale(self.up, u - dot(p, self.up)))
    }

    /// Whether a stem's width lies on the face at each (across, up).
    fn fits(&self, spots: &[(f64, f64)]) -> Result<Vec<bool>, PluginError> {
        let pts: Vec<V3> = spots.iter().flat_map(|&(a, u)| self.across.map(|d| self.at(a + d, u))).collect();
        let on = on_face(self.face, &pts)?;
        Ok(on.chunks(3).map(|c| c.iter().all(|&b| b)).collect())
    }

    /// The top edge over each column centre `a`, or None where no stem fits.
    fn tops(&mut self, columns: &[f64]) -> Result<Vec<Option<f64>>, PluginError> {
        let new: Vec<f64> =
            columns.iter().copied().filter(|a| !self.known.iter().any(|(k, _)| (k - a).abs() < 1e-9)).collect();
        if !new.is_empty() {
            let h = self.umax - self.umin;
            let step = (h / 100.0).clamp(0.5, self.height / 4.0);
            let n = (h / step).floor() as usize + 1;
            let us: Vec<f64> = (0..n).map(|k| self.umax - k as f64 * step).collect();
            let spots: Vec<(f64, f64)> = new.iter().flat_map(|&a| us.iter().map(move |&u| (a, u))).collect();
            let ok = self.fits(&spots)?;
            // Per column: the first run of fitting samples a stem high, and the bracket its top
            // lies in (last miss above, first fit).
            let need = (self.height / step).ceil() as usize;
            let mut brackets: Vec<Option<(f64, f64)>> = Vec::new();
            for (ci, _) in new.iter().enumerate() {
                let col = &ok[ci * n..(ci + 1) * n];
                let mut found = None;
                let mut k = 0;
                while k < n {
                    if col[k] {
                        let run = col[k..].iter().take_while(|&&b| b).count();
                        if run > need {
                            found = Some(if k == 0 { (us[0], us[0]) } else { (us[k - 1], us[k]) });
                            break;
                        }
                        k += run;
                    } else {
                        k += 1;
                    }
                }
                brackets.push(found);
            }
            // Close in on each top edge: halve the bracket a dozen times.
            for _ in 0..12 {
                let open: Vec<usize> =
                    (0..new.len()).filter(|&i| matches!(brackets[i], Some((hi, lo)) if hi - lo > 1e-4)).collect();
                if open.is_empty() {
                    break;
                }
                let spots: Vec<(f64, f64)> =
                    open.iter().map(|&i| { let (hi, lo) = brackets[i].unwrap(); (new[i], (hi + lo) / 2.0) }).collect();
                let ok = self.fits(&spots)?;
                for (j, &i) in open.iter().enumerate() {
                    let (hi, lo) = brackets[i].unwrap();
                    let m = (hi + lo) / 2.0;
                    brackets[i] = Some(if ok[j] { (hi, m) } else { (m, lo) });
                }
            }
            for (i, a) in new.iter().enumerate() {
                self.known.push((*a, brackets[i].map(|(_, lo)| lo)));
            }
        }
        Ok(columns
            .iter()
            .map(|a| self.known.iter().find(|(k, _)| (k - a).abs() < 1e-9).and_then(|(_, t)| *t))
            .collect())
    }
}

// ---------------------------------------------------------------------------------------------
// Parameters
// ---------------------------------------------------------------------------------------------

fn list_parameters() -> Result<Vec<(String, f64)>, PluginError> {
    let r = run("parameters.list", json!({"filter": "user"}))?;
    Ok(r["parameters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| Some((p["name"].as_str()?.to_string(), p["value"].as_f64().unwrap_or(f64::NAN))))
        .collect())
}

/// The sizes the design already has, else the defaults.
fn hook_size(existing: &[(String, f64)]) -> HookSize {
    let get = |name: &str, default: f64| {
        existing.iter().find(|(n, _)| n == name).map(|(_, v)| *v).unwrap_or(default)
    };
    let d = HookSize::DEFAULT;
    HookSize {
        pitch: get("skadis_pitch", d.pitch),
        width: get("skadis_width", d.width),
        height: get("skadis_height", d.height),
        board: get("skadis_board", d.board),
        tooth: get("skadis_tooth", d.tooth),
        drop: get("skadis_drop", d.drop),
        round: get("skadis_round", d.round),
    }
}

fn shared_parameters(s: &HookSize) -> Vec<(&'static str, String, &'static str)> {
    let mm = |v: f64| format!("{} mm", r2(v));
    vec![
        ("skadis_pitch", mm(s.pitch), "SKÅDIS slot spacing, across and down"),
        ("skadis_width", "5 mm - 2 * skadis_clearance".to_string(), "Hook width, across the 5 mm slot"),
        ("skadis_height", mm(s.height), "Height of the stem through the slot"),
        ("skadis_board", mm(s.board), "Board thickness: gap between the part and the tooth"),
        ("skadis_tooth", mm(s.tooth), "Thickness of the tooth behind the board"),
        ("skadis_drop", mm(s.drop), "How far the tooth hangs below the stem"),
        ("skadis_round", mm(s.round), "Rounding of the hook's outer corners"),
    ]
}

/// 1 for the design's first set of hooks, then 2, 3, ...
fn next_run(existing: &[(String, f64)]) -> usize {
    let has = |n: &str| existing.iter().any(|(e, _)| e == n);
    if !has("skadis_cols") {
        return 1;
    }
    (2..).find(|k| !has(&format!("skadis_cols_{k}"))).unwrap_or(2)
}

fn add_parameter(name: &str, expression: &str, comment: &str) -> Result<(), PluginError> {
    let mut args = json!({"name": name, "expression": expression, "comment": comment});
    if !expression.contains("mm") {
        args["unit"] = json!("");
    }
    run("parameters.add", args)?;
    Ok(())
}

fn count_param(params: &Value, field: &str, default: u64) -> Result<usize, PluginError> {
    let v = &params[field];
    let n = if v.is_null() {
        default
    } else if let Some(n) = v.as_u64() {
        n
    } else if let Some(s) = v.as_str() {
        if s == "fill" { 0 } else { s.parse().map_err(|e| invalid(field, e))? }
    } else {
        return Err(invalid(field, "a whole number"));
    };
    if n > 50 {
        return Err(invalid(field, "at most 50"));
    }
    Ok(n as usize)
}

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

fn run(command: &str, args: Value) -> Result<Value, PluginError> {
    let reply = commands::run(command, &args.to_string())?;
    serde_json::from_str(&reply).map_err(|e| invalid(command, e))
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
fn neg(a: V3) -> V3 {
    scale(a, -1.0)
}
fn unit(v: V3) -> V3 {
    scale(v, 1.0 / dot(v, v).sqrt())
}

fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}
fn r3v(x: f64) -> f64 {
    let r = (x * 1000.0).round() / 1000.0;
    if r == 0.0 { 0.0 } else { r }
}
fn r3(v: V3) -> V3 {
    [r3v(v[0]), r3v(v[1]), r3v(v[2])]
}
fn r6(v: V3) -> V3 {
    let f = |x: f64| {
        let r = (x * 1e6).round() / 1e6;
        if r == 0.0 { 0.0 } else { r }
    };
    [f(v[0]), f(v[1]), f(v[2])]
}
