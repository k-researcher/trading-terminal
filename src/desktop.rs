mod chart;
mod theme;

use theme::{Palette, Theme};

use gpui::{
    App, Application, Bounds, Context, ScrollHandle, SharedString, Window, WindowBounds,
    WindowOptions, deferred, div, prelude::*, px, rgb, size,
};
use std::process::ExitCode;
use trading_terminal::{
    backtest::Report,
    chart_model::{ChartData, CursorHit, Viewport},
    history::{Candle, History, SYMBOL, load_dense_snapshot},
};

// Desktop scale based on Python Agent's system font and compact controls.
const UI_TEXT: f32 = 14.;
const COMPACT_TEXT: f32 = 13.;
const SECONDARY_TEXT: f32 = 12.;
const CONTROL_H: f32 = 30.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum CatalogMarket {
    Moex,
    Spb,
    #[default]
    Demo,
}

impl CatalogMarket {
    fn label(self) -> &'static str {
        match self {
            Self::Moex => "Мосбиржа",
            Self::Spb => "СПБ Биржа",
            Self::Demo => "Демо",
        }
    }
}

fn layout_pref() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(|home| {
        std::path::PathBuf::from(home)
            .join("Library/Application Support/TradingTerminal/instruments-panel")
    })
}

fn theme_pref() -> Option<std::path::PathBuf> {
    layout_pref().map(|p| p.with_file_name("theme"))
}

fn panel_open(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("hidden")
}

fn save_panel(show: bool) -> std::io::Result<()> {
    let Some(path) = layout_pref() else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension("tmp");
    std::fs::write(
        &temp,
        if show {
            "open
"
        } else {
            "hidden
"
        },
    )?;
    std::fs::rename(&temp, &path)
}

struct Terminal {
    sidebar: bool,
    theme: Theme,
    theme_menu: bool,
    market: CatalogMarket,
    market_menu: bool,
    prior_market: Option<CatalogMarket>,
    show_drawdown: bool,
    snapshot: Result<Vec<Candle<'static>>, String>,
    result: Option<Result<History, String>>,
    strategies: bool,
    details: bool,
    menu: bool,
    selected: Option<usize>,
    focused: bool,
    hover: Option<CursorHit>,
    execution_hover: Option<usize>,
    view: Option<Viewport>,
    prior_view: Option<Viewport>,
    journal_scroll: ScrollHandle,
}

impl Default for Terminal {
    fn default() -> Self {
        Self {
            sidebar: panel_open(
                layout_pref()
                    .and_then(|p| std::fs::read_to_string(p).ok())
                    .as_deref(),
            ),
            theme: theme_pref().as_deref().map(Theme::read).unwrap_or_default(),
            theme_menu: false,
            market: CatalogMarket::Demo,
            market_menu: false,
            prior_market: None,
            show_drawdown: false,
            snapshot: load_dense_snapshot(),
            result: None,
            strategies: false,
            details: false,
            menu: false,
            selected: None,
            focused: false,
            hover: None,
            execution_hover: None,
            view: None,
            prior_view: None,
            journal_scroll: ScrollHandle::new(),
        }
    }
}

impl Terminal {
    fn switch_to(&mut self, strategies: bool) {
        if self.focused && strategies {
            self.view = self.prior_view.take();
            if let Some(market) = self.prior_market.take() {
                self.market = market;
            }
            self.focused = false;
        }
        self.strategies = strategies;
        self.hover = None;
        self.execution_hover = None;
        self.menu = false;
        self.theme_menu = false;
        self.market_menu = false;
    }

    fn focus_trade(&mut self, index: usize, bounds: (usize, usize), count: usize) {
        self.prior_view = self.view;
        self.prior_market = Some(self.market);
        self.market = CatalogMarket::Demo;
        self.switch_to(false);
        self.selected = Some(index);
        self.view = Some(Viewport::full(count).focus_pair(bounds.0, bounds.1));
        self.focused = true;
    }

