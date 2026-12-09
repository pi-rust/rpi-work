use gpui::{Div, PathBuilder, canvas, div, point, prelude::*, px, relative};
use serde_json::Value;
use work_plugin_api::ToolProgressStyle;

use super::{Shell, rich_text::CODE_FONT};

pub(super) fn reported_percent(name: &str, output: &str, details: Option<&Value>) -> Option<u8> {
    if name != "delegate_task" {
        return None;
    }
    let from_value = |value: &Value| {
        let percent = value.get("progressPercent")?.as_u64()?;
        (percent <= 100).then_some(percent as u8)
    };
    details.and_then(from_value).or_else(|| {
        let result: Value = serde_json::from_str(output.trim()).ok()?;
        from_value(&result)
    })
}

#[derive(Clone, Copy)]
pub(super) struct Progress {
    pub percent: u8,
    pub completed: bool,
    pub estimated: bool,
    pub compact: bool,
}

impl Progress {
    pub fn render(self, shell: &Shell, style: ToolProgressStyle) -> Div {
        let fraction = f32::from(self.percent) / 100.0;
        let track = shell.palette.line;
        let color = if self.completed {
            shell.palette.success
        } else {
            shell.palette.info
        };
        let percent = format!("{}%", self.percent);
        let tooltip = if self.estimated {
            shell.tr(
                "按执行时间估算的进度",
                "Progress estimated from elapsed time",
            )
        } else {
            shell.tr("工具上报的进度", "Progress reported by the tool")
        };
        let label = shell.navigation_tooltip(
            shell
                .text(percent.clone(), 11.0, color)
                .id("tool-progress-value")
                .font_family(CODE_FONT),
            format!("{tooltip} · {percent}"),
        );
        match style {
            ToolProgressStyle::Bar => {
                let bar = div()
                    .h(px(4.0))
                    .rounded_full()
                    .bg(track)
                    .overflow_hidden()
                    .child(div().h_full().w(relative(fraction)).bg(color));
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(!self.compact, |row| row.w_full())
                    .child(if self.compact {
                        bar.w(px(32.0))
                    } else {
                        bar.flex_1()
                    })
                    .child(label)
            }
            ToolProgressStyle::Ring => {
                let size = if self.compact { 16.0 } else { 42.0 };
                let stroke = if self.compact { 1.8 } else { 3.0 };
                let ring = div().size(px(size)).relative().child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let center = bounds.center();
                            let radius = (size - stroke) / 2.0;
                            let position = |turn: f32| {
                                let angle = turn * std::f32::consts::TAU;
                                center + point(px(radius * angle.sin()), px(-radius * angle.cos()))
                            };
                            let radii = point(px(radius), px(radius));
                            let make_arc = |turn: f32| {
                                let mut path = PathBuilder::stroke(px(stroke));
                                path.move_to(position(0.0));
                                if turn > 0.5 {
                                    path.arc_to(radii, px(0.0), false, true, position(0.5));
                                }
                                path.arc_to(radii, px(0.0), false, true, position(turn));
                                path.build().ok()
                            };
                            if let Some(path) = make_arc(1.0) {
                                window.paint_path(path, track);
                            }
                            if fraction > 0.0
                                && let Some(path) = make_arc(fraction)
                            {
                                window.paint_path(path, color);
                            }
                        },
                    )
                    .absolute()
                    .size_full(),
                );
                if self.compact {
                    div().flex().items_center().gap_1().child(ring).child(label)
                } else {
                    ring.flex().items_center().justify_center().child(label)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn progress_uses_only_explicit_valid_percentages() {
        for (output, expected) in [
            (r#"{"progressPercent":0}"#, Some(0)),
            (r#"{"progressPercent":100}"#, Some(100)),
            (r#"{"progressPercent":101}"#, None),
            (r#"{"progressPercent":50.5}"#, None),
            (r#"{"progressPercent":"50"}"#, None),
            (r#"{"progressPercent":-1}"#, None),
            (r#"{"turns":2,"maxTurns":4}"#, None),
            ("Partial stream output", None),
        ] {
            assert_eq!(reported_percent("delegate_task", output, None), expected);
            assert_eq!(reported_percent("other", output, None), None);
        }
        assert_eq!(
            reported_percent(
                "delegate_task",
                "final output",
                Some(&json!({"progressPercent":75}))
            ),
            Some(75)
        );
    }
}
