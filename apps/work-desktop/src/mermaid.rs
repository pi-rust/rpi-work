//! Inline Mermaid previews share the message's native code and image controls.
use super::{CopyCode, Palette, ReadingScroll, Shell};
use crate::shell::{message_attachments::PreviewLink, settings::Locale};
use gpui::{
    App, Context, IntoElement, ObjectFit, RenderImage, RenderOnce, SharedString, Task, Window, div,
    img, prelude::*, px,
};
use std::{sync::Arc, time::Duration};

#[path = "mermaid/raster.rs"]
mod raster;

// The row key can originate on a remote node. Never forward it or hash the
// diagram source. A streaming edit keeps the same block identity.
pub(super) fn diagram_instance(row: &str, index: usize) -> String {
    format!("mermaid:{:016x}:{index}", super::stable_text_key(row))
}

#[derive(IntoElement)]
pub(super) struct Diagram {
    pub actions: Option<gpui::AnyElement>,
    pub code: SharedString,
    pub source: ReadingScroll,
    pub palette: Palette,
    pub keyboard: bool,
    pub locale: Locale,
}

enum Preview {
    Loading,
    Unavailable,
    Ready(Arc<RenderImage>),
}

struct State {
    preview: Preview,
    show_source: bool,
    _task: Task<()>,
}

impl State {
    fn start(code: SharedString, dark: bool, cx: &mut Context<Self>) -> Self {
        cx.on_release(|state, cx| {
            if let Preview::Ready(image) =
                std::mem::replace(&mut state.preview, Preview::Unavailable)
            {
                cx.defer(move |cx| cx.drop_image(image, None));
            }
        })
        .detach();
        // Replacing a streaming fence drops its keyed task before layout starts.
        let timer = cx.background_executor().timer(Duration::from_millis(180));
        let task = cx.spawn(async move |this, cx| {
            timer.await;
            let rendered = cx
                .background_spawn(async move {
                    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
                    let _permit = SLOTS.acquire().await.ok()?;
                    let mut pixels =
                        std::panic::catch_unwind(|| raster::render(&code, dark)).ok()??;
                    // GPUI's image atlas expects BGRA.
                    for pixel in pixels.as_chunks_mut::<4>().0 {
                        pixel.swap(0, 2);
                    }
                    Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
                })
                .await;
            let _ = this.update(cx, |state, cx| {
                state.preview = rendered.map_or(Preview::Unavailable, Preview::Ready);
                cx.notify();
            });
        });
        Self {
            preview: Preview::Loading,
            show_source: false,
            _task: task,
        }
    }
}

fn picture(image: Arc<RenderImage>, keyboard: bool, dark: bool) -> impl IntoElement {
    let size = image.size(0);
    let w = size.width.0 as f32;
    let h = size.height.0 as f32;
    let scale = 0.55_f32.min(440. / h).min(960. / w);
    let button = div()
        .id("mermaid-preview")
        .debug_selector(|| "mermaid-preview".into())
        .w_full()
        .flex()
        .justify_center()
        .p_3()
        .cursor_pointer()
        .bg(gpui::rgb(if dark { 0x333333 } else { 0xffffff }))
        .focus(|style| style.shadow_md())
        .child(
            img(image.clone())
                .w(px(w * scale))
                .max_w_full()
                .h(px(h * scale))
                .object_fit(ObjectFit::Contain),
        );
    PreviewLink {
        button,
        keyboard,
        open: move |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
            let image = image.clone();
            shell.preview_raster_image("Mermaid".into(), move || Some(image), |_| true, window, cx);
        },
    }
}

impl RenderOnce for Diagram {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            actions,
            code,
            source,
            palette,
            keyboard,
            locale,
        } = self;
        let dark = palette.bg.l < 0.5;
        let key = gpui::hash(&(dark, &code));
        let state = window.use_keyed_state(("mermaid", key), cx, |_, cx| {
            State::start(code.clone(), dark, cx)
        });
        let current = state.read(cx);
        let show_source = current.show_source;
        let ready = matches!(current.preview, Preview::Ready(_));
        let content = match &current.preview {
            Preview::Ready(image) if !show_source => {
                picture(image.clone(), keyboard, dark).into_any_element()
            }
            Preview::Loading => div()
                .p_3()
                .text_sm()
                .text_color(palette.muted)
                .child(locale.text("正在绘制图表…", "Rendering diagram…"))
                .into_any_element(),
            Preview::Unavailable => div()
                .debug_selector(|| "mermaid-fallback".into())
                .child(
                    div()
                        .px_3()
                        .pt_2()
                        .text_xs()
                        .text_color(palette.muted)
                        .child(locale.text(
                            "无法预览此图表，已显示源码。",
                            "Preview unavailable. Showing source.",
                        )),
                )
                .child(source)
                .into_any_element(),
            Preview::Ready(_) => div()
                .debug_selector(|| "mermaid-source".into())
                .child(source)
                .into_any_element(),
        };
        let bar = div()
            .flex()
            .items_center()
            .gap_2()
            .h(px(34.))
            .pl_3()
            .pr_1()
            .bg(palette.bg)
            .border_b_1()
            .border_color(palette.line)
            .text_size(px(12.))
            .text_color(palette.muted)
            .child(div().flex_1().min_w_0().truncate().child("Mermaid"))
            .children(actions)
            .when(ready, |bar| {
                bar.child(
                    div()
                        .id("mermaid-toggle")
                        .debug_selector(|| "mermaid-toggle".into())
                        .cursor_pointer()
                        .tab_index(0)
                        .tab_stop(keyboard)
                        .rounded(px(4.))
                        .px_2()
                        .py_1()
                        .hover(|b| b.bg(palette.hover))
                        .focus(|b| b.bg(palette.hover))
                        .child(if show_source {
                            locale.text("图表", "Diagram")
                        } else {
                            locale.text("源码", "Source")
                        })
                        .on_click(move |_, _, cx| {
                            state.update(cx, |s, cx| {
                                s.show_source = !s.show_source;
                                cx.notify();
                            });
                        }),
                )
            })
            .child(CopyCode {
                code,
                label: locale.text("复制源码", "Copy source"),
                icon_only: false,
                keyboard,
                palette,
            });
        div()
            .min_w_0()
            .rounded(px(10.))
            .overflow_hidden()
            .border_1()
            .border_color(palette.line)
            .bg(palette.subtle)
            .child(bar)
            .child(content)
    }
}

