//! Sizing the pin and its hole. Pure arithmetic, so it is unit-tested natively (`cargo test`).
//!
//! The pin is two cantilever snap hooks back to back. Each end is split by a slot into two
//! prongs; each prong carries a barb. Pushing the pin in bends each prong inward by the barb's
//! height `delta`; the strain at the prong's root is the usual cantilever estimate
//!
//!     strain = 1.5 * h * delta / l²
//!
//! with `h` the prong's thickness in the bending direction and `l` its length. Given the
//! material's allowed strain, that sets the shortest prong, and with it the pin's length.

use serde_json::{Value, json};

/// Standard pin diameters, largest first.
const DIAMETERS: [f64; 7] = [12.0, 10.0, 8.0, 6.0, 5.0, 4.0, 3.0];
/// Wall around the barb groove we aim for, and the least we accept (two 0.4 mm lines).
const WALL_GOOD: f64 = 1.2;
const WALL_MIN: f64 = 0.8;
/// Material left under the hole's floor.
const FLOOR_MIN: f64 = 0.8;
/// Extra depth below the pin's tip.
const TIP_GAP: f64 = 0.5;

#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    /// Nominal diameter.
    pub d: f64,
    /// Barb height above the hole's bore (how far each prong must bend).
    pub delta: f64,
    /// Half length: depth of each end in its hole.
    pub e: f64,
    /// Length of the barb's lead-in ramp.
    pub t_b: f64,
    /// Slot width.
    pub w: f64,
    /// Distance from the pin's middle to the slot's root.
    pub x_root: f64,
    /// Clearance the pin was sized with (the barb sits this far above the bore).
    pub c: f64,
    /// Allowed strain it was sized for.
    pub eps: f64,
}

impl Pin {
    /// Barb radius for a hole made with clearance `c`.
    pub fn rb(&self) -> f64 {
        // The barb is fixed on the pin: bore radius at the pin's own clearance plus delta.
        self.d / 2.0 + self.c + self.delta
    }
    /// Thickness across the flats.
    pub fn flat(&self) -> f64 {
        0.8 * self.d
    }
    /// Prong thickness in the bending direction.
    pub fn h(&self) -> f64 {
        self.d / 2.0 - self.w / 2.0
    }
    /// Root strain when the prongs bend in by `delta`.
    pub fn strain(&self) -> f64 {
        let l = self.e - self.x_root;
        1.5 * self.h() * self.delta / (l * l)
    }

    pub fn to_json(&self) -> Value {
        json!({"d": self.d, "delta": self.delta, "e": self.e, "t_b": self.t_b, "w": self.w,
               "x_root": self.x_root, "c": self.c, "eps": self.eps})
    }

    pub fn from_json(v: &Value) -> Option<Pin> {
        let f = |k: &str| v.get(k).and_then(Value::as_f64);
        Some(Pin {
            d: f("d")?,
            delta: f("delta")?,
            e: f("e")?,
            t_b: f("t_b")?,
            w: f("w")?,
            x_root: f("x_root")?,
            c: f("c")?,
            eps: f("eps")?,
        })
    }
}

/// A pin with the hole for it, at a given clearance.
#[derive(Clone, Debug)]
pub struct Sizing {
    pub pin: Pin,
    /// Clearance of this hole.
    pub clearance: f64,
    /// Wall left around the groove, when the face is round.
    pub wall: Option<f64>,
    pub notes: Vec<String>,
}

impl Sizing {
    pub fn bore_d(&self) -> f64 {
        self.pin.d + 2.0 * self.clearance
    }
    /// Groove radius: the barb plus clearance.
    pub fn groove_r(&self) -> f64 {
        self.pin.rb() + self.clearance
    }
    /// Depth where the groove reaches its full radius: just above the barb's back face.
    pub fn groove_top(&self) -> f64 {
        self.pin.e - self.pin.t_b - self.clearance
    }
    pub fn hole_depth(&self) -> f64 {
        self.pin.e + TIP_GAP
    }
    /// Material depth the hole needs.
    pub fn depth_needed(&self) -> f64 {
        self.hole_depth() + FLOOR_MIN
    }
}

