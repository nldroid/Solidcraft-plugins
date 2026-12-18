//! From the SVG's bytes and the dialog's options to the design and the import report. No host
//! calls, so it is unit-tested; lib.rs reads the file, writes the design and checks it.

use crate::design::{self, Backing};
use crate::shapes;
use serde_json::{json, Value};

pub struct Settings {
    pub size: f64,
    pub backing: String,
    pub margin: f64,
    pub thickness: f64,
    pub colour_layer: f64,
    pub base_colour: Option<[u8; 3]>,
}

/// The options as the dialog sends them; a field it leaves out takes the schema's default.
pub fn settings(options: &Value) -> Result<Settings, (String, String)> {
    let num = |k: &str, d: f64| -> Result<f64, (String, String)> {
        match &options[k] {
            Value::Null => Ok(d),
            v => v.as_f64().filter(|x| x.is_finite()).ok_or((k.to_string(), "must be a number".to_string())),
        }
    };
    let s = Settings {
        size: num("size", 90.0)?,
        backing: options["backing"].as_str().unwrap_or("circle").to_string(),
        margin: num("margin", 4.0)?,
        thickness: num("thickness", 4.0)?,
        colour_layer: num("colour_layer", 1.0)?,
        base_colour: match options["base_colour"].as_str().map(str::trim) {
            None | Some("") => None,
            Some(t) => Some(parse_colour(t).ok_or(("base_colour".to_string(), "a colour as #rrggbb, or empty for automatic".to_string()))?),
        },
    };
    let bad = |k: &str, why: &str| Err((k.to_string(), why.to_string()));
    if !(10.0..=500.0).contains(&s.size) {
        return bad("size", "from 10 to 500 mm");
    }
    if !["circle", "square", "outline"].contains(&s.backing.as_str()) {
        return bad("backing", "circle, square or outline");
    }
    if s.backing != "outline" && !(0.0..s.size / 4.0).contains(&s.margin) {
        return bad("margin", "from 0 to a quarter of the size");
    }
    if !(0.6..=30.0).contains(&s.thickness) {
        return bad("thickness", "from 0.6 to 30 mm");
    }
    if !(0.2..s.thickness).contains(&s.colour_layer) {
        return bad("colour_layer", "from 0.2 mm to less than the thickness");
    }
    Ok(s)
}

fn parse_colour(t: &str) -> Option<[u8; 3]> {
    let h = t.strip_prefix('#').unwrap_or(t);
    let h: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_string() };
    if h.len() != 6 {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([b(0)?, b(2)?, b(4)?])
}

pub struct Converted {
    pub design: Vec<u8>,
    pub report: Value,
}

/// The coaster for the SVG in `data`, named after `file`.
pub fn convert(data: &[u8], file: &str, s: &Settings) -> Result<Converted, String> {
    let mut d = shapes::read(data)?;
    let backing = match s.backing.as_str() {
        "circle" => {
            d.fit_radius(s.size / 2.0 - s.margin);
            Backing::Circle(s.size)
        }
        "square" => {
            d.fit_longest(s.size - 2.0 * s.margin);
            Backing::Square(s.size, s.size * 0.1)
        }
        _ => {
            d.fit_longest(s.size);
            Backing::Outline
        }
    };
    let name = file.rsplit_once('.').map(|(n, _)| n).unwrap_or(file).to_string();
    let b = design::build(&d.shapes, &design::Options {
        name: format!("{name} coaster"),
        backing,
        thickness: s.thickness,
        colour_layer: s.colour_layer,
        base_colour: s.base_colour,
    });

    let mut items = Vec::new();
    let mut item = |sev: &str, title: &str, code: &str, message: String| {
        items.push(json!({"severity": sev, "title": title, "subject": file, "message": message, "code": code}));
    };
    let n = &d.notes;
    if n.texts > 0 {
        item("dropped", "Text left out", "text",
             format!("{} text element(s) left out: a plugin has no fonts. In Inkscape, select the text and use Path › Object to Path, save, and open the file again.", n.texts));
    }
    if n.strokes > 0 {
        item("dropped", "Outlines (strokes) left out", "stroke",
             format!("{} shape(s) have a stroke; only fills become coaster parts. In Inkscape, Path › Stroke to Path turns a stroke into a fill.", n.strokes));
    }
    if n.gradients > 0 {
        item("degraded", "Gradients printed in one colour", "gradient",
             format!("{} fill(s) are gradients or patterns; each became one colour (its first).", n.gradients));
    }
    if n.see_through > 0 {
        item("degraded", "See-through fills made solid", "opacity", format!("{} fill(s) were partly see-through; they are solid now.", n.see_through));
    }
    if n.images > 0 {
        item("dropped", "Pictures left out", "image", format!("{} embedded picture(s) left out: only vector shapes become parts.", n.images));
    }
    if n.hidden > 0 {
        item("info", "Hidden shapes left out", "hidden", format!("{} hidden shape(s) left out.", n.hidden));
    }
    if b.covered > 0 {
        item("info", "Shapes that never show left out", "covered",
             format!("{} shape(s) lie completely under later ones, so nothing of them shows.", b.covered));
    }

    let mut colours: Vec<String> = Vec::new();
    for (_, c) in &b.bodies {
        let h = design::hex(*c);
        if !colours.contains(&h) {
            colours.push(h);
        }
    }
    let summary = format!(
        "A {} mm coaster ({}), {} mm thick with a {} mm colour layer, in {} colour{}: {}.",
        num(s.size),
        match backing { Backing::Circle(_) => "round", Backing::Square(..) => "rounded square", Backing::Outline => "the drawing's own outline" },
        num(s.thickness),
        num(s.colour_layer),
        colours.len(),
        if colours.len() == 1 { "" } else { "s" },
        colours.join(", ")
    );
    let report = json!({
        "summary": summary,
        "items": items,
        "details": {
            "shapes": d.shapes.len(),
            "parts": b.bodies.len(),
            "base_colour": design::hex(b.base_colour),
            "colours": colours,
            "drawn_size": [num(d.drawn[0]), num(d.drawn[1])],
            "parameters": {"thickness": num(s.thickness), "colour_layer": num(s.colour_layer)},
        }
    });
    let design = serde_json::to_vec(&b.doc).map_err(|e| e.to_string())?;
    Ok(Converted { design, report })
}

