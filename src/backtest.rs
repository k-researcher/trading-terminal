//! Deterministic demo. Prices and P&L are integer cents; no broker connection.

const FEE_BPS: i64 = 10;
const SLIP_BPS: i64 = 5;
const SERIES: [Bar; 16] = [
    Bar(10000, 10000),
    Bar(10000, 10200),
    Bar(10300, 10500),
    Bar(10400, 10300),
    Bar(10200, 10100),
    Bar(10100, 10300),
    Bar(10400, 10600),
    Bar(10600, 10700),
    Bar(11000, 11000),
    Bar(11000, 11100),
    Bar(11200, 11200),
    Bar(11100, 11000),
    Bar(10900, 10900),
    Bar(10900, 11100),
    Bar(11100, 11400),
    Bar(11400, 11600),
];

// In chronological order: (open, close). Entirely synthetic.
#[derive(Clone, Copy)]
pub(crate) struct Bar(pub(crate) i64, pub(crate) i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Buy,
    Sell,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Trade {
    pub entry_bar: usize,
    pub exit_bar: usize,
    pub entry_cents: i64,
    pub exit_cents: i64,
    pub net_cents: i64,
    pub end_of_period: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub trades: Vec<Trade>,
    pub net_cents: i64,
    pub fees_cents: i64,
    pub slippage_cents: i64,
    pub max_drawdown_cents: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Demo {
    pub reference: Report,
    pub holdout: Report,
}

pub fn run_demo() -> Demo {
    let (reference, holdout) = SERIES.split_at(8);
    Demo {
        reference: run_period(reference, 1),
        holdout: run_period(holdout, 9),
    }
}

fn charge(price: i64, bps: i64) -> i64 {
    // Round up to the cent so costs are never understated.
    (price * bps + 9_999) / 10_000
}

fn fill(quote: i64, side: Side, report: &mut Report) -> (i64, i64) {
    let slippage = charge(quote, SLIP_BPS);
    let price = match side {
        Side::Buy => quote + slippage,
        Side::Sell => quote - slippage,
    };
    let fee = charge(price, FEE_BPS);
    report.slippage_cents += slippage;
    report.fees_cents += fee;
    (price, fee)
}

pub(crate) fn run_period(bars: &[Bar], first_id: usize) -> Report {
    let mut report = Report::default();
    let mut pending = None;
    let mut entry = None;
    let mut equity_peak = 0;
    for (i, &Bar(open, close)) in bars.iter().enumerate() {
        let id = first_id + i;
        let last = i + 1 == bars.len();
        // Consume actions decided on the previous close, never on this bar.
        match pending.take() {
            Some(Side::Buy) if !last => {
                let (price, fee) = fill(open, Side::Buy, &mut report);
                entry = Some((id, price, fee));
            }
            Some(Side::Sell) => {
                if let Some(e) = entry.take() {
                    close_trade(e, id, open, false, &mut report);
                }
            }
            _ => {}
        }
        // A period is evaluated in isolation; close any remaining position.
        if last {
            if let Some(e) = entry.take() {
                close_trade(e, id, close, true, &mut report);
            }
        } else if i > 0 {
            let previous_close = bars[i - 1].1;
            pending = match (entry.is_some(), close.cmp(&previous_close)) {
                (false, std::cmp::Ordering::Greater) => Some(Side::Buy),
                (true, std::cmp::Ordering::Less) => Some(Side::Sell),
                _ => None,
            };
        }
        let equity = report.net_cents + entry.map_or(0, |(_, price, fee)| close - price - fee);
        equity_peak = equity_peak.max(equity);
        report.max_drawdown_cents = report.max_drawdown_cents.max(equity_peak - equity);
    }
    report
}

fn close_trade(
    (entry_bar, entry_cents, entry_fee): (usize, i64, i64),
    exit_bar: usize,
    quote: i64,
    end_of_period: bool,
    report: &mut Report,
) {
    let (exit_cents, exit_fee) = fill(quote, Side::Sell, report);
    let net_cents = exit_cents - entry_cents - entry_fee - exit_fee;
    report.net_cents += net_cents;
    report.trades.push(Trade {
        entry_bar,
        exit_bar,
        entry_cents,
        exit_cents,
        net_cents,
        end_of_period,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_open_and_costs_are_exact() {
        let r = run_demo().reference;
        let t = &r.trades[0];
        assert_eq!((t.entry_bar, t.exit_bar), (3, 5));
        assert_eq!(
            (t.entry_cents, t.exit_cents, t.net_cents),
            (10306, 10194, -134)
        );
        assert_eq!(r.net_cents, 132);
        assert_eq!(r.fees_cents, 44);
        assert_eq!(r.slippage_cents, 24);
        assert_eq!(r.max_drawdown_cents, 317);
    }

    #[test]
    fn holdout_starts_flat_and_demo_is_reproducible() {
        let demo = run_demo();
        assert_eq!(demo, run_demo());
        let h = demo.holdout;
        assert_eq!(h.trades.len(), 2);
        assert_eq!((h.trades[0].entry_bar, h.trades[0].exit_bar), (11, 13));
        assert_eq!((h.trades[1].entry_bar, h.trades[1].exit_bar), (15, 16));
        assert!(h.trades[1].end_of_period);
        assert_eq!(h.net_cents, 129);
    }

    #[test]
    fn no_trade_with_insufficient_bars() {
        assert!(run_period(&[], 1).trades.is_empty());
        assert!(
            run_period(&[Bar(1000, 1000), Bar(1000, 1200)], 1)
                .trades
                .is_empty()
        );
    }
}
