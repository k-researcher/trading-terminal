use super::theme::Palette;
use super::{Terminal, date_for_ui, money};
use gpui::{
    Bounds, Context, Pixels, canvas, div, fill, point, prelude::*, px, relative, rgb, size,
};
use trading_terminal::chart_model::{
    ChartData, CursorHit, Viewport, execution_anchor, nearest_execution,
};

pub(super) fn chart(
    data: ChartData,
    hover: Option<CursorHit>,
    view: Viewport,
    execution_hover: Option<usize>,
    p: Palette,
    cx: &mut Context<Terminal>,
) -> impl IntoElement {
    let (lo, hi) = data.visible_prices(view);
    let visible = view.visible();
    let ChartData {
        candles,
        markers,
        split,
        range: _,
        selected_bars,
        selected_trade,
    } = data;
    let ticks = (0..=4).map(|i| (i as f32 / 4., money(hi - (hi - lo) * i / 4)));
    let area = std::rc::Rc::new(std::cell::Cell::new(None::<Bounds<Pixels>>));
    let measure = area.clone();
    let scroll_area = area.clone();
    let count = candles.len();
    let fills: Vec<_> = markers
        .iter()
        .enumerate()
        .filter_map(|(id, &m)| execution_anchor(m, view, (lo, hi)).map(|anchor| (id, m, anchor)))
        .collect();
    let hit_fills = fills.clone();
    let active = execution_hover;
    let selected = move |id: usize| selected_trade == Some(id / 2);
    let labels: Vec<_> = fills
        .iter()
        .filter(|(id, _, _)| selected(*id) || Some(*id) == active)
        .map(|&(id, m, (_, y))| {
            let name = if m.buy {
                "Покупка"
            } else {
                "Продажа"
            };
            (
                id,
                y,
                format!("{name} · {}", money(m.price)),
                p.execution(m.buy),
            )
        })
        .collect();
    let label_collision = labels.iter().any(|a| {
        labels
            .iter()
            .any(|b| a.0 != b.0 && (a.1 - b.1).abs() < 0.10)
    });
    let draw_hover = hover.filter(|_| active.is_none());
    let date_label = fills
        .iter()
        .find(|(id, _, _)| Some(*id) == active)
        .map(|&(_, m, (x, _))| (x, candles[m.index].day))
        .or_else(|| hover.and_then(|p| candles.get(p.index).map(|c| (p.x, c.day))));
    div()
        .id("candle-chart")
        .on_mouse_move(
            cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                let hit = area.get().and_then(|b| {
                    CursorHit::from_pixels(
                        f32::from(event.position.x - b.origin.x) - 12.,
                        f32::from(event.position.y - b.origin.y) - 12.,
                        f32::from(b.size.width) - 24.,
                        f32::from(b.size.height) - 24.,
                        count,
                        (lo, hi),
                    )
                    .map(|mut hit| {
                        hit.index = view.index_at(f64::from(hit.x));
                        hit
                    })
                });
                let execution = hit.zip(area.get()).and_then(|(p, b)| {
                    nearest_execution(
                        hit_fills
                            .iter()
                            .filter(|(id, _, _)| {
                                selected_trade.is_none() || selected_trade == Some(id / 2)
                            })
                            .map(|&(id, m, anchor)| (id, anchor, m.buy)),
                        (p.x, p.y),
                        (
                            f32::from(b.size.width) - 24.,
                            f32::from(b.size.height) - 24.,
                        ),
                        selected_trade,
                    )
                });
                if this.hover != hit || this.execution_hover != execution {
                    this.hover = hit;
                    this.execution_hover = execution;
                    cx.notify();
                }
            }),
        )
        .on_scroll_wheel(
            cx.listener(move |this, event: &gpui::ScrollWheelEvent, _, cx| {
                let Some(b) = scroll_area.get() else { return };
                let w = f32::from(b.size.width) - 24.;
                let h = f32::from(b.size.height) - 24.;
                let x = f32::from(event.position.x - b.origin.x) - 12.;
                let y = f32::from(event.position.y - b.origin.y) - 12.;
                if w <= 0. || h <= 0. || x < 0. || x > w || y < 0. || y > h {
                    return;
                }
                let d = event.delta.pixel_delta(px(20.));
                let (dx, dy) = (f64::from(f32::from(d.x)), f64::from(f32::from(d.y)));
                if dx == 0. && dy == 0. {
                    return;
                }
                cx.stop_propagation();
                let current = this.view.unwrap_or(view);
                let next = if dx.abs() > dy.abs() || event.modifiers.shift {
                    current.pan(
                        -if dx.abs() > dy.abs() { dx } else { dy } * current.span() / f64::from(w),
                    )
                } else {
                    current.zoom((-dy * 0.006).clamp(-1., 1.).exp(), f64::from(x / w))
                };
                if next != current {
                    this.view = Some(next);
                    this.execution_hover = None;
                    if let Some(scene) = this.chart_scene() {
                        let range = scene.visible_prices(next);
                        this.hover =
                            CursorHit::from_pixels(x, y, w, h, count, range).map(|mut hit| {
                                hit.index = next.index_at(f64::from(hit.x));
                                hit
                            });
                    }
                    cx.notify();
                }
            }),
        )
        .on_hover(cx.listener(|this, inside: &bool, _, cx| {
            if !*inside {
                let changed = this.hover.take().is_some() | this.execution_hover.take().is_some();
                if changed {
                    cx.notify();
                }
            }
        }))
        .flex_1()
        .min_h_0()
        .flex()
        .gap_2()
        .overflow_hidden()
        .child(
            div()
                .relative()
                .min_w_0()
                .min_h_0()
                .h_full()
                .flex_1()
                .child(
                    canvas(
                        move |bounds, _, _| measure.set(Some(bounds)),
                        move |bounds, _, window, _| {
                            let pad = 12.0;
                            let w = (f32::from(bounds.size.width) - pad * 2.0).max(1.0);
                            let height = (f32::from(bounds.size.height) - pad * 2.0).max(1.0);
                            let dx = w / view.span() as f32;
                            let x = |i: usize| pad + view.x_of(i as f64 + 0.5) as f32 * w;
                            let y =
                                |p: i64| pad + height * (hi - p) as f32 / (hi - lo).max(1) as f32;
                            let plot_w = w;
                            let mut rect = |x: f32, y: f32, w: f32, h: f32, color| {
                                let right = (x + w).min(pad + plot_w);
                                let x = x.max(pad);
                                if right <= x {
                                    return;
                                }
                                window.paint_quad(fill(
                                    Bounds {
                                        origin: bounds.origin + point(px(x), px(y)),
                                        size: size(px(right - x), px(h)),
                                    },
                                    rgb(color),
                                ));
                            };
                            let split_x = view.x_of(split as f64);
                            let right = pad + split_x.clamp(0., 1.) as f32 * w;
                            rect(right, pad, pad + w - right, height, p.secondary_period);
                            if let Some((entry, exit)) = selected_bars {
                                for i in [entry, exit] {
                                    rect(x(i) - dx / 2., pad, dx, height, p.selected);
                                }
                            }
                            for band in 0..=4 {
                                rect(pad, pad + height * band as f32 / 4., w, 1.0, p.grid);
                            }
                            if (0. ..=1.).contains(&split_x) {
                                rect(right, pad, 1.5, height, p.border);
                            }
                            for i in visible.clone() {
                                let c = &candles[i];
                                let color = if c.close >= c.open {
                                    p.positive
                                } else {
                                    p.negative
                                };
                                let body = (dx * 0.60).clamp(1., 12.);
                                rect(
                                    x(i) - 0.5,
                                    y(c.high),
                                    1.,
                                    (y(c.low) - y(c.high)).max(1.),
                                    color,
                                );
                                rect(
                                    x(i) - body / 2.,
                                    y(c.open.max(c.close)),
                                    body,
                                    (y(c.open.min(c.close)) - y(c.open.max(c.close))).max(1.),
                                    color,
                                );
                            }
                            if let Some(hit) = draw_hover {
                                rect(pad + w * hit.x - 0.5, pad, 1., height, p.crosshair);
                                rect(pad, pad + height * hit.y - 0.5, w, 1., p.crosshair);
                            }
                            // Guides are painted first; tips remain visible over both candles and guides.
                            for &(id, m, (ax, ay)) in &fills {
                                if !selected(id) && active != Some(id) {
                                    continue;
                                }
                                let (x, y) = (pad + w * ax, pad + height * ay);
                                let mut start = x;
                                while start < pad + w {
                                    rect(start, y - 0.5, 4., 1., p.execution(m.buy));
                                    start += 8.;
                                }
                            }
                            // Paint arrows from smallest to largest so a hovered one stays on top.
                            let mut arrows: Vec<_> = fills
                                .iter()
                                .map(|&(id, m, anchor)| {
                                    (id, m, anchor, arrow_size(selected(id), active == Some(id)))
                                })
                                .collect();
                            arrows.sort_by_key(|a| (a.3).1);
                            for &(_, m, (ax, ay), (head, tail)) in &arrows {
                                let (x, y) = (pad + w * ax, pad + height * ay);
                                let color = p.execution(m.buy);
                                let direction = if m.buy { 1. } else { -1. };
                                let arrow_row =
                                    |i: i32| y + direction * i as f32 - if m.buy { 0. } else { 1. };
                                for i in 0..tail {
                                    let half = if i < head { i as f32 + 0.5 } else { 1. };
                                    // An outline keeps the silhouette legible on either candle color.
                                    if i > 0 {
                                        rect(
                                            x - half - 1.,
                                            arrow_row(i),
                                            2. * half + 2.,
                                            1.,
                                            p.canvas,
                                        );
                                    }
                                    rect(x - half, arrow_row(i), 2. * half, 1., color);
                                }
                            }
                        },
                    )
                    .size_full(),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(12.))
                        .bottom(px(12.))
                        .left(px(12.))
                        .right(px(12.))
                        .children(labels.into_iter().map(|(id, y, label, color)| {
                            // Keep both prices readable even when fills have the same price.
                            let alternate = label_collision && id % 2 == 0;
                            div()
                                .absolute()
                                .right(px(if alternate { 152. } else { 4. }))
                                .top(relative(y))
                                .mt(px(-9.))
                                .px_1()
                                .text_size(px(12.))
                                .text_color(rgb(color))
                                .bg(rgb(p.surface))
                                .child(label)
                        })),
                )
                .children(date_label.map(|(x, day)| {
                    div()
                        .absolute()
                        .bottom_0()
                        .left(relative(x.clamp(0.08, 0.86)))
                        .px_1()
                        .text_size(px(12.))
                        .rounded_md()
                        .bg(rgb(p.selected))
                        .child(date_for_ui(day, false))
                })),
        )
        .child(
            div()
                .relative()
                .h_full()
                .w(px(75.))
                .flex_none()
                .text_size(px(12.))
                .text_color(rgb(p.muted))
                .child(
                    div()
                        .absolute()
                        .top(px(12.))
                        .bottom(px(12.))
                        .left_0()
                        .right_0()
                        .children(ticks.map(|(y, label)| {
                            div()
                                .absolute()
                                .left_0()
                                .top(relative(y))
                                .mt(px(-9.))
                                .child(label)
                        }))
                        .children(draw_hover.map(|hit| {
                            div()
                                .absolute()
                                .left_0()
                                .top(relative(hit.y))
                                .mt(px(-9.))
                                .px_1()
                                .text_color(rgb(p.ink))
                                .bg(rgb(p.selected))
                                .child(money(hit.price_cents))
                        })),
                ),
        )
}

/// Head and tail in points. A hovered arrow of the selected pair is larger than
/// the selected size; hover alone keeps the previous highlighted size.
fn arrow_size(selected: bool, hovered: bool) -> (i32, i32) {
    match (selected, hovered) {
        (true, true) => (8, 18),
        (true, false) | (false, true) => (6, 14),
        (false, false) => (4, 10),
    }
}

#[cfg(test)]
mod tests {
    use super::arrow_size;

    #[test]
    fn hovered_selected_arrow_is_larger_than_selected_or_plain_hover() {
        assert_eq!(arrow_size(false, false), (4, 10));
        assert_eq!(arrow_size(true, false), (6, 14));
        assert_eq!(arrow_size(false, true), (6, 14));
        assert_eq!(arrow_size(true, true), (8, 18));
    }
}
