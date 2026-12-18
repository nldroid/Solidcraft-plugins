//! SVG Coaster: an importer that opens an SVG as a multi-colour coaster. shapes.rs reads the
//! drawing, design.rs builds the coaster, import.rs turns options into a design and a report;
//! this file is the plugin glue: read the file, write the design, check it in the app.

pub mod design;
pub mod import;
pub mod shapes;

#[cfg(target_arch = "wasm32")]
mod wasm_entry {
    wit_bindgen::generate!({
        path: "wit",
        world: "importer-plugin",
    });

    use crate::import;
    use craft::plugin::types::{FieldFailure, PluginError};
    use craft::plugin::{control, design, evaluate, source};
    use exports::craft::plugin::importer::Guest;
    use serde_json::{json, Value};

    struct SvgCoaster;

    impl Guest for SvgCoaster {
        fn import_file(_entry: String, file: source::FileInfo, options: String) -> Result<String, PluginError> {
            let options: Value = if options.trim().is_empty() { json!({}) } else {
                serde_json::from_str(&options).map_err(|e| invalid("options", e.to_string()))?
            };
            let settings = import::settings(&options).map_err(|(f, why)| invalid(&f, why))?;

            control::progress(0.05, "Reading the SVG");
            let mut data = Vec::with_capacity(file.size as usize);
            loop {
                if control::cancelled() {
                    return Err(PluginError::Cancelled);
                }
                let chunk = source::read("", data.len() as u64, 1 << 20)?;
                if chunk.is_empty() {
                    break;
                }
                data.extend_from_slice(&chunk);
            }

            control::progress(0.3, "Building the coaster");
            let mut c = import::convert(&data, &file.name, &settings).map_err(PluginError::Unsupported)?;

            // Open it in the app, apart from everything, and see that every feature builds.
            control::progress(0.6, "Checking the coaster");
            check(&c.design, &mut c.report);
            evaluate::reset();
            import::fit_report(&mut c.report);

            control::progress(0.9, "Opening the coaster");
            for chunk in c.design.chunks(1 << 20) {
                design::write(chunk)?;
            }
            Ok(c.report.to_string())
        }
    }

    /// Rebuilds the design in a private session; what fails goes into the report. A check that
    /// can't run says so, and the design still opens.
    fn check(doc: &[u8], report: &mut Value) {
        let staged = doc.chunks(1 << 20).try_for_each(|c| evaluate::stage(c));
        let inspect = staged.and_then(|_| evaluate::run("document.inspect", "{}"));
        let measure = evaluate::run("inspect.measure", r#"{"summary": true}"#);
        let (Ok(inspect), Ok(measure)) = (inspect, measure) else {
            report["details"]["check"] = json!("not checked: the app could not open the design to check it");
            return;
        };
        let inspect: Value = serde_json::from_str(&inspect).unwrap_or_default();
        let measure: Value = serde_json::from_str(&measure).unwrap_or_default();
        let failed: Vec<(String, String)> = inspect["timeline"]
            .as_array()
            .map(|t| t.iter().filter(|f| !f["error"].is_null()).map(|f| (f["name"].as_str().unwrap_or("?").to_string(), f["error"].as_str().unwrap_or("failed").to_string())).collect())
            .unwrap_or_default();
        if !failed.is_empty() {
            let n = failed.len();
            report["summary"] = json!(format!(
                "{} {n} feature{} did not build: see below.",
                report["summary"].as_str().unwrap_or(""),
                if n == 1 { "" } else { "s" }
            ));
            if let Some(items) = report["items"].as_array_mut() {
                for (name, error) in &failed {
                    items.push(json!({"severity": "degraded", "title": "A feature did not build", "subject": name, "message": format!("{name}: {error}"), "code": "feature"}));
                }
            }
        }
        report["details"]["check"] = json!({
            "features": inspect["timeline"].as_array().map(|t| t.len()).unwrap_or(0),
            "failed": failed.len(),
            "bodies": measure["body_count"],
            "volume_mm3": measure["total"]["volume_mm3"].as_f64().map(|v| (v * 10.0).round() / 10.0),
        });
    }

    fn invalid(field: &str, reason: impl ToString) -> PluginError {
        PluginError::InvalidInput(FieldFailure { field: field.into(), reason: reason.to_string() })
    }

    export!(SvgCoaster);
}
