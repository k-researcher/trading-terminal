//! Strict daily OHLC snapshot and its fill-to-candle linkage.
use crate::backtest::{Bar, Report, run_period};

pub const SYMBOL: &str = "DEMO-01";
const CSV: &str = include_str!("../data/synthetic-daily.csv");
const STEP: u64 = 86_400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candle<'a> {
    pub day: &'a str,
    pub time: u64,
    pub open: i64,
    pub high: i64,
    pub low: i64,
    pub close: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Marker {
    pub index: usize,
    pub price: i64,
    pub buy: bool,
}

pub struct History {
    pub candles: Vec<Candle<'static>>,
    pub split: usize,
    pub reference: Report,
    pub holdout: Report,
}

pub fn parse(csv: &str) -> Result<Vec<Candle<'_>>, String> {
    let mut lines = csv.lines();
    if lines.next() != Some("utc_day,unix_seconds,open_cents,high_cents,low_cents,close_cents") {
        return Err("Неверные колонки в CSV".into());
    }
    let mut out: Vec<Candle<'_>> = Vec::new();
    for (i, line) in lines.enumerate() {
        let row = i + 2;
        let err = || format!("Повреждённая свеча, строка {row}");
        let mut f = line.split(',');
        let day = f.next().ok_or_else(err)?;
        let time: u64 = f.next().ok_or_else(err)?.parse().map_err(|_| err())?;
        let mut price = || -> Result<i64, String> {
            let v: i64 = f.next().ok_or_else(err)?.parse().map_err(|_| err())?;
            if !(1..=10_000_000_000).contains(&v) {
                return Err(err());
            }
            Ok(v)
        };
        let (open, high, low, close) = (price()?, price()?, price()?, price()?);
        if f.next().is_some()
            || day.len() != 10
            || time % STEP != 0
            || !(low <= open.min(close) && high >= open.max(close))
        {
            return Err(err());
        }
        if let Some(prev) = out.last() {
            if prev.time.checked_add(STEP) != Some(time) || prev.day >= day {
                return Err(format!(
                    "Пропуск, дубликат или неверный порядок, строка {row}"
                ));
            }
        }
        out.push(Candle {
            day,
            time,
            open,
            high,
            low,
            close,
        });
    }
    if !(8..=300).contains(&out.len()) {
        return Err("Нужно от 8 до 300 дневных свечей".into());
    }
    Ok(out)
}

pub fn load_dense_snapshot() -> Result<Vec<Candle<'static>>, String> {
    parse(CSV)
}

pub fn load_snapshot() -> Result<Vec<Candle<'static>>, String> {
    // First 31 rows from the same fixture, excluding the header.
    let (end, _) = CSV
        .match_indices('\n')
        .nth(31)
        .ok_or("Для короткого сценария нужно 31 дневная свеча")?;
    parse(&CSV[..end])
}

impl History {
    pub fn run() -> Result<Self, String> {
        Ok(Self::simulate(load_snapshot()?))
    }

    pub fn run_dense() -> Result<Self, String> {
        Ok(Self::simulate(load_dense_snapshot()?))
    }

    fn simulate(candles: Vec<Candle<'static>>) -> Self {
        let split = candles.len() * 2 / 3;
        let bars: Vec<_> = candles.iter().map(|c| Bar(c.open, c.close)).collect();
        Self {
            candles,
            split,
            reference: run_period(&bars[..split], 1),
            holdout: run_period(&bars[split..], split + 1),
        }
    }

    pub fn trade(&self, index: Option<usize>) -> Option<&crate::backtest::Trade> {
        self.reference
            .trades
            .iter()
            .chain(&self.holdout.trades)
            .nth(index?)
    }

    pub fn markers(&self) -> impl Iterator<Item = Marker> + '_ {
        self.reference
            .trades
            .iter()
            .chain(&self.holdout.trades)
            .flat_map(|t| {
                [
                    Marker {
                        index: t.entry_bar - 1,
                        price: t.entry_cents,
                        buy: true,
                    },
                    Marker {
                        index: t.exit_bar - 1,
                        price: t.exit_cents,
                        buy: false,
                    },
                ]
            })
    }

    pub fn range(&self) -> (i64, i64) {
        let candle_lo = self.candles.iter().map(|c| c.low).min().unwrap_or(0);
        let candle_hi = self.candles.iter().map(|c| c.high).max().unwrap_or(1);
        self.markers().fold((candle_lo, candle_hi), |(lo, hi), m| {
            (lo.min(m.price), hi.max(m.price))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synthetic_snapshot_reproduces_and_markers_match_exact_fills() {
        let h = History::run().unwrap();
        let next = History::run().unwrap();
        assert_eq!((&h.reference, &h.holdout), (&next.reference, &next.holdout));
        assert_eq!(h.candles.len(), 31);
        assert_eq!(h.trade(Some(0)), h.reference.trades.first());
        assert_eq!(
            h.trade(Some(h.reference.trades.len())),
            h.holdout.trades.first()
        );
        assert!(h.trade(Some(999)).is_none());
        assert!(!h.reference.trades.is_empty() && !h.holdout.trades.is_empty());
        let fills: Vec<_> = h
            .reference
            .trades
            .iter()
            .chain(&h.holdout.trades)
            .flat_map(|t| [(t.entry_bar, t.entry_cents), (t.exit_bar, t.exit_cents)])
            .collect();
        assert_eq!(
            h.markers()
                .map(|m| (m.index + 1, m.price))
                .collect::<Vec<_>>(),
            fills
        );
        assert!(h.reference.trades.iter().all(|t| t.exit_bar <= h.split));
        assert!(h.holdout.trades.iter().all(|t| t.entry_bar > h.split));
    }

    #[test]
    fn rejects_gaps_duplicates_and_bad_ohlc() {
        let (head, data) = CSV.split_once('\n').unwrap();
        let rows: Vec<_> = data.lines().collect();
        for first in [rows[1], rows[2], "2025-01-01,1735689600,101,100,90,98"] {
            let broken = format!("{head}\n{first}\n{}", rows[1..].join("\n"));
            assert!(parse(&broken).is_err());
        }
    }
}

#[cfg(test)]
mod dense_tests {
    use super::*;
    use crate::chart_model::Viewport;

    #[test]
    fn dense_fixture_extends_short_slice_and_view_can_show_last_31() {
        let long = History::run_dense().unwrap();
        let old = load_snapshot().unwrap();
        assert_eq!(long.candles.len(), 90);
        assert_eq!(long.candles[..old.len()], old);
        assert_eq!(long.candles[89].day, "2025-03-31");
        let full = Viewport::full(long.candles.len());
        assert_eq!(full.zoom(31. / 90., 1.).visible(), 59..90);
        assert!(!long.reference.trades.is_empty());
        assert!(!long.holdout.trades.is_empty());
        let trades = long.reference.trades.iter().chain(&long.holdout.trades);
        assert!(trades.clone().any(|t| t.net_cents < 0));
        assert!(trades.clone().any(|t| t.net_cents > 0));
        let next = History::run_dense().unwrap();
        assert_eq!(
            (&long.reference, &long.holdout),
            (&next.reference, &next.holdout)
        );
    }
}
