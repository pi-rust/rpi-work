//! Render bounded JSON projections inside GPUI. Neither the template nor any field
//! is evaluated as code, forwarded to WebView content, or used as an action target.
use super::{Div, Shell, div, px};
use gpui::{prelude::*, relative};
use serde_json::Value;

const COLUMNS: usize = 6;
const ROWS: usize = 12;

enum Data {
    Table(Vec<String>, Vec<Vec<String>>),
    Bars(Vec<(String, f64)>),
}
fn display(value: &Value) -> Option<String> {
    match value {
        Value::Null => Some(String::new()),
        Value::Bool(_) | Value::Number(_) => Some(value.to_string()),
        Value::String(text) => Some(
            text.chars()
                .filter(|ch| !ch.is_control())
                .take(96)
                .collect(),
        ),
        _ => None,
    }
}
fn project(template: &str, source: &str) -> Option<Data> {
    if source.len() > 32768 {
        return None;
    }
    let spec = template.strip_prefix("{{")?.strip_suffix("}}")?;
    let (kind, key) = spec.split_once('.')?;
    let json: Value = serde_json::from_str(source).ok()?;
    let value = json.get(key)?;
    match kind {
        "table" => {
            let rows = value.as_array()?;
            if !(1..=ROWS).contains(&rows.len()) {
                return None;
            }
            let fields = rows[0].as_object()?;
            if !(1..=COLUMNS).contains(&fields.len())
                || fields
                    .keys()
                    .any(|key| key.len() > 64 || key.contains(char::is_control))
            {
                return None;
            }
            let keys = fields.keys().cloned().collect::<Vec<_>>();
            let values = rows
                .iter()
                .map(|row| {
                    let row = row.as_object()?;
                    if row.len() != keys.len() {
                        return None;
                    }
                    keys.iter()
                        .map(|key| display(row.get(key)?))
                        .collect::<Option<Vec<_>>>()
                })
                .collect::<Option<Vec<_>>>()?;
            Some(Data::Table(keys, values))
        }
        "bars" => {
            let fields = value.as_object()?;
            if !(1..=ROWS).contains(&fields.len()) {
                return None;
            }
            let bars = fields
                .iter()
                .map(|(name, value)| {
                    let n = value.as_f64()?;
                    (n.is_finite()
                        && n >= 0.0
                        && !name.contains(char::is_control)
                        && name.len() <= 64)
                        .then(|| (name.clone(), n))
                })
                .collect::<Option<Vec<_>>>()?;
            Some(Data::Bars(bars))
        }
        _ => None,
    }
}
impl Shell {
    pub(super) fn plugin_chart(&self, template: &str, source: &str) -> Option<Div> {
        let palette = self.palette;
        let area = div().flex().flex_col().gap_1().min_w_0();
        Some(match project(template, source)? {
            Data::Table(columns, rows) => {
                let row = |cells: Vec<String>, header: bool| {
                    div()
                        .flex()
                        .min_w_0()
                        .gap_2()
                        .py_1()
                        .border_b_1()
                        .border_color(palette.line)
                        .children(cells.into_iter().map(|cell| {
                            self.text(cell, 12., if header { palette.info } else { palette.text })
                                .flex_1()
                                .min_w_0()
                                .truncate()
                        }))
                };
                area.child(row(columns, true))
                    .children(rows.into_iter().map(|cells| row(cells, false)))
            }
            Data::Bars(values) => {
                let peak = values.iter().map(|(_, n)| *n).fold(0_f64, f64::max);
                area.children(values.into_iter().map(|(label, n)| {
                    let width = if peak == 0. { 0. } else { (n / peak) as f32 };
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .gap_2()
                        .child(self.text(label, 12., palette.text).w(px(104.)).truncate())
                        .child(
                            div()
                                .h(px(7.))
                                .flex_1()
                                .bg(palette.line)
                                .rounded(px(4.))
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(width))
                                        .bg(palette.info)
                                        .rounded(px(4.)),
                                ),
                        )
                        .child(
                            self.text(n.to_string(), 12., palette.text)
                                .max_w(px(88.))
                                .truncate(),
                        )
                }))
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn table_and_chart_reject_unbounded_or_mixed_payloads() {
        let Some(Data::Table(keys, values)) =
            project("{{table.rows}}", r#"{"rows":[{"x":1},{"x":"<script>"}]}"#)
        else {
            panic!()
        };
        assert_eq!(keys, ["x"]);
        assert_eq!(values[1], ["<script>"]);
        assert!(project("{{table.rows}}", r#"{"rows":[{"x":1},{"y":2}]}"#).is_none());
        assert!(project("{{bars.data}}", r#"{"data":{"one":1,"two":2}}"#).is_some());
        assert!(project("{{bars.data}}", r#"{"data":{"one":-1}}"#).is_none());
        assert!(
            project(
                "{{table.rows}}",
                &serde_json::json!({"rows":vec![serde_json::json!({"k":0});ROWS+1]}).to_string()
            )
            .is_none()
        );
    }
}
