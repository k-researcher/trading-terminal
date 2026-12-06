//! Renderer-independent chart input. No GPUI dependency or quote computation.
use crate::history::{Candle, History, Marker};

pub struct ChartData {
    pub candles: Vec<Candle<'static>>,
    pub markers: Vec<Marker>,
    pub split: usize,
    pub range: (i64, i64),
    pub selected_bars: Option<(usize, usize)>,
    pub selected_trade: Option<usize>,
}

impl ChartData {
    pub fn from_candles(candles: &[Candle<'static>]) -> Self {
        let range = candles.iter().fold((i64::MAX, i64::MIN), |(lo, hi), c| {
            (lo.min(c.low), hi.max(c.high))
        });
        Self {
            candles: candles.to_vec(),
            markers: vec![],
            split: candles.len(),
            range,
            selected_bars: None,
            selected_trade: None,
        }
    }

    pub fn from_history(history: &History, selected: Option<usize>) -> Self {
        Self {
            candles: history.candles.clone(),
            markers: history.markers().collect(),
            split: history.split,
            range: history.range(),
            selected_bars: history
                .trade(selected)
                .map(|t| (t.entry_bar - 1, t.exit_bar - 1)),
            selected_trade: selected.filter(|_| history.trade(selected).is_some()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selecting_a_trade_does_not_change_candles_prices_or_fills() {
        let h = History::run().unwrap();
        let overview = ChartData::from_history(&h, None);
        let detail = ChartData::from_history(&h, Some(0));
        let first = h.trade(Some(0)).unwrap();
        assert_eq!(overview.candles, detail.candles);
        assert_eq!(overview.markers, detail.markers);
        assert_eq!(overview.range, detail.range);
        assert_eq!(
            detail.selected_bars,
            Some((first.entry_bar - 1, first.exit_bar - 1))
        );
    }
}

/// Pointer in the painted plot, in normalized coordinates (top left = 0,0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CursorHit {
    pub x: f32,
    pub y: f32,
    pub index: usize,
    pub price_cents: i64,
}

impl CursorHit {
    pub fn from_pixels(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        count: usize,
        (lo, hi): (i64, i64),
    ) -> Option<Self> {
        if ![x, y, w, h].iter().all(|v| v.is_finite())
            || w <= 0.
            || h <= 0.
            || count == 0
            || lo > hi
            || x < 0.
            || y < 0.
            || x > w
            || y > h
        {
            return None;
        }
        let (x, y) = (x / w, y / h);
        let index = ((f64::from(x) * count as f64) as usize).min(count - 1);
        let price_cents = (hi as f64 + (lo as f64 - hi as f64) * f64::from(y)).round() as i64;
        Some(Self {
            x,
            y,
            index,
            price_cents,
        })
    }
}

#[cfg(test)]
mod cursor_tests {
    use super::*;
    #[test]
    fn maps_pointer_price_and_candle_independently() {
        let a = CursorHit::from_pixels(25., 25., 100., 100., 10, (1000, 2000)).unwrap();
        let b = CursorHit::from_pixels(25., 75., 100., 100., 10, (1000, 2000)).unwrap();
        assert_eq!((a.x, a.y, a.index, a.price_cents), (0.25, 0.25, 2, 1750));
        assert_eq!((b.index, b.price_cents), (2, 1250));
    }

    #[test]
    fn respects_all_edges_and_rejects_non_finite_coordinates() {
        let hit = |x, y| CursorHit::from_pixels(x, y, 100., 100., 10, (1000, 2000));
        assert_eq!(hit(0., 0.).unwrap().price_cents, 2000);
        let last = hit(100., 100.).unwrap();
        assert_eq!((last.index, last.price_cents), (9, 1000));
        assert!(hit(-1., 1.).is_none() && hit(1., 101.).is_none() && hit(f32::NAN, 1.).is_none());
    }
}

// Horizontal chart viewport in candle units. It never changes the backtest input.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    start: f64,
    span: f64,
    total: usize,
}

impl Viewport {
    const MIN_BARS: usize = 5;

    pub fn full(total: usize) -> Self {
        assert!(total > 0, "a viewport needs data");
        Self {
            start: 0.,
            span: total as f64,
            total,
        }
    }

    pub fn span(self) -> f64 {
        self.span
    }

    pub fn unit_at(self, normalized_x: f64) -> f64 {
        self.start + self.span * normalized_x.clamp(0., 1.)
    }

    pub fn x_of(self, unit: f64) -> f64 {
        (unit - self.start) / self.span
    }

    pub fn index_at(self, normalized_x: f64) -> usize {
        (self.unit_at(normalized_x).floor() as usize).min(self.visible().end - 1)
    }

    pub fn visible(self) -> std::ops::Range<usize> {
        self.start.floor() as usize..((self.start + self.span).ceil() as usize).min(self.total)
    }

    pub fn zoom(self, multiplier: f64, anchor_x: f64) -> Self {
        if !multiplier.is_finite() || multiplier <= 0. || !anchor_x.is_finite() {
            return self;
        }
        let anchor_x = anchor_x.clamp(0., 1.);
        let span = (self.span * multiplier)
            .clamp(Self::MIN_BARS.min(self.total) as f64, self.total as f64);
        if span == self.span {
            return self;
        }
        let start = (self.unit_at(anchor_x) - anchor_x * span).clamp(0., self.total as f64 - span);
        Self {
            start,
            span,
            ..self
        }
    }

    pub fn focus_pair(self, first: usize, last: usize) -> Self {
        let lo = first.min(last).min(self.total - 1);
        let hi = first.max(last).min(self.total - 1);
        let span = (hi - lo + 5).min(self.total) as f64;
        let start = (lo as f64 - 2.).clamp(0., self.total as f64 - span);
        Self {
            start,
            span,
            ..self
        }
    }

    pub fn pan(self, bars: f64) -> Self {
        if !bars.is_finite() {
            return self;
        }
        Self {
            start: (self.start + bars).clamp(0., self.total as f64 - self.span),
            ..self
        }
    }
}

impl ChartData {
    pub fn visible_prices(&self, view: Viewport) -> (i64, i64) {
        let rows = view.visible();
        let (mut lo, mut hi) = self.candles[rows.clone()]
            .iter()
            .fold((i64::MAX, i64::MIN), |(lo, hi), c| {
                (lo.min(c.low), hi.max(c.high))
            });
        for marker in self.markers.iter().filter(|m| rows.contains(&m.index)) {
            lo = lo.min(marker.price);
            hi = hi.max(marker.price);
        }
        let margin = ((hi - lo) / 20).max(1);
        (lo - margin, hi + margin)
    }
}

#[cfg(test)]
mod viewport_tests {
    use super::*;

    #[test]
    fn zoom_round_trip_preserves_position_under_cursor() {
        let whole = Viewport::full(31);
        let x = 0.37;
        let zoom = whole.zoom(0.51, x);
        assert!((zoom.unit_at(x) - whole.unit_at(x)).abs() < 1e-10);
        assert_eq!(zoom.index_at(x), whole.index_at(x));
        assert_eq!(zoom.zoom(1. / 0.51, x).visible(), whole.visible());
    }

    #[test]
    fn limits_zoom_and_pan_to_available_history() {
        let v = Viewport::full(31).zoom(0.0001, 0.9);
        assert_eq!(v.span(), 5.);
        assert_eq!(v.pan(-999.).visible(), 0..5);
        assert_eq!(v.pan(999.).visible(), 26..31);
        assert_eq!(v.pan(999.).index_at(1.), 30);
        assert_eq!(Viewport::full(3).zoom(0.1, 0.3).span(), 3.);
    }

    #[test]
    fn visible_prices_include_fills_without_modifying_results() {
        let history = History::run().unwrap();
        let report = (&history.reference, &history.holdout);
        let scene = ChartData::from_history(&history, None);
        let view = Viewport::full(scene.candles.len()).zoom(0.22, 0.5).pan(3.);
        let (lo, hi) = scene.visible_prices(view);
        for m in scene
            .markers
            .iter()
            .filter(|m| view.visible().contains(&m.index))
        {
            assert!((lo..=hi).contains(&m.price));
        }
        let rerun = History::run().unwrap();
        assert_eq!(report, (&rerun.reference, &rerun.holdout));
    }
}

/// Execution anchor within the plot. The candle centre is the finest time
/// resolution available in the daily fixture; the price is the actual fill.
pub fn execution_anchor(m: Marker, view: Viewport, (lo, hi): (i64, i64)) -> Option<(f32, f32)> {
    let x = view.x_of(m.index as f64 + 0.5);
    if !(0.0..=1.0).contains(&x) || !(lo..=hi).contains(&m.price) || lo == hi {
        return None;
    }
    Some((x as f32, ((hi - m.price) as f64 / (hi - lo) as f64) as f32))
}

/// Compare in points so zoom and high-DPI scaling do not shrink the hit area.
pub fn nearest_execution(
    anchors: impl Iterator<Item = (usize, (f32, f32), bool)>,
    pointer: (f32, f32),
    dimensions: (f32, f32),
    selected_trade: Option<usize>,
) -> Option<usize> {
    let (w, h) = dimensions;
    if w <= 0. || h <= 0. {
        return None;
    }
    anchors
        .filter_map(|(id, (x, y), buy)| {
            let dx = (x - pointer.0) * w;
            // Include the arrow shaft as well as the exact price point.
            let dy = (pointer.1 - y) * h;
            let extra = if buy {
                dy - dy.clamp(0., 13.)
            } else {
                dy - dy.clamp(-13., 0.)
            };
            let distance = dx * dx + extra * extra;
            (distance <= 11. * 11.).then_some((id, distance, selected_trade == Some(id / 2)))
        })
        .min_by(|a, b| {
            b.2.cmp(&a.2)
                .then_with(|| a.1.total_cmp(&b.1))
                .then_with(|| a.0.cmp(&b.0))
        })
        .map(|(id, _, _)| id)
}

#[cfg(test)]
mod execution_tests {
    use super::*;
    #[test]
    fn fill_is_projected_at_price_and_only_if_its_candle_center_is_visible() {
        let view = Viewport::full(20);
        let m = Marker {
            index: 3,
            price: 1800,
            buy: true,
        };
        assert_eq!(execution_anchor(m, view, (1000, 2000)), Some((0.175, 0.2)));
        assert_eq!(execution_anchor(m, view.zoom(0.25, 1.), (1000, 2000)), None);
        assert_eq!(execution_anchor(m, view, (1900, 2000)), None);
    }
    #[test]
    fn pointer_near_arrow_shaft_resolves_fill_without_crosshair_precision() {
        let a = [(0, (0.3, 0.4), true), (1, (0.3, 0.4), false)];
        let get = |p| nearest_execution(a.into_iter(), p, (400., 400.), None);
        assert_eq!(get((0.315, 0.443)), Some(0));
        assert_eq!(get((0.315, 0.357)), Some(1));
        assert_eq!(get((0.1, 0.4)), None);
    }
}
