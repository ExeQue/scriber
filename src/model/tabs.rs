//! Tabs (xTool Studio's "tab breaks"): short pieces of a cut line the laser leaves uncut, so a part
//! stays held in the sheet. An item keeps how its tabs are placed, not where: the places follow the
//! outline when it is edited. Each contour gets its own tabs, measured along it from its first vertex.

use super::geom::{Contour, Point, arc_params};
use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};

/// Below this a distance counts as zero (mm).
const EPS: f64 = 1e-6;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Tabs {
    /// Length of each tab (the piece left uncut) in mm.
    pub size: f64,
    #[serde(flatten)]
    pub place: TabPlace,
}

/// How the tabs are spread along each contour.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum TabPlace {
    /// `count` tabs, evenly spaced: at (i + ½) / count of the length (xTool's "TabNum").
    Count { count: u32 },
    /// A tab every `distance` mm, starting `distance` mm from the start (xTool's "TabDist").
    Distance { distance: f64 },
}

impl Default for Tabs {
    /// xTool Studio's defaults: 0.2 mm tabs, two per contour.
    fn default() -> Self {
        Tabs { size: 0.2, place: TabPlace::Count { count: 2 } }
    }
}

impl Tabs {
    /// What is wrong with these numbers, if anything.
    pub fn error(&self) -> Option<String> {
        if !(self.size > 0.0 && self.size.is_finite()) {
            return Some("tab size must be more than 0 mm".into());
        }
        match self.place {
            TabPlace::Count { count: 0 } => Some("tab count must be at least 1".into()),
            TabPlace::Distance { distance } if !(distance > 0.0 && distance.is_finite()) => Some("tab distance must be more than 0 mm".into()),
            _ => None,
        }
    }

    /// Distances along a contour of length `len` where the tabs' centres go.
    pub fn stations(&self, len: f64) -> Vec<f64> {
        if len <= EPS || self.error().is_some() {
            return Vec::new();
        }
        match self.place {
            TabPlace::Count { count } => (0..count).map(|i| (i as f64 + 0.5) / count as f64 * len).collect(),
            TabPlace::Distance { distance } => (1..).map(|k| k as f64 * distance).take_while(|s| *s < len - EPS).collect(),
        }
    }

    /// The tabs' centres on every contour, in order.
    pub fn points(&self, contours: &[Contour]) -> Vec<Point> {
        contours.iter().flat_map(|c| self.stations(c.length()).into_iter().filter_map(|s| point_at(c, s))).collect()
    }
}

/// The point `s` mm along the contour from its first vertex.
pub fn point_at(c: &Contour, mut s: f64) -> Option<Point> {
    let v = &c.vertices;
    let segs = if c.closed { v.len() } else { v.len().saturating_sub(1) };
    for i in 0..segs {
        let (a, b) = (v[i], v[(i + 1) % v.len()]);
        let (pa, pb) = ([a.x, a.y], [b.x, b.y]);
        let len = if a.bulge.abs() < 1e-12 {
            (pb[0] - pa[0]).hypot(pb[1] - pa[1])
        } else {
            let (_, r, _, sweep) = arc_params(pa, pb, a.bulge);
            r * sweep.abs()
        };
        if s <= len || i + 1 == segs {
            let t = if len > 0.0 { (s / len).clamp(0.0, 1.0) } else { 0.0 };
            if a.bulge.abs() < 1e-12 {
                return Some([pa[0] + (pb[0] - pa[0]) * t, pa[1] + (pb[1] - pa[1]) * t]);
            }
            let (centre, r, start, sweep) = arc_params(pa, pb, a.bulge);
            let ang = start + sweep * t;
            return Some([centre[0] + r * ang.cos(), centre[1] + r * ang.sin()]);
        }
        s -= len;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Point, b: Point) -> bool {
        (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
    }

    #[test]
    fn count_spreads_tabs_like_xtool() {
        // From an xTool Studio project: a 70 mm line with 2 tabs has them at 17.5 and 52.5 mm.
        let tabs = Tabs { size: 0.2, place: TabPlace::Count { count: 2 } };
        let p = tabs.points(&[Contour::line([200.0, 175.0], [200.0, 245.0])]);
        assert!(close(p[0], [200.0, 192.5]) && close(p[1], [200.0, 227.5]), "{p:?}");
        // On a circle: on the outline, opposite each other.
        let p = tabs.points(&[Contour::circle(220.0, 175.0, 3.0)]);
        assert_eq!(p.len(), 2);
        assert!(p.iter().all(|q| ((q[0] - 220.0).hypot(q[1] - 175.0) - 3.0).abs() < 1e-6), "{p:?}");
        assert!(close([(p[0][0] + p[1][0]) / 2.0, (p[0][1] + p[1][1]) / 2.0], [220.0, 175.0]), "{p:?}");
    }

    #[test]
    fn distance_puts_a_tab_every_n_mm() {
        // xTool: a 240 × 240 square with a tab every 20 mm has 47 (the start itself gets none).
        let tabs = Tabs { size: 0.2, place: TabPlace::Distance { distance: 20.0 } };
        let p = tabs.points(&[Contour::rect(0.0, 5.0, 240.0, 240.0, 0.0)]);
        assert_eq!(p.len(), 47);
        assert!(p.iter().all(|q| q[0].abs() < 1e-6 || (q[0] - 240.0).abs() < 1e-6 || (q[1] - 5.0).abs() < 1e-6 || (q[1] - 245.0).abs() < 1e-6));
        assert!(tabs.points(&[Contour::line([0.0, 0.0], [15.0, 0.0])]).is_empty());
    }

    #[test]
    fn json_names_the_mode() {
        let t: Tabs = serde_json::from_str(r#"{"size":0.3,"mode":"distance","distance":25}"#).unwrap();
        assert_eq!(t, Tabs { size: 0.3, place: TabPlace::Distance { distance: 25.0 } });
        assert_eq!(serde_json::to_string(&Tabs::default()).unwrap(), r#"{"size":0.2,"mode":"count","count":2}"#);
        assert!(Tabs { size: 0.0, ..Tabs::default() }.error().is_some());
    }
}