    fn chart_scene(&self) -> Option<ChartData> {
        let candles = self.snapshot.as_ref().ok()?;
        if let Some(trade) = self
            .focused
            .then(|| self.result.as_ref()?.as_ref().ok()?.trade(self.selected))
            .flatten()
        {
            let entry = trade.entry_bar - 1;
            let exit = trade.exit_bar - 1;
            let mut scene = ChartData::from_candles(candles);
            scene.selected_bars = Some((entry, exit));
            // In focused mode the two markers represent only this trade (pair zero).
            scene.selected_trade = Some(0);
            scene.markers = vec![
                trading_terminal::history::Marker {
                    index: entry,
                    price: trade.entry_cents,
                    buy: true,
                },
                trading_terminal::history::Marker {
                    index: exit,
                    price: trade.exit_cents,
                    buy: false,
                },
            ];
            Some(scene)
        } else {
            Some(ChartData::from_candles(candles))
        }
    }
}

fn date_for_ui(iso: &str, short: bool) -> String {
    let mut fields = iso.split('-');
    match (fields.next(), fields.next(), fields.next(), fields.next()) {
        (Some(year), Some(month), Some(day), None)
            if [year.len(), month.len(), day.len()] == [4, 2, 2]
                && [year, month, day]
                    .iter()
                    .all(|part| part.bytes().all(|b| b.is_ascii_digit())) =>
        {
            if short {
                format!("{day}.{month}")
            } else {
                format!("{day}.{month}.{year}")
            }
        }
        _ => iso.to_owned(),
    }
}

fn money(cents: i64) -> String {
    let n = cents.unsigned_abs();
    format!(
        "{}{}.{:02}",
        if cents < 0 { "-" } else { "" },
        n / 100,
        n % 100
    )
}

fn summary_row(
    label: &'static str,
    net: String,
    dd: String,
    trades: String,
    header: bool,
    p: Palette,
) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .py_1()
        .px_2()
        .gap_2()
        .border_b_1()
        .border_color(rgb(p.border))
        .text_color(rgb(if header { p.muted } else { p.ink }))
        .child(div().w(px(190.)).child(label))
        .child(div().flex_1().child(net))
        .child(div().flex_1().child(dd))
        .child(div().flex_1().child(trades))
}

fn summary(label: &'static str, report: &Report, p: Palette) -> gpui::Div {
    summary_row(
        label,
        format!("{} у. е.", money(report.net_cents)),
        format!("{} у. е.", money(report.max_drawdown_cents)),
        report.trades.len().to_string(),
        false,
        p,
    )
}

fn catalog(market: CatalogMarket, p: Palette) -> impl IntoElement {
    div()
        .w(px(214.))
        .flex_none()
        .p_2()
        .flex()
        .flex_col()
        .gap_2()
        .border_r_1()
        .border_color(rgb(p.border))
        .bg(rgb(p.surface))
        .child(
            div()
                .text_size(px(SECONDARY_TEXT))
                .text_color(rgb(p.muted))
                .child(if market == CatalogMarket::Demo {
                    "Инструменты · Все"
                } else {
                    "Инструменты через Т‑Инвестиции"
                }),
        )
        .when(market == CatalogMarket::Demo, |v| {
            v.child(div().px_2().py_1().bg(rgb(p.selected)).child(SYMBOL))
        })
        .when(market != CatalogMarket::Demo, |v| {
            v.child(
                div()
                    .text_size(px(SECONDARY_TEXT))
                    .text_color(rgb(p.muted))
                    .child("Источник не подключён"),
            )
        })
}

