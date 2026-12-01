//! Where a dragged control lands, like shapes in a slide editor: near another control's row or
//! column it snaps onto it, and near the spacing two neighbors in a row (or column) already have
//! it takes the same spacing; guides show what it snapped to. With Ctrl it snaps to a grid
//! instead, with Alt it goes where it is dropped. Everything here is in picture units.

/// Grid step with Ctrl held: coordinates in device.gob become round numbers, and on a picture
/// shown at its usual height a step is 5 to 8 screen points.
pub const GRID: f32 = 10.0;
/// How near (screen points) a row, column or spacing has to come to catch the control.
pub const CATCH: f32 = 6.0;

/// How a drag snaps, from the modifier keys held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Onto other controls' rows, columns and spacings.
    Smart,
    /// Onto the grid (Ctrl).
    Grid,
    /// Not at all (Alt).
    Free,
}

impl Mode {
    pub fn from_keys(m: &eframe::egui::Modifiers) -> Self {
        if m.alt {
            Self::Free
        } else if m.command {
            Self::Grid
        } else {
            Self::Smart
        }
    }
}

/// A guide drawn while dragging.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Guide {
    /// The controls on one column or row: a line through them, `a` to `b`.
    Line { a: [f32; 2], b: [f32; 2] },
    /// One of the equal gaps of a row or column.
    Gap { a: [f32; 2], b: [f32; 2] },
}

/// Where `at` lands among `others` (the other controls' points) and what to show for it;
/// `catch` = how near counts, in picture units.
pub fn snap(at: [f32; 2], others: &[[f32; 2]], mode: Mode, catch: f32) -> ([f32; 2], Vec<Guide>) {
    match mode {
        Mode::Free => (at, Vec::new()),
        Mode::Grid => (at.map(|v| (v / GRID).round() * GRID), Vec::new()),
        Mode::Smart => {
            let (x, gx) = axis(at, others, 0, catch);
            let (y, gy) = axis([x, at[1]], others, 1, catch);
            let snapped = [x, y];
            // Gap guides stay on the row (column) of the controls they space, also when the
            // control snapped onto another one's row.
            let mut guides: Vec<Guide> = gx.into_iter().chain(gy).collect();
            guides.extend(line(snapped, others, 0));
            guides.extend(line(snapped, others, 1));
            (snapped, guides)
        }
    }
}

/// The nearest value along axis `k` (0 = x, 1 = y) within `catch`: another control's on the
/// same column/row, or one that repeats the gap of two neighbors on the row/column `at` is on
/// (beyond either end, or halfway between them); the gap guides of the latter, drawn on the
/// row/column of the two neighbors.
fn axis(at: [f32; 2], others: &[[f32; 2]], k: usize, catch: f32) -> (f32, Vec<Guide>) {
    let o = 1 - k;
    let v = at[k];
    let mut best: Option<(f32, f32, Vec<Guide>)> = None;
    let mut offer = |to: f32, guides: Vec<Guide>| {
        let d = (to - v).abs();
        if d <= catch && best.as_ref().is_none_or(|(bd, _, _)| d < *bd) {
            best = Some((d, to, guides));
        }
    };
    for p in others {
        offer(p[k], Vec::new());
    }
    // The others on the same line across this axis, in order along it.
    let mut line: Vec<[f32; 2]> = others
        .iter()
        .copied()
        .filter(|p| (p[o] - at[o]).abs() <= catch)
        .collect();
    line.sort_by(|a, b| a[k].total_cmp(&b[k]));
    line.dedup_by(|a, b| (a[k] - b[k]).abs() < 0.5);
    let point = |along: f32, across: f32| {
        let mut p = [0.0; 2];
        p[k] = along;
        p[o] = across;
        p
    };
    for pair in line.windows(2) {
        let (a, b) = (pair[0][k], pair[1][k]);
        let (ya, yb) = (pair[0][o], pair[1][o]);
        let gap = b - a;
        if gap < 1.0 {
            continue;
        }
        let pair_gap = Guide::Gap {
            a: point(a, ya),
            b: point(b, yb),
        };
        let first = line[0][k];
        let last = line[line.len() - 1][k];
        if (b - last).abs() < 0.5 {
            let to = b + gap;
            offer(
                to,
                vec![
                    pair_gap,
                    Guide::Gap {
                        a: point(b, yb),
                        b: point(to, yb),
                    },
                ],
            );
        }
        if (a - first).abs() < 0.5 {
            let to = a - gap;
            offer(
                to,
                vec![
                    Guide::Gap {
                        a: point(to, ya),
                        b: point(a, ya),
                    },
                    pair_gap,
                ],
            );
        }
        let mid = (a + b) / 2.0;
        offer(
            mid,
            vec![
                Guide::Gap {
                    a: point(a, ya),
                    b: point(mid, ya),
                },
                Guide::Gap {
                    a: point(mid, yb),
                    b: point(b, yb),
                },
            ],
        );
    }
    match best {
        Some((_, to, guides)) => (to, guides),
        None => (v, Vec::new()),
    }
}

