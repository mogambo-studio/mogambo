//! Profile curves that sweep no analytic surface: splines and ellipses.
//!
//! Extrusion and revolution both sweep them as NURBS, from the curve as
//! Bézier spans in the sketch.

use mogambo_geometry::arc_weight;
use mogambo_math::scalar;

use crate::profile::Segment;

const TAU: f64 = 2.0 * scalar::PI;

/// A freeform profile curve in the sketch, in loop direction: Bézier spans
/// of one degree end to end, as control points and their weights.
#[derive(Debug, Clone)]
pub(crate) struct Free {
    pub(crate) degree: usize,
    pub(crate) spans: usize,
    pub(crate) points: Vec<[f64; 2]>,
    pub(crate) weights: Vec<f64>,
    /// When the curve is half an ellipse, the ellipse, so that its edge is
    /// kept as one.
    pub(crate) ellipse: Option<HalfEllipse>,
}

/// Half an ellipse in the sketch.
#[derive(Debug, Clone, Copy)]
pub(crate) struct HalfEllipse {
    pub(crate) centre: [f64; 2],
    pub(crate) major: f64,
    pub(crate) minor: f64,
    /// The angle of the larger radius from the X axis, in degrees.
    pub(crate) angle: f64,
    /// The angle round the ellipse the half starts at, in radians.
    pub(crate) from: f64,
    /// True if it runs anticlockwise.
    pub(crate) ccw: bool,
}

impl Free {
    /// The curve of a segment that sweeps no analytic surface.
    pub(crate) fn of(seg: &Segment) -> Option<Self> {
        match seg {
            Segment::Spline { pieces, .. } => {
                let mut points = vec![pieces[0][0]];
                for b in pieces {
                    points.extend([b[1], b[2], b[3]]);
                }
                Some(Self {
                    degree: 3,
                    spans: pieces.len(),
                    weights: vec![1.0; points.len()],
                    points,
                    ellipse: None,
                })
            }
            _ => None,
        }
    }

    /// The two halves of a curve that is a loop by itself, an ellipse or
    /// a closed spline, in loop direction from where it starts.
    pub(crate) fn halves(seg: &Segment) -> Option<[Self; 2]> {
        match seg {
            Segment::Spline {
                pieces,
                closed: true,
                ..
            } => {
                let half = pieces.len() / 2;
                let part = |pieces: &[mogambo_sketch::Bezier]| {
                    let mut points = vec![pieces[0][0]];
                    for b in pieces {
                        points.extend([b[1], b[2], b[3]]);
                    }
                    Self {
                        degree: 3,
                        spans: pieces.len(),
                        weights: vec![1.0; points.len()],
                        points,
                        ellipse: None,
                    }
                };
                Some([part(&pieces[..half]), part(&pieces[half..])])
            }
            Segment::Ellipse {
                center,
                major,
                minor,
                angle,
                ccw,
                ..
            } => {
                // A circle stretched, so with a circle's weights: two
                // quarter turns to a half.
                let (sin, cos) = scalar::sin_cos(scalar::deg_to_rad(*angle));
                let way = if *ccw { 1.0 } else { -1.0 };
                let on = |t: f64, scale: f64| {
                    let (s, c) = scalar::sin_cos(t);
                    let (x, y) = (major * c * scale, minor * s * way * scale);
                    [center[0] + x * cos - y * sin, center[1] + x * sin + y * cos]
                };
                let w = arc_weight(TAU / 4.0);
                let part = |from: f64| Self {
                    degree: 2,
                    spans: 2,
                    points: (0..5)
                        .map(|k| {
                            let t = from + TAU / 8.0 * k as f64;
                            on(t, if k % 2 == 1 { 1.0 / w } else { 1.0 })
                        })
                        .collect(),
                    weights: vec![1.0, w, 1.0, w, 1.0],
                    ellipse: Some(HalfEllipse {
                        centre: *center,
                        major: *major,
                        minor: *minor,
                        angle: *angle,
                        from,
                        ccw: *ccw,
                    }),
                };
                Some([part(0.0), part(TAU / 2.0)])
            }
            _ => None,
        }
    }

    /// A loop that is one ellipse or closed spline, as its two halves,
    /// each with the chord between its ends to stand for it in the loop:
    /// named after the curve, `c.1` and `c.2`, between points `c.a` and
    /// `c.b`. `None` for any other loop.
    pub(crate) fn stand_ins(segments: &[Segment]) -> Option<Vec<(Segment, Self)>> {
        let [whole] = segments else {
            return None;
        };
        let halves = Self::halves(whole)?;
        let id = whole.id();
        let ends = [halves[0].points[0], halves[1].points[0]];
        let chord = |k: usize| Segment::Line {
            id: format!("{id}.{}", k + 1),
            from: ends[k],
            to: ends[1 - k],
            from_point: format!("{id}.{}", ["a", "b"][k]),
            to_point: format!("{id}.{}", ["b", "a"][k]),
        };
        Some(vec![chord(0), chord(1)].into_iter().zip(halves).collect())
    }
}

impl HalfEllipse {
    /// The stretch of the whole ellipse the half covers, the ellipse
    /// running anticlockwise from its larger radius, and whether the half
    /// runs the same way: one that does not is the stretch from where it
    /// ends, backwards.
    pub(crate) fn stretch(&self) -> ([f64; 2], bool) {
        let half = TAU / 2.0;
        if self.ccw {
            ([self.from, self.from + half], true)
        } else {
            ([half - self.from, 2.0 * half - self.from], false)
        }
    }
}
