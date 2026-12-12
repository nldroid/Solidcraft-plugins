//! Pure geometry for the hooks: no host calls, so it is unit tested with `cargo test`.

/// The hook's sizes, mm. They become the design's `skadis_*` parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HookSize {
    /// Grid spacing of the SKÅDIS slots, the same horizontally and vertically.
    pub pitch: f64,
    /// Across the slot (the slot is 5 mm wide).
    pub width: f64,
    /// Height of the stem that runs through the slot.
    pub height: f64,
    /// Board thickness: the gap between the part's face and the tooth.
    pub board: f64,
    /// Thickness of the tooth that hangs behind the board.
    pub tooth: f64,
    /// How far the tooth hangs below the stem.
    pub drop: f64,
    /// Rounding of the hook's outer corners, seen from the side.
    pub round: f64,
}

impl HookSize {
    pub const DEFAULT: HookSize =
        HookSize { pitch: 40.0, width: 4.8, height: 7.5, board: 5.0, tooth: 4.8, drop: 6.0, round: 1.5 };

    /// How far the hook sticks out of the face.
    pub fn reach(&self) -> f64 {
        self.board + self.tooth
    }

    #[cfg(test)]
    /// Area of the side profile, mm²: stem plus tooth, less the three rounded outer corners,
    /// plus the rounded inside corner.
    pub fn profile_area(&self) -> f64 {
        let corner = self.round * self.round * (1.0 - std::f64::consts::PI / 4.0);
        self.reach() * self.height + self.tooth * self.drop - 2.0 * corner
    }

    #[cfg(test)]
    /// Volume of the extruded profile, before its sides are rounded, mm³.
    pub fn volume(&self) -> f64 {
        self.profile_area() * self.width
    }

    /// The sizes that a hook cannot be built with, in words.
    pub fn check(&self) -> Result<(), String> {
        let positive = [
            ("skadis_pitch", self.pitch),
            ("skadis_width", self.width),
            ("skadis_height", self.height),
            ("skadis_board", self.board),
            ("skadis_tooth", self.tooth),
            ("skadis_drop", self.drop),
            ("skadis_round", self.round),
        ];
        for (name, v) in positive {
            if !(v > 0.0) {
                return Err(format!("{name} must be above 0 (it is {v})"));
            }
        }
        if self.round * 2.0 >= self.tooth || self.round * 2.0 >= self.width || self.round >= self.drop {
            return Err(format!(
                "skadis_round ({}) is too big for the tooth ({} thick, {} drop)",
                self.round, self.tooth, self.drop
            ));
        }
        if self.width >= self.pitch || self.height >= self.pitch {
            return Err("the hook is bigger than the grid spacing".into());
        }
        Ok(())
    }
}

/// How many items of size `first`, `pitch` apart, fit in `span`.
pub fn fit_count(span: f64, first: f64, pitch: f64) -> usize {
    if span + 1e-6 < first {
        return 0;
    }
    ((span - first) / pitch + 1e-6).floor() as usize + 1
}

/// What the face takes, measured in the face's own directions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceSpan {
    /// Across, along the face's horizontal.
    pub width: f64,
    /// Along the face's up direction.
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub cols: usize,
    pub rows: usize,
    pub cols_fit: usize,
    pub rows_fit: usize,
    /// Every other row sits half a pitch lower and half a pitch across, as the board's slots
    /// do: rows are then half a pitch apart, and the in-between rows have one hook fewer.
    pub staggered: bool,
}

impl Layout {
    /// Hooks in this row.
    pub fn row_cols(&self, row: usize) -> usize {
        if self.staggered && row % 2 == 1 { self.cols - 1 } else { self.cols }
    }

    /// Every hook, as (column, row).
    pub fn hooks(&self) -> Vec<(usize, usize)> {
        (0..self.rows).flat_map(|r| (0..self.row_cols(r)).map(move |c| (c, r))).collect()
    }
}

/// Pick the hook counts: 0 asks for as many as fit. Refuses counts the face cannot carry.
pub fn layout(
    face: FaceSpan,
    size: &HookSize,
    top: f64,
    cols: usize,
    rows: usize,
    staggered: bool,
) -> Result<Layout, String> {
    let down = if staggered { size.pitch / 2.0 } else { size.pitch };
    let cols_fit = fit_count(face.width, size.width, size.pitch);
    let rows_fit = if face.height > top { fit_count(face.height - top, size.height, down) } else { 0 };
    if cols_fit == 0 {
        return Err(format!(
            "the face is {:.1} mm wide: a hook needs {:.1} mm",
            face.width, size.width
        ));
    }
    if rows_fit == 0 {
        return Err(format!(
            "the face is {:.1} mm high: a hook {:.1} mm from the top needs {:.1} mm (lower `From top`?)",
            face.height,
            top,
            top + size.height
        ));
    }
    let c = if cols == 0 { cols_fit } else { cols };
    let r = if rows == 0 { rows_fit } else { rows };
    if staggered && c < 2 {
        return Err(format!(
            "staggered hooks need at least 2 columns: the in-between rows sit between them (the face has room for {cols_fit})"
        ));
    }
    if c > cols_fit {
        return Err(format!(
            "{c} columns do not fit: the face is {:.1} mm wide, room for {cols_fit} at {} mm spacing",
            face.width, size.pitch
        ));
    }
    if r > rows_fit {
        return Err(format!(
            "{r} rows do not fit: the face is {:.1} mm high, room for {rows_fit} at {} mm spacing, {} mm from the top",
            face.height, down, top
        ));
    }
    Ok(Layout { cols: c, rows: r, cols_fit, rows_fit, staggered })
}