/// The line through `at` and the others on its column (`k` = 0) or row (`k` = 1), when it is
/// on one.
fn line(at: [f32; 2], others: &[[f32; 2]], k: usize) -> Option<Guide> {
    let o = 1 - k;
    let on: Vec<f32> = others
        .iter()
        .filter(|p| (p[k] - at[k]).abs() < 0.5)
        .map(|p| p[o])
        .chain([at[o]])
        .collect();
    if on.len() < 2 {
        return None;
    }
    let lo = on.iter().copied().fold(f32::MAX, f32::min);
    let hi = on.iter().copied().fold(f32::MIN, f32::max);
    let mut a = at;
    let mut b = at;
    a[o] = lo;
    b[o] = hi;
    Some(Guide::Line { a, b })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_and_free() {
        let others = [[100.0, 100.0]];
        assert_eq!(snap([43.0, 57.0], &others, Mode::Grid, 5.0).0, [40.0, 60.0]);
        assert_eq!(snap([98.0, 57.0], &others, Mode::Free, 5.0).0, [98.0, 57.0]);
    }

    #[test]
    fn snaps_onto_a_column_and_a_row() {
        let others = [[100.0, 50.0], [300.0, 200.0]];
        let (at, guides) = snap([103.0, 197.0], &others, Mode::Smart, 5.0);
        assert_eq!(at, [100.0, 200.0]);
        assert!(guides.contains(&Guide::Line {
            a: [100.0, 50.0],
            b: [100.0, 200.0]
        }));
        assert!(guides.contains(&Guide::Line {
            a: [100.0, 200.0],
            b: [300.0, 200.0]
        }));
        // Too far from both: stays.
        assert_eq!(
            snap([120.0, 120.0], &others, Mode::Smart, 5.0).0,
            [120.0, 120.0]
        );
    }

    #[test]
    fn repeats_the_spacing_of_a_row() {
        let others = [[100.0, 50.0], [160.0, 50.0]];
        let (at, guides) = snap([218.0, 52.0], &others, Mode::Smart, 5.0);
        assert_eq!(at, [220.0, 50.0]);
        assert!(guides.contains(&Guide::Gap {
            a: [160.0, 50.0],
            b: [220.0, 50.0]
        }));
        // Before the first one, and halfway between them.
        assert_eq!(
            snap([41.0, 50.0], &others, Mode::Smart, 5.0).0,
            [40.0, 50.0]
        );
        assert_eq!(
            snap([128.0, 49.0], &others, Mode::Smart, 5.0).0,
            [130.0, 50.0]
        );
    }

    #[test]
    fn gap_guides_stay_on_the_spaced_row() {
        // The row at y 50 spaces x; y snaps onto the control at y 54.
        let others = [[100.0, 50.0], [160.0, 50.0], [40.0, 54.0]];
        let (at, guides) = snap([218.0, 53.0], &others, Mode::Smart, 5.0);
        assert_eq!(at, [220.0, 54.0]);
        assert!(guides.contains(&Guide::Gap {
            a: [160.0, 50.0],
            b: [220.0, 50.0]
        }));
        assert!(
            !guides
                .iter()
                .any(|g| matches!(g, Guide::Gap { a, .. } if a[1] == 54.0))
        );
    }

    #[test]
    fn repeats_the_spacing_of_a_column() {
        let others = [[70.0, 100.0], [70.0, 140.0]];
        let (at, _) = snap([72.0, 183.0], &others, Mode::Smart, 5.0);
        assert_eq!(at, [70.0, 180.0]);
    }
}