fn market_selector(
    current: CatalogMarket,
    expanded: bool,
    p: Palette,
    cx: &mut Context<Terminal>,
) -> impl IntoElement {
    div()
        .relative()
        .flex_none()
        .child(
            div()
                .id("market-selector")
                .cursor_pointer()
                .px_2()
                .py_1()
                .rounded_sm()
                .hover(move |s| s.bg(rgb(p.hover)))
                .text_color(rgb(p.ink))
                .child(format!("{}  ⌄", current.label()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.market_menu = !this.market_menu;
                    this.theme_menu = false;
                    this.menu = false;
                    cx.notify();
                })),
        )
        .when(expanded, |v| {
            v.child(
                deferred(
                    div()
                        .id("market-popover")
                        .absolute()
                        .top(px(29.))
                        .left_0()
                        .w(px(178.))
                        .occlude()
                        .p_1()
                        .rounded_md()
                        .bg(rgb(p.surface))
                        .border_1()
                        .border_color(rgb(p.border))
                        .children(
                            [
                                ("moex", CatalogMarket::Moex),
                                ("spb", CatalogMarket::Spb),
                                ("demo", CatalogMarket::Demo),
                            ]
                            .map(|(id, venue)| {
                                div()
                                    .id(id)
                                    .cursor_pointer()
                                    .px_2()
                                    .py_1()
                                    .rounded_sm()
                                    .hover(move |s| s.bg(rgb(p.hover)))
                                    .bg(rgb(if current == venue {
                                        p.selected
                                    } else {
                                        p.surface
                                    }))
                                    .child(format!(
                                        "{}{}",
                                        if current == venue { "✓  " } else { "     " },
                                        venue.label()
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.focused {
                                            this.switch_to(true);
                                            this.switch_to(false);
                                        }
                                        this.market = venue;
                                        this.hover = None;
                                        this.execution_hover = None;
                                        this.menu = false;
                                        this.market_menu = false;
                                        cx.notify();
                                    }))
                            }),
                        ),
                )
                .with_priority(2),
            )
        })
}

fn journal(
    h: &History,
    selected: Option<usize>,
    p: Palette,
    cx: &mut Context<Terminal>,
) -> impl IntoElement {
    let rows = h
        .reference
        .trades
        .iter()
        .map(|t| ("Основной", t))
        .chain(h.holdout.trades.iter().map(|t| ("Проверочный", t)));
    let count = h.candles.len();
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_color(rgb(p.muted)).child("Журнал сделок"))
        .children(rows.enumerate().map(|(i, (period, trade))| {
            let (entry, exit) = (trade.entry_bar - 1, trade.exit_bar - 1);
            div()
                .id(SharedString::from(format!("trade-{i}")))
                .cursor_pointer()
                .p_2()
                .flex()
                .gap_3()
                .bg(rgb(if selected == Some(i) {
                    p.selected
                } else {
                    p.surface
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.focus_trade(i, (entry, exit), count);
                    cx.notify();
                }))
                .child(
                    div()
                        .w(px(102.))
                        .text_color(rgb(p.muted))
                        .child(format!("#{} {period}", i + 1)),
                )
                .child(div().flex_1().child(format!(
                    "Покупка {} @ {}",
                    date_for_ui(h.candles[entry].day, false),
                    money(trade.entry_cents)
                )))
                .child(div().flex_1().child(format!(
                    "Продажа {} @ {}",
                    date_for_ui(h.candles[exit].day, false),
                    money(trade.exit_cents)
                )))
                .child(
                    div()
                        .w(px(110.))
                        .text_color(rgb(if trade.net_cents < 0 {
                            p.negative
                        } else {
                            p.positive
                        }))
                        .child(format!("{} у. е. ↗", money(trade.net_cents))),
                )
        }))
}