/// Keep the report within what the app takes: at most 4096 items of printable text, a message
/// of at most 1024 characters, a subject of 256, a title of 120 and a code of 128, a summary of
/// 240. Errors from the app's own kernel can be longer, or span lines.
pub fn fit_report(report: &mut Value) {
    fn clean(v: &mut Value, max: usize) {
        let t: String = v.as_str().unwrap_or("").chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
        *v = json!(if t.chars().count() > max { t.chars().take(max - 1).collect::<String>() + "…" } else { t });
    }
    clean(&mut report["summary"], 240);
    if let Some(items) = report["items"].as_array_mut() {
        items.truncate(4096);
        for it in items {
            for (k, max) in [("message", 1024), ("subject", 256), ("title", 120), ("code", 128)] {
                clean(&mut it[k], max);
            }
        }
    }
}

fn num(x: f64) -> String {
    let s = format!("{:.2}", x);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_fits_the_app() {
        let mut r = json!({"summary": "s".repeat(300), "items": [
            {"severity": "degraded", "title": "t", "subject": "White 1 cut", "message": format!("line one\nline\ttwo {}", "x".repeat(2000)), "code": "feature"}
        ]});
        fit_report(&mut r);
        assert_eq!(r["summary"].as_str().unwrap().chars().count(), 240);
        let m = r["items"][0]["message"].as_str().unwrap();
        assert!(m.starts_with("line one line two x") && m.chars().count() == 1024 && !m.chars().any(|c| c.is_control()));
        assert_eq!(r["items"][0]["subject"], "White 1 cut");
    }

    #[test]
    fn defaults_and_refusals() {
        let s = settings(&json!({})).unwrap();
        assert_eq!((s.size, s.backing.as_str(), s.margin, s.thickness, s.colour_layer, s.base_colour), (90.0, "circle", 4.0, 4.0, 1.0, None));
        assert_eq!(settings(&json!({"base_colour": "#fff"})).unwrap().base_colour, Some([255, 255, 255]));
        assert_eq!(settings(&json!({"base_colour": "#2f5840"})).unwrap().base_colour, Some([0x2f, 0x58, 0x40]));
        for (o, field) in [
            (json!({"base_colour": "green"}), "base_colour"),
            (json!({"colour_layer": 4}), "colour_layer"),
            (json!({"size": 5}), "size"),
            (json!({"backing": "star"}), "backing"),
            (json!({"margin": 30}), "margin"),
            (json!({"thickness": "4"}), "thickness"),
        ] {
            assert_eq!(settings(&o).err().map(|e| e.0), Some(field.to_string()), "{o}");
        }
        // The margin doesn't matter for an outline.
        assert!(settings(&json!({"backing": "outline", "margin": 30})).is_ok());
    }

    #[test]
    fn report_says_what_was_left_out() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
            <rect width="100" height="100" fill="#0000ff"/><circle cx="50" cy="50" r="20" fill="#ffff00" stroke="black"/>
            <text x="10" y="90">Hi</text></svg>"##;
        let c = convert(svg, "logo.svg", &settings(&json!({"backing": "square"})).unwrap()).unwrap();
        let codes: Vec<&str> = c.report["items"].as_array().unwrap().iter().map(|i| i["code"].as_str().unwrap()).collect();
        assert_eq!(codes, ["text", "stroke"]);
        assert!(c.report["summary"].as_str().unwrap().starts_with("A 90 mm coaster (rounded square), 4 mm thick with a 1 mm colour layer, in 3 colours"));
        let doc: Value = serde_json::from_slice(&c.design).unwrap();
        assert_eq!(doc["name"], "logo coaster");
        assert_eq!(doc["format"], design::FORMAT);
    }
}