#[test]
fn diagram_instances_are_opaque_and_distinguish_rows_and_blocks() {
    let row = "message/https://example.test/private";
    let key = diagram_instance(row, 1);
    assert_eq!(key, diagram_instance(row, 1));
    assert_ne!(key, diagram_instance(row, 2));
    assert_ne!(key, diagram_instance("message/other", 1));
    let opaque = key
        .strip_prefix("mermaid:")
        .unwrap()
        .strip_suffix(":1")
        .unwrap();
    assert_eq!(opaque.len(), 16);
    assert!(opaque.bytes().all(|b| b.is_ascii_hexdigit()));
}

// Independent GPUI test clocks cannot advance another test's work when both
// shared renderer permits are occupied. Keep these fixtures serial.
#[cfg(all(test, feature = "ui-tests"))]
pub(super) static DIAGRAM_FIXTURE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn mermaid_in_assistant_reply_toggles_copies_and_opens(cx: &mut gpui::TestAppContext) {
    check_assistant_diagram(cx, 1160., 780., false);
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn mermaid_after_user_message_in_wide_window(cx: &mut gpui::TestAppContext) {
    check_assistant_diagram(cx, 1440., 900., true);
}

#[cfg(all(test, feature = "ui-tests"))]
fn check_assistant_diagram(
    cx: &mut gpui::TestAppContext,
    width: f32,
    height: f32,
    with_history: bool,
) {
    let _fixture = DIAGRAM_FIXTURE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let clock = cx.executor();
    let code = "flowchart LR\n  A[开始] --> B[完成]\n";
    let mut snapshot = crate::data::Snapshot::fixture();
    if !with_history {
        snapshot.history = Arc::new(Vec::new());
    }
    snapshot.blocks = vec![work_core::MessageBlock::Text {
        id: "diagram".into(),
        text: format!("说明\n\n```Mermaid\n{code}```\n\n结束"),
    }];
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Shell::new(snapshot, None, window.appearance(), cx));
        crate::prepare_node_view(&view, window, cx, false);
        crate::Workbench::root(view, window, cx)
    });
    cx.simulate_resize(gpui::size(px(width), px(height)));
    cx.run_until_parked();
    for _ in 0..5 {
        clock.advance_clock(Duration::from_millis(220));
        cx.run_until_parked();
        if cx.debug_bounds("mermaid-preview").is_some() {
            break;
        }
    }
    let image = cx.debug_bounds("mermaid-preview").unwrap_or_else(|| {
        panic!(
            "missing preview, copy={:?}, fallback={:?}, toggle={:?}",
            cx.debug_bounds("copy-code"),
            cx.debug_bounds("mermaid-fallback"),
            cx.debug_bounds("mermaid-toggle")
        )
    });
    assert!(image.size.height > px(32.));
    let copy = cx.debug_bounds("copy-code").unwrap().center();
    cx.simulate_click(copy, Default::default());
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some(code)
    );
    // GPUI retains old debug bounds across frames. Exercise both click
    // targets instead of treating cached bounds as evidence of visibility.
    let toggle = cx.debug_bounds("mermaid-toggle").unwrap().center();
    cx.simulate_click(toggle, Default::default());
    cx.run_until_parked();
    let source = cx.debug_bounds("mermaid-source").unwrap();
    cx.simulate_click(source.center(), Default::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("attachment-tab").is_none());
    let toggle = cx.debug_bounds("mermaid-toggle").unwrap().center();
    cx.simulate_click(toggle, Default::default());
    cx.run_until_parked();
    let open = cx.debug_bounds("mermaid-preview").unwrap().center();
    cx.simulate_click(open, Default::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("attachment-tab").is_some());
}

#[cfg(all(test, feature = "ui-tests"))]
#[gpui::test]
fn mermaid_user_message_keeps_invalid_diagram_source(cx: &mut gpui::TestAppContext) {
    let _fixture = DIAGRAM_FIXTURE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::updates::Updates::initialize(vec![], cx);
    });
    let clock = cx.executor();
    let code = "unknownDiagram\n    keep spaces\n";
    let mut snapshot = crate::data::Snapshot::fixture();
    snapshot.blocks.clear();
    snapshot.history = Arc::new(vec![
        serde_json::json!({"id":"u","role":"user","content":format!("```mermaid\n{code}```")}),
    ]);
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| Shell::new(snapshot, None, window.appearance(), cx));
        crate::prepare_node_view(&view, window, cx, false);
        crate::Workbench::root(view, window, cx)
    });
    cx.simulate_resize(gpui::size(px(860.), px(720.)));
    cx.run_until_parked();
    clock.advance_clock(Duration::from_millis(220));
    cx.run_until_parked();
    assert!(cx.debug_bounds("mermaid-fallback").is_some());
    assert!(cx.debug_bounds("mermaid-toggle").is_none());
    let copy = cx.debug_bounds("copy-code").unwrap().center();
    cx.simulate_click(copy, Default::default());
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some(code)
    );
}