fn theme_selector(
    current: Theme,
    expanded: bool,
    p: Palette,
    cx: &mut Context<Terminal>,
) -> impl IntoElement {
    div()
        .relative()
        .flex_none()
        .child(
            div()
                .id("theme-picker")
                .cursor_pointer()
                .px_2()
                .py_1()
                .rounded_sm()
                .text_size(px(SECONDARY_TEXT))
                .text_color(rgb(p.ink))
                .hover(move |v| v.bg(rgb(p.hover)))
                .child(format!("Тема: {}  ⌄", current.label()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.theme_menu = !this.theme_menu;
                    this.market_menu = false;
                    this.menu = false;
                    cx.notify();
                })),
        )
        .when(expanded, |v| {
            v.child(
                deferred(
                    div()
                        .id("theme-popover")
                        .absolute()
                        .right_0()
                        .top(px(29.))
                        .w(px(148.))
                        .occlude()
                        .rounded_md()
                        .p_1()
                        .border_1()
                        .border_color(rgb(p.border))
                        .bg(rgb(p.surface))
                        .children(Theme::ALL.map(|theme| {
                            div()
                                .id(theme.key())
                                .cursor_pointer()
                                .px_2()
                                .py_1()
                                .rounded_sm()
                                .bg(rgb(if theme == current {
                                    p.selected
                                } else {
                                    p.surface
                                }))
                                .hover(move |v| v.bg(rgb(p.hover)))
                                .child(format!(
                                    "{}{}",
                                    if theme == current { "✓  " } else { "    " },
                                    theme.label()
                                ))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.theme = theme;
                                    this.theme_menu = false;
                                    if let Some(path) = theme_pref() {
                                        if let Err(err) = theme.save(&path) {
                                            eprintln!("Could not save theme preference: {err}");
                                        }
                                    }
                                    cx.notify();
                                }))
                        })),
                )
                .with_priority(3),
            )
        })
}