/// Where hook (col, row)'s stem meets the face, in face coordinates: (across from the face's
/// centre line, down from the face's top) of the stem's centre.
pub fn stem_centre(l: &Layout, size: &HookSize, top: f64, col: usize, row: usize) -> (f64, f64) {
    let n = l.row_cols(row) as f64;
    let across = (col as f64 - (n - 1.0) / 2.0) * size.pitch;
    let step = if l.staggered { size.pitch / 2.0 } else { size.pitch };
    let down = top + row as f64 * step + size.height / 2.0;
    (across, down)
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: HookSize = HookSize::DEFAULT;

    #[test]
    fn counts() {
        assert_eq!(fit_count(4.8, 4.8, 40.0), 1);
        assert_eq!(fit_count(4.7, 4.8, 40.0), 0);
        assert_eq!(fit_count(44.8, 4.8, 40.0), 2);
        assert_eq!(fit_count(44.7, 4.8, 40.0), 1);
        assert_eq!(fit_count(130.0, 4.8, 40.0), 4);
    }

    #[test]
    fn fills_a_plate() {
        let l = layout(FaceSpan { width: 130.0, height: 90.0 }, &D, 5.0, 0, 0, false).unwrap();
        assert_eq!((l.cols, l.rows), (4, 2));
        let l = layout(FaceSpan { width: 130.0, height: 90.0 }, &D, 5.0, 2, 1, false).unwrap();
        assert_eq!((l.cols, l.rows, l.cols_fit, l.rows_fit), (2, 1, 4, 2));
    }

    #[test]
    fn refuses_too_many() {
        let e = layout(FaceSpan { width: 40.0, height: 40.0 }, &D, 5.0, 2, 1, false).unwrap_err();
        assert!(e.contains("2 columns do not fit"), "{e}");
        let e = layout(FaceSpan { width: 40.0, height: 40.0 }, &D, 5.0, 1, 2, false).unwrap_err();
        assert!(e.contains("2 rows do not fit"), "{e}");
        let e = layout(FaceSpan { width: 40.0, height: 10.0 }, &D, 5.0, 1, 1, false).unwrap_err();
        assert!(e.contains("needs 12.5 mm"), "{e}");
    }

    #[test]
    fn centred_columns() {
        let l = layout(FaceSpan { width: 130.0, height: 90.0 }, &D, 5.0, 0, 1, false).unwrap();
        assert_eq!(stem_centre(&l, &D, 5.0, 0, 0), (-60.0, 8.75));
        assert_eq!(stem_centre(&l, &D, 5.0, 3, 0), (60.0, 8.75));
    }

    #[test]
    fn staggered_rows() {
        // 130 x 90: 4 columns; rows 20 mm apart from 5 mm down: 5 - 12.5 ... 85 - 92.5 does
        // not fit, so 4 rows, the 2nd and 4th with 3 hooks between the others.
        let l = layout(FaceSpan { width: 130.0, height: 90.0 }, &D, 5.0, 0, 0, true).unwrap();
        assert_eq!((l.cols, l.rows), (4, 4));
        assert_eq!(l.hooks().len(), 4 + 3 + 4 + 3);
        assert_eq!(stem_centre(&l, &D, 5.0, 0, 1), (-40.0, 28.75));
        assert_eq!(stem_centre(&l, &D, 5.0, 2, 1), (40.0, 28.75));
        assert_eq!(stem_centre(&l, &D, 5.0, 0, 2), (-60.0, 48.75));
        let e = layout(FaceSpan { width: 40.0, height: 90.0 }, &D, 5.0, 0, 2, true).unwrap_err();
        assert!(e.contains("at least 2 columns"), "{e}");
    }

    #[test]
    fn volume_matches_the_model() {
        // Measured in SolidCraft: the extruded profile of a default hook adds 486.4046 mm³.
        assert!((D.volume() - 486.4046).abs() < 1e-3, "{}", D.volume());
    }

    #[test]
    fn size_checks() {
        assert!(D.check().is_ok());
        assert!(HookSize { round: 3.0, ..D }.check().is_err());
        assert!(HookSize { board: 0.0, ..D }.check().is_err());
    }
}
