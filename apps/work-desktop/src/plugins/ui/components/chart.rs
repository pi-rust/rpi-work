//! GPUI paths use local coordinates. Bars include zero and lines use the sample range.
use crate::theme::Palette;
use gpui::{Bounds, Div, PathBuilder, canvas, div, fill, point, prelude::*, px, size};

const CHART_HEIGHT: f32 = 76.;
const SPARK_HEIGHT: f32 = 28.;
const LINE_WIDTH: f32 = 2.;
const BAR_FRACTION: f32 = 0.75;

fn domain(values: &[f64], bars: bool) -> (f64, f64) {
    let initial = if bars { 0. } else { values[0] };
    values.iter().fold((initial, initial), |(min, max), &v| {
        (min.min(v), max.max(v))
    })
}

fn position(value: f64, (min, max): (f64, f64)) -> f32 {
    if min == max {
        0.5
    } else {
        ((max - value) / (max - min)) as f32
    }
}

pub(super) fn plot(values: &[f64], bars: bool, compact: bool, p: Palette) -> Div {
    let values = values.to_vec();
    div()
        .relative()
        .flex_none()
        .w_full()
        .h(px(if compact { SPARK_HEIGHT } else { CHART_HEIGHT }))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let width = f32::from(bounds.size.width);
                    let height = f32::from(bounds.size.height) - LINE_WIDTH;
                    if width <= 0. || height <= 0. || values.is_empty() {
                        return;
                    }
                    let range = domain(&values, bars);
                    let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y + LINE_WIDTH / 2.));
                    let y = |v| position(v, range) * height;
                    if bars {
                        let step = width / values.len() as f32;
                        let zero = y(0.);
                        window.paint_quad(fill(
                            Bounds::new(at(0., zero), size(px(width), px(1.))),
                            p.strong_line,
                        ));
                        for (i, &v) in values.iter().enumerate() {
                            let top = y(v);
                            if top == zero {
                                continue;
                            }
                            let x = (i as f32 + (1. - BAR_FRACTION) / 2.) * step;
                            window.paint_quad(fill(
                                Bounds::new(
                                    at(x, top.min(zero)),
                                    size(px(step * BAR_FRACTION), px((top - zero).abs())),
                                ),
                                p.focus,
                            ));
                        }
                    } else if values.len() > 1 {
                        let step = width / (values.len() - 1) as f32;
                        let mut path = PathBuilder::stroke(px(LINE_WIDTH));
                        path.move_to(at(0., y(values[0])));
                        for (i, &v) in values.iter().enumerate().skip(1) {
                            path.line_to(at(i as f32 * step, y(v)));
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, p.focus);
                        }
                    }
                },
            )
            .absolute()
            .size_full(),
        )
}

#[test]
fn flat_lines_and_signed_bars_stay_inside_plot() {
    assert_eq!(position(7., domain(&[7., 7.], false)), 0.5);
    assert_eq!(domain(&[7.], true), (0., 7.));
    assert_eq!(domain(&[-7.], true), (-7., 0.));
    let range = domain(&[-3., 1.], true);
    assert_eq!(position(0., range), 0.25);
    assert_eq!(position(-3., range), 1.);
    assert_eq!(position(1., range), 0.);
}