impl Render for Terminal {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.theme.palette();
        let tabs = div()
            .flex_none()
            .flex()
            .gap_2()
            .border_b_1()
            .border_color(rgb(p.border))
            .children(
                [
                    ("graph", "График", false),
                    ("strategies", "Стратегии", true),
                ]
                .map(|(id, label, target)| {
                    div()
                        .id(id)
                        .cursor_pointer()
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(if self.strategies == target {
                            p.selected
                        } else {
                            p.canvas
                        }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.switch_to(target);
                            cx.notify();
                        }))
                        .child(label)
                }),
            )
            .child(div().flex_1())
            .child(
                div()
                    .py_1()
                    .text_color(rgb(p.muted))
                    .text_size(px(SECONDARY_TEXT))
                    .child("Локальная симуляция · без ордеров"),
            )
            .child(theme_selector(self.theme, self.theme_menu, p, cx));
        let mut screen = div()
            .id("root")
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgb(p.canvas))
            .text_color(rgb(p.ink))
            .font_family(".SystemUIFont")
            .text_size(px(UI_TEXT))
            .line_height(px(20.))
            .child(tabs);
        if self.strategies {
            screen = screen.child(div().id("strategy-content").track_scroll(&self.journal_scroll)
                .flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap_2()
                .child(div().flex().items_center().gap_3()
                    .child(div().flex_1().child(format!("Импульс · {SYMBOL} · 1Д · синтетические данные")))
                    .child(div().id("run").cursor_pointer().h(px(CONTROL_H)).flex().items_center().px_3().text_size(px(COMPACT_TEXT)).rounded_md().bg(rgb(p.action))
                        .on_click(cx.listener(|this, _, _, cx| {this.result = Some(History::run_dense()); this.selected = None; cx.notify();}))
                        .child("Запустить бэктест")))
                .children(self.result.as_ref().and_then(|r| r.as_ref().err()).map(|e| div().text_color(rgb(p.negative)).child(e.clone())))
                .children(self.result.as_ref().and_then(|r| r.as_ref().ok()).map(|h| {
                    div().flex().flex_col().gap_2()
                        .child(summary_row("Период","Чистый результат".into(),"Макс. просадка".into(),"Сделки".into(),true,p)
                            .child(div().id("drawdown-info").cursor_pointer().px_2().text_color(rgb(p.accent))
                                .child("ⓘ").on_click(cx.listener(|this, _, _, cx| { this.show_drawdown = !this.show_drawdown; cx.notify();}))))
                        .when(self.show_drawdown, |v| v.child(div().text_size(px(SECONDARY_TEXT))
                            .text_color(rgb(p.muted)).child("Макс. просадка: самое большое падение общего результата от пика, по закрытиям свечей.")))
                        .child(summary("Основной",&h.reference,p)).child(summary("Проверочный",&h.holdout,p))
                        .child(div().id("method").cursor_pointer().text_color(rgb(p.accent))
                            .on_click(cx.listener(|this, _, _, cx| {this.details = !this.details;cx.notify();}))
                            .child(if self.details {"Скрыть расчёт"} else {"Детали прогона"}))
                        .when(self.details, |v| v.child(div().p_2().bg(rgb(p.surface))
                            .child("Комиссия 0,10%, проскальзывание 0,05% на исполнение.")))
                        .child(journal(h,self.selected,p,cx))
                })));
        } else {
            let mut main = div().min_w_0().min_h_0().flex_1().flex().flex_col().gap_2();
            main = main
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap_2()
                        .pb_1()
                        .border_b_1()
                        .border_color(rgb(p.border))
                        .child(
                            div()
                                .id("toggle-catalog")
                                .cursor_pointer()
                                .px_2()
                                .py_1()
                                .rounded_sm()
                                .hover(move |s| s.bg(rgb(p.hover)))
                                .text_size(px(COMPACT_TEXT))
                                .text_color(rgb(p.muted))
                                .child(if self.sidebar {
                                    "◧  Скрыть список"
                                } else {
                                    "◧  Инструменты"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.sidebar = !this.sidebar;
                                    this.hover = None;
                                    this.execution_hover = None;
                                    this.market_menu = false;
                                    if let Err(e) = save_panel(this.sidebar) {
                                        eprintln!("Could not save layout preference: {e}");
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(div().w(px(1.)).h(px(18.)).bg(rgb(p.border)))
                        .child(market_selector(self.market, self.market_menu, p, cx))
                        .when(self.market == CatalogMarket::Demo, |v| {
                            v.child(
                                div()
                                    .text_color(rgb(p.ink))
                                    .child(format!("{SYMBOL} · 1Д · синтетические данные")),
                            )
                        })
                        .child(div().flex_1())
                        .child(
                            div()
                                .id("graph-menu")
                                .cursor_pointer()
                                .px_2()
                                .py_1()
                                .rounded_sm()
                                .hover(move |s| s.bg(rgb(p.hover)))
                                .text_color(rgb(p.muted))
                                .child("⋯")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.menu = !this.menu;
                                    this.theme_menu = false;
                                    this.market_menu = false;
                                    cx.notify();
                                })),
                        ),
                )
                .when(self.menu && self.market == CatalogMarket::Demo, |v| {
                    v.child(
                        div().flex().gap_2().children(
                            [
                                ("last31", "Последняя 31 свеча"),
                                ("all90", "Весь период · 90 свечей"),
                            ]
                            .map(|(id, label)| {
                                div()
                                    .id(id)
                                    .cursor_pointer()
                                    .p_2()
                                    .bg(rgb(p.surface))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.view = if id == "last31" {
                                            this.snapshot.as_ref().ok().map(|rows| {
                                                let n = rows.len();
                                                Viewport::full(n).zoom(31. / n as f64, 1.)
                                            })
                                        } else {
                                            None
                                        };
                                        this.hover = None;
                                        this.execution_hover = None;
                                        this.menu = false;
                                        cx.notify();
                                    }))
                                    .child(label)
                            }),
                        ),
                    )
                });
            if self.market != CatalogMarket::Demo {
                main = main.child(
                    div()
                        .p_3()
                        .text_color(rgb(p.muted))
                        .child("Нет подключённых данных для этой биржи."),
                );
            } else if let Some(scene) = self.chart_scene() {
                let count = scene.candles.len();
                let view = self.view.unwrap_or_else(|| Viewport::full(count));
                let c = self.snapshot.as_ref().expect("validated chart snapshot");
                let visible = view.visible();
                let quote = self
                    .hover
                    .and_then(|hit| c.get(hit.index))
                    .map(|c| {
                        format!(
                            "{} · О {}   МАКС {}   МИН {}   З {}",
                            date_for_ui(c.day, false),
                            money(c.open),
                            money(c.high),
                            money(c.low),
                            money(c.close)
                        )
                    })
                    .unwrap_or_else(|| {
                        format!(
                            "{} → {}",
                            date_for_ui(c[visible.start].day, false),
                            date_for_ui(c[visible.end - 1].day, false)
                        )
                    });
                let axis = [0., 0.25, 0.5, 0.75, 1.].map(|x| c[view.index_at(x)].day);
                let trade = if self.focused {
                    self.result
                        .as_ref()
                        .and_then(|r| r.as_ref().ok())
                        .and_then(|h| h.trade(self.selected))
                } else {
                    None
                };
                main = main.child(div().flex_none().flex().items_center().justify_between().h(px(27.)).text_color(rgb(p.muted))
                    .text_size(px(SECONDARY_TEXT)).child(quote).when(self.focused, |v| v.child(div().id("back-results").cursor_pointer()
                        .px_2().py_1().rounded_md().bg(rgb(p.selected)).child("← Назад к результатам")
                        .on_click(cx.listener(|this, _, _, cx| {this.switch_to(true);cx.notify();})))))
                    .child(chart::chart(scene, self.hover, view, self.execution_hover, p, cx))
                    .child(div().flex_none().flex().justify_between().mr(px(82.)).text_color(rgb(p.muted))
                        .children(axis.map(|d| div().child(date_for_ui(d, true)))))
                    .children(trade.map(|t| div().flex_none().text_color(rgb(p.ink)).p_2().bg(rgb(p.surface)).child(format!(
                        "Покупка {} @ {}   →   Продажа {} @ {}   ·   Чистый результат {} у. е.",
                        date_for_ui(c[t.entry_bar-1].day,false),money(t.entry_cents),date_for_ui(c[t.exit_bar-1].day,false),money(t.exit_cents),money(t.net_cents)))));
            } else if let Err(error) = &self.snapshot {
                main = main.child(error.clone());
            }
            screen = screen.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap_3()
                    .when(self.sidebar, |v| v.child(catalog(self.market, p)))
                    .child(main),
            );
        }
        screen
    }
}