/// The pin's shape for diameter `d`, barb `delta`, clearance `c` and allowed strain `eps`.
fn pin_for(d: f64, delta: f64, c: f64, eps: f64) -> Pin {
    let w = (2.0 * delta + 0.4).max(0.8);
    let h = d / 2.0 - w / 2.0;
    let t_b = (0.5 * d).max(1.5);
    let x_root = (0.25 * d).max(1.0);
    // Shortest prong for the strain, and long enough to carry the barb past the slot's root.
    let l = (1.5 * h * delta / eps).sqrt().max(t_b + w);
    let e = ((x_root + l) * 2.0).ceil() / 2.0; // up to the next 0.5 mm
    Pin { d, delta, e, t_b, w, x_root, c, eps }
}

fn fmt(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Size a pin and hole for a face of diameter `face_d` (None: not round) with `depth` of
/// material under it.
pub fn size(face_d: Option<f64>, depth: f64, c: f64, eps: f64, fixed_d: Option<f64>) -> Result<Sizing, String> {
    let candidates: Vec<f64> = match fixed_d {
        Some(d) => vec![d],
        None => DIAMETERS.to_vec(),
    };
    // First pass: a good wall. Second: the least wall that still prints.
    for (pass, wall_min) in [WALL_GOOD, WALL_MIN].into_iter().enumerate() {
        for &d in &candidates {
            if fixed_d.is_none() {
                if let Some(b) = face_d {
                    if d > 0.5 * b + 1e-9 {
                        continue;
                    }
                }
            }
            // Preferred barb ~8 % of d, smaller if the depth is short.
            let mut delta = (0.08 * d).clamp(0.3, 0.8);
            loop {
                let pin = pin_for(d, delta, c, eps);
                let s = Sizing { pin, clearance: c, wall: None, notes: vec![] };
                let wall = face_d.map(|b| b / 2.0 - s.groove_r());
                let wall_ok = wall.is_none_or(|w| w >= wall_min - 1e-9);
                if !wall_ok {
                    break; // smaller barbs barely help the wall: try the next diameter
                }
                if s.depth_needed() <= depth + 1e-9 {
                    let mut notes = Vec::new();
                    if pass == 1 {
                        notes.push(format!(
                            "thin wall: {} mm around the hole (1.2 mm or more is stronger); a larger boss would help",
                            fmt(wall.unwrap_or(0.0))
                        ));
                    }
                    if delta < (0.08 * d).clamp(0.3, 0.8) - 1e-9 {
                        notes.push(format!("shallow face: barb reduced to {} mm, so the pin holds less firmly", fmt(delta)));
                    }
                    return Ok(Sizing { wall, notes, ..s });
                }
                if delta <= 0.25 + 1e-9 {
                    break;
                }
                delta = (delta - 0.05).max(0.25);
            }
        }
    }
    // Nothing fits: say what the smallest option needs.
    let d = fixed_d.unwrap_or(3.0);
    let s = Sizing { pin: pin_for(d, 0.25, c, eps), clearance: c, wall: None, notes: vec![] };
    let need_b = 2.0 * (s.groove_r() + WALL_MIN);
    let mut why = Vec::new();
    if let Some(b) = face_d {
        if b < need_b - 1e-9 || (fixed_d.is_none() && d > 0.5 * b) {
            why.push(format!("a {} mm pin needs a face of at least {} mm across (this one is {} mm)", fmt(d), fmt(need_b.max(2.0 * d)), fmt(b)));
        }
    }
    if depth < s.depth_needed() {
        why.push(format!("a {} mm pin needs {} mm of material under the face (there is {} mm)", fmt(d), fmt(s.depth_needed()), fmt(depth)));
    }
    if why.is_empty() {
        why.push(format!("no pin fits this face ({} mm deep)", fmt(depth)));
    }
    Err(why.join("; "))
}

/// The hole for a pin made earlier, checked against this face.
pub fn check_hole_for(pin: &Pin, c: f64, face_d: Option<f64>, depth: f64) -> Result<Sizing, String> {
    let s = Sizing { pin: pin.clone(), clearance: c, wall: None, notes: vec![] };
    let wall = face_d.map(|b| b / 2.0 - s.groove_r());
    if let Some(w) = wall {
        if w < WALL_MIN - 1e-9 {
            return Err(format!(
                "the last pin ({} mm) needs a face of at least {} mm across here (this one is {} mm)",
                fmt(pin.d),
                fmt(2.0 * (s.groove_r() + WALL_MIN)),
                fmt(face_d.unwrap_or(0.0))
            ));
        }
    }
    if s.depth_needed() > depth + 1e-9 {
        return Err(format!(
            "the last pin ({} mm, {} mm long) needs {} mm of material under this face (there is {} mm)",
            fmt(pin.d),
            fmt(2.0 * pin.e),
            fmt(s.depth_needed()),
            fmt(depth)
        ));
    }
    let mut notes = Vec::new();
    if (c - pin.c).abs() > 1e-9 {
        notes.push(format!("the pin was sized with {} mm clearance and this hole uses {} mm", fmt(pin.c), fmt(c)));
    }
    if let Some(w) = wall {
        if w < WALL_GOOD - 1e-9 {
            notes.push(format!("thin wall: {} mm around the hole", fmt(w)));
        }
    }
    Ok(Sizing { wall, notes, ..s })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLA: f64 = 0.02;

    #[test]
    fn ten_mm_boss_gets_a_5mm_pin() {
        let s = size(Some(10.0), 17.0, 0.2, PLA, None).unwrap();
        assert_eq!(s.pin.d, 5.0);
        assert!((s.pin.delta - 0.4).abs() < 1e-9);
        assert_eq!(s.pin.e, 9.0);
        assert!(s.pin.strain() <= PLA + 1e-9);
        assert!(s.wall.unwrap() >= WALL_GOOD);
    }

    #[test]
    fn six_mm_boss_gets_a_3mm_pin_with_a_thin_wall_note() {
        let s = size(Some(6.0), 12.0, 0.2, PLA, None).unwrap();
        assert_eq!(s.pin.d, 3.0);
        assert_eq!(s.notes.len(), 1, "{:?}", s.notes);
    }

    #[test]
    fn every_size_keeps_the_strain_in_limits() {
        for b in [6.0, 8.0, 10.0, 15.0, 20.0, 30.0] {
            for c in [0.1, 0.2, 0.3] {
                let s = match size(Some(b), 100.0, c, PLA, None) {
                    Ok(s) => s,
                    // A 6 mm boss at 0.3 mm clearance leaves under 0.8 mm of wall: refused.
                    Err(e) if b == 6.0 && c > 0.25 => {
                        assert!(e.contains("needs a face"), "{e}");
                        continue;
                    }
                    Err(e) => panic!("B {b} c {c}: {e}"),
                };
                assert!(s.pin.strain() <= PLA + 1e-9, "B {b} c {c}: {}", s.pin.strain());
                assert!(s.groove_top() - (s.groove_r() - s.bore_d() / 2.0) > 0.2, "B {b} c {c}: groove clashes with chamfer");
            }
        }
    }

    #[test]
    fn shallow_face_shrinks_the_barb_or_refuses() {
        let s = size(Some(10.0), 9.0, 0.2, PLA, None).unwrap();
        assert!(s.depth_needed() <= 9.0);
        assert!(size(Some(10.0), 3.0, 0.2, PLA, None).is_err());
    }

    #[test]
    fn too_small_face_is_refused_with_what_it_needs() {
        let e = size(Some(4.0), 20.0, 0.2, PLA, None).unwrap_err();
        assert!(e.contains("needs a face"), "{e}");
    }

    #[test]
    fn second_hole_matches_the_pin() {
        let s = size(Some(10.0), 17.0, 0.2, PLA, None).unwrap();
        let pin = Pin::from_json(&s.pin.to_json()).unwrap();
        assert_eq!(pin, s.pin);
        let h = check_hole_for(&pin, 0.2, Some(10.0), 12.0).unwrap();
        assert_eq!(h.hole_depth(), s.hole_depth());
        assert!(check_hole_for(&pin, 0.2, Some(10.0), 5.0).is_err());
    }
}