pub fn run() -> ExitCode {
    let startup_failed = std::rc::Rc::new(std::cell::Cell::new(false));
    let failed = startup_failed.clone();
    Application::new().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1100.), px(650.)), cx);
        match cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(680.), px(460.))),
                ..Default::default()
            },
            |_, cx| cx.new(|_| Terminal::default()),
        ) {
            Ok(_) => cx.activate(true),
            Err(err) => {
                eprintln!("Could not open terminal window: {err}");
                failed.set(true);
                cx.quit();
            }
        }
    });
    if startup_failed.get() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_labels_use_day_month_year() {
        assert_eq!(date_for_ui("2025-02-09", false), "09.02.2025");
        assert_eq!(date_for_ui("2025-02-09", true), "09.02");
        assert_eq!(date_for_ui("unknown", false), "unknown");
    }

    #[test]
    fn catalog_default_and_saved_collapse() {
        assert!(panel_open(None));
        assert!(panel_open(Some("open")));
        assert!(!panel_open(Some("hidden\n")));
    }

    #[test]
    fn restores_chart_and_keeps_report_on_return() {
        let mut view = Terminal::default();
        assert!(view.chart_scene().unwrap().markers.is_empty());
        view.result = Some(History::run_dense());
        view.switch_to(true);
        let original = Viewport::full(90).zoom(0.7, 0.24);
        view.view = Some(original);
        let history = view.result.as_ref().unwrap().as_ref().unwrap();
        let first = history.trade(Some(0)).unwrap();
        let bounds = (first.entry_bar - 1, first.exit_bar - 1);
        view.focus_trade(0, bounds, 90);
        assert!(!view.strategies);
        assert!(view.view.unwrap().visible().contains(&bounds.0));
        assert!(view.view.unwrap().visible().contains(&bounds.1));
        let scene = view.chart_scene().unwrap();
        assert_eq!(scene.markers.len(), 2);
        assert_eq!(scene.selected_trade, Some(0));
        view.switch_to(true);
        assert!(view.strategies);
        assert_eq!(view.selected, Some(0));
        assert_eq!(view.view, Some(original));
        assert_eq!(
            view.result.unwrap().unwrap().reference,
            History::run_dense().unwrap().reference
        );
    }
}
