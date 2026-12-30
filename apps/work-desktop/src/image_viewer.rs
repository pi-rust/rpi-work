//! Enlarged raster preview for the workbench that owns the attachment.

use std::sync::Arc;

use gpui::{
    Bounds, Context, CursorStyle, Div, Entity, FocusHandle, KeyDownEvent, MouseButton, ObjectFit,
    Pixels, Point, RenderImage, Size, Stateful, Task, WeakFocusHandle, Window, div, img, point,
    prelude::*, px, size,
};

use super::Shell;

const MARGIN: f32 = 32.0;
const TOOLBAR: f32 = 40.0;

pub(in crate::shell) struct ImageEntry {
    pub(super) label: String,
    load: Option<Box<dyn Fn() -> Option<Arc<RenderImage>> + Send + Sync>>,
}

impl ImageEntry {
    pub(in crate::shell) fn new(
        label: String,
        load: impl Fn() -> Option<Arc<RenderImage>> + Send + Sync + 'static,
    ) -> Self {
        Self {
            label,
            load: Some(Box::new(load)),
        }
    }

    pub(super) fn rendered(label: String) -> Self {
        Self { label, load: None }
    }
}

pub(super) struct Viewer {
    entries: Arc<[ImageEntry]>,
    index: usize,
    image: Option<Arc<RenderImage>>,
    original: Option<Entity<Arc<RenderImage>>>,
    load: Option<Task<()>>,
    transform: Transform,
    drag: Option<Point<Pixels>>,
    focus: FocusHandle,
    return_focus: Option<WeakFocusHandle>,
}

#[derive(Default)]
struct Transform {
    scale: Option<f32>,
    pan: Point<Pixels>,
}

impl Transform {
    fn fit(view: Size<Pixels>, image: Size<Pixels>) -> f32 {
        (view.width / image.width).min(view.height / image.height)
    }

    fn scale(&self, view: Size<Pixels>, image: Size<Pixels>) -> f32 {
        self.scale.unwrap_or_else(|| Self::fit(view, image))
    }

    fn clamp_pan(pan: Point<Pixels>, view: Size<Pixels>, image: Size<Pixels>) -> Point<Pixels> {
        let x = ((image.width - view.width) / 2.).max(px(0.));
        let y = ((image.height - view.height) / 2.).max(px(0.));
        point(pan.x.clamp(-x, x), pan.y.clamp(-y, y))
    }

    fn bounds(&self, view: Bounds<Pixels>, image: Size<Pixels>) -> Bounds<Pixels> {
        let scale = self.scale(view.size, image);
        let rendered = size(image.width * scale, image.height * scale);
        let center = view.center() + Self::clamp_pan(self.pan, view.size, rendered);
        Bounds::centered_at(center, rendered)
    }

    fn zoom(
        &mut self,
        view: Bounds<Pixels>,
        image: Size<Pixels>,
        anchor: Point<Pixels>,
        delta: f32,
    ) {
        let fit = Self::fit(view.size, image);
        let scale = self.scale(view.size, image);
        let next = (scale * (delta / 180.).exp()).clamp(fit.min(1.) / 4., fit.max(1.) * 8.);
        let center = self.bounds(view, image).center();
        let offset = anchor - view.center() - (anchor - center) * (next / scale);
        self.scale = Some(next);
        self.pan = Self::clamp_pan(
            offset,
            view.size,
            size(image.width * next, image.height * next),
        );
    }

    fn pan(&mut self, view: Bounds<Pixels>, image: Size<Pixels>, delta: Point<Pixels>) {
        let bounds = self.bounds(view, image);
        let offset = bounds.center() - view.center() + delta;
        self.pan = Self::clamp_pan(offset, view.size, bounds.size);
    }

    fn toggle(&mut self) {
        self.scale = self.scale.is_none().then_some(1.);
        self.pan = Point::default();
    }
}

impl Viewer {
    fn dimensions(&self) -> Option<Size<Pixels>> {
        let image = self.image.as_ref()?.size(0);
        Some(size(px(image.width.0 as f32), px(image.height.0 as f32)))
    }

    fn adjacent(&self, step: isize) -> Option<usize> {
        self.index
            .checked_add_signed(step)
            .filter(|i| *i < self.entries.len())
    }
}

impl Shell {
    pub(in crate::shell) fn open_image_viewer(
        &mut self,
        entries: Arc<[ImageEntry]>,
        index: usize,
        image: Arc<RenderImage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        let return_focus = window.focused(cx).map(|focus| focus.downgrade());
        self.attachment_panel.viewer = Some(Viewer {
            entries,
            index,
            image: Some(image),
            original: None,
            load: None,
            transform: Transform::default(),
            drag: None,
            focus: focus.clone(),
            return_focus,
        });
        focus.focus(window);
        self.load_viewer_image(cx);
        cx.notify();
    }

    fn load_viewer_image(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.attachment_panel.viewer else {
            return;
        };
        if viewer.entries[viewer.index].load.is_none() {
            return;
        }
        let (entries, index) = (viewer.entries.clone(), viewer.index);
        let decode = cx.background_spawn(async move { entries[index].load.as_ref()?() });
        viewer.load = Some(cx.spawn(async move |shell, cx| {
            let image = decode.await;
            let _ = shell.update(cx, |shell, cx| {
                let Some(viewer) = &mut shell.attachment_panel.viewer else {
                    return;
                };
                viewer.load = None;
                if let Some(image) = image {
                    // Keep the apparent zoom if the full-resolution raster replaces a thumbnail.
                    if let Some(scale) = &mut viewer.transform.scale
                        && *scale != 1.
                        && let Some(previous) = &viewer.image
                    {
                        *scale *= previous.size(0).width.0 as f32 / image.size(0).width.0 as f32;
                    }
                    viewer.image = Some(image.clone());
                    viewer.original = Some(cx.new(|cx| {
                        cx.on_release(|image: &mut Arc<RenderImage>, cx| {
                            let image = image.clone();
                            cx.defer(move |cx| cx.drop_image(image, None));
                        })
                        .detach();
                        image
                    }));
                }
                cx.notify();
            });
        }));
    }

    fn move_image_viewer(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.attachment_panel.viewer else {
            return;
        };
        let Some(index) = viewer.adjacent(step) else {
            return;
        };
        viewer.index = index;
        viewer.image = None;
        viewer.original = None;
        viewer.load = None;
        viewer.transform = Transform::default();
        viewer.drag = None;
        self.load_viewer_image(cx);
        cx.notify();
    }

    pub(in crate::shell) fn close_image_viewer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(viewer) = self.attachment_panel.viewer.take() else {
            return;
        };
        if let Some(focus) = viewer.return_focus.and_then(|focus| focus.upgrade()) {
            focus.focus(window);
        }
        cx.notify();
    }

    pub(in crate::shell) fn image_viewer_overlay(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let viewer = self.attachment_panel.viewer.as_ref()?;
        let viewport = window.viewport_size();
        let stage = Bounds::new(
            point(px(MARGIN), px(MARGIN + TOOLBAR)),
            size(
                (viewport.width - px(2. * MARGIN)).max(px(1.)),
                (viewport.height - px(2. * MARGIN + TOOLBAR)).max(px(1.)),
            ),
        );
        let palette = self.palette;
        let label = viewer.entries[viewer.index].label.clone();
        let count = viewer.entries.len();
        let mut content = div()
            .id("image-viewer-stage")
            .debug_selector(|| "image-viewer-stage".into())
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(palette.bg);
        let mut zoom = None;
        if let Some((image, dimensions)) = viewer.image.as_ref().zip(viewer.dimensions()) {
            let bounds = viewer.transform.bounds(stage, dimensions);
            let panning =
                bounds.size.width > stage.size.width || bounds.size.height > stage.size.height;
            zoom = Some(viewer.transform.scale(stage.size, dimensions));
            content = content
                .when(panning, |content| {
                    content.cursor(if viewer.drag.is_some() {
                        CursorStyle::ClosedHand
                    } else {
                        CursorStyle::OpenHand
                    })
                })
                .child(
                    div()
                        .debug_selector(|| "image-viewer-raster".into())
                        .absolute()
                        .left(bounds.origin.x - stage.origin.x)
                        .top(bounds.origin.y - stage.origin.y)
                        .w(bounds.size.width)
                        .h(bounds.size.height)
                        .child(img(image.clone()).size_full().object_fit(ObjectFit::Fill)),
                )
                .on_scroll_wheel(cx.listener(
                    move |shell, event: &gpui::ScrollWheelEvent, _, cx| {
                        if let Some(viewer) = &mut shell.attachment_panel.viewer {
                            let delta = f32::from(event.delta.pixel_delta(px(32.)).y);
                            if delta.is_finite() && delta != 0. {
                                viewer
                                    .transform
                                    .zoom(stage, dimensions, event.position, delta);
                                cx.notify();
                            }
                        }
                        cx.stop_propagation();
                    },
                ))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |shell, event: &gpui::MouseDownEvent, _, cx| {
                        if let Some(viewer) = &mut shell.attachment_panel.viewer {
                            if event.click_count == 2 && bounds.contains(&event.position) {
                                viewer.transform.toggle();
                                viewer.drag = None;
                            } else if panning {
                                viewer.drag = Some(event.position);
                            }
                            cx.notify();
                        }
                        cx.stop_propagation();
                    }),
                )
                .on_mouse_move(
                    cx.listener(move |shell, event: &gpui::MouseMoveEvent, _, cx| {
                        if let Some(viewer) = &mut shell.attachment_panel.viewer
                            && let Some(previous) = viewer.drag
                            && event.pressed_button == Some(MouseButton::Left)
                        {
                            viewer
                                .transform
                                .pan(stage, dimensions, event.position - previous);
                            viewer.drag = Some(event.position);
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_up(MouseButton::Left, cx.listener(Self::end_image_viewer_drag))
                .on_mouse_up_out(MouseButton::Left, cx.listener(Self::end_image_viewer_drag));
        } else {
            content = content
                .flex()
                .items_center()
                .justify_center()
                .child(self.text(
                    if viewer.load.is_some() {
                        self.tr("正在读取图片…", "Loading image…")
                    } else {
                        self.tr("无法预览此图片。", "This image could not be previewed.")
                    },
                    14.,
                    palette.muted,
                ));
        }
        let arrow = |id, icon, label, step| {
            self.navigation_tooltip(
                self.icon_button(id, icon, 26.).on_click(
                    cx.listener(move |shell, _, _, cx| shell.move_image_viewer(step, cx)),
                ),
                label,
            )
        };
        let close = self
            .icon_button("image-viewer-close", "x", 26.)
            .debug_selector(|| "image-viewer-close".into())
            .on_click(cx.listener(|shell, _, window, cx| shell.close_image_viewer(window, cx)));
        let toolbar = div()
            .h(px(TOOLBAR))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .bg(palette.subtle)
            .child(
                self.text(label, 13., palette.text)
                    .flex_1()
                    .min_w_0()
                    .truncate(),
            )
            .when(count > 1, |bar| {
                bar.when(viewer.adjacent(-1).is_some(), |bar| {
                    bar.child(arrow(
                        "image-viewer-prev",
                        "chevron-left",
                        self.tr("上一张", "Previous Image"),
                        -1,
                    ))
                })
                .child(self.text(
                    format!("{} / {count}", viewer.index + 1),
                    12.,
                    palette.muted,
                ))
                .when(viewer.adjacent(1).is_some(), |bar| {
                    bar.child(arrow(
                        "image-viewer-next",
                        "chevron-right",
                        self.tr("下一张", "Next Image"),
                        1,
                    ))
                })
            })
            .when_some(zoom, |bar, scale| {
                bar.child(
                    self.navigation_tooltip(
                        self.button("image-viewer-fit", &format!("{:.0}%", scale * 100.))
                            .on_click(cx.listener(|shell, _, _, cx| {
                                if let Some(viewer) = &mut shell.attachment_panel.viewer {
                                    viewer.transform.toggle();
                                    cx.notify();
                                }
                            })),
                        self.tr("切换适应窗口和原始大小", "Toggle Fit and Actual Size"),
                    ),
                )
            })
            .children(viewer.image.as_ref().and_then(|image| {
                let size = image.size(0);
                self.plugin_context_group(
                    work_plugin_api::UiSlot::ImageViewerActions,
                    crate::shell::desktop_plugins::ActionTarget::Image {
                        name: super::plugin_attachment_name(&viewer.entries[viewer.index].label),
                        index: viewer.index,
                        width: size.width.0 as u32,
                        height: size.height.0 as u32,
                        raster: image.clone(),
                    },
                    cx,
                )
            }))
            .child(self.navigation_tooltip(close, self.tr("关闭图片预览", "Close Image Preview")));
        Some(
            div()
                .id("image-viewer")
                .absolute()
                .inset_0()
                .track_focus(&viewer.focus)
                .capture_key_down(cx.listener(Self::image_viewer_key_down))
                .child(
                    div()
                        .id("image-viewer-backdrop")
                        .debug_selector(|| "image-viewer-backdrop".into())
                        .absolute()
                        .inset_0()
                        .occlude()
                        .bg(gpui::rgba(0x000000b3))
                        .on_click(
                            cx.listener(|shell, _, window, cx| {
                                shell.close_image_viewer(window, cx)
                            }),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(MARGIN))
                        .bottom(px(MARGIN))
                        .left(px(MARGIN))
                        .right(px(MARGIN))
                        .occlude()
                        .flex()
                        .flex_col()
                        .rounded(px(8.))
                        .overflow_hidden()
                        .child(toolbar)
                        .child(content),
                ),
        )
    }

    fn end_image_viewer_drag(
        &mut self,
        _: &gpui::MouseUpEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(viewer) = &mut self.attachment_panel.viewer
            && viewer.drag.take().is_some()
        {
            cx.notify();
        }
    }

    fn image_viewer_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "escape" if !event.is_held && !modifiers.modified() => {
                self.close_image_viewer(window, cx)
            }
            "left" if !modifiers.modified() => self.move_image_viewer(-1, cx),
            "right" if !modifiers.modified() => self.move_image_viewer(1, cx),
            "tab" if !modifiers.alt && !modifiers.control && !modifiers.platform => {}
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn message_image_viewer_preserves_reading_position(cx: &mut gpui::TestAppContext) {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        use serde_json::json;
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(160, 100)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let mut snapshot = crate::data::Snapshot::fixture().column_catalog();
        let mut history: Vec<_> = (0..32).map(|i| json!({
            "role": if i % 2 == 0 { "user" } else { "assistant" },
            "entryId": format!("item-{i}"), "content": "A long line of text that wraps when the inspector opens. ".repeat(10)
        })).collect();
        history.push(json!({"role":"user","entryId":"image","content":[
            {"type":"image","mimeType":"image/png","data":STANDARD.encode(png.into_inner())}
        ]}));
        history
            .push(json!({"role":"assistant","entryId":"end","content":"Last message\n".repeat(9)}));
        snapshot.history = Arc::new(history);
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::updates::Updates::initialize(vec![], cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                let mut shell = Shell::new(snapshot, None, window.appearance(), cx);
                shell.layout.overview_open = false;
                shell
            });
            crate::prepare_node_view(&view, window, cx, false);
            crate::Workbench::root(view, window, cx)
        });
        cx.simulate_resize(size(px(1440.), px(960.)));
        cx.run_until_parked();
        let shell = cx.update(|window, cx| {
            crate::Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active()
        });
        let scroll = cx.update(|_, cx| shell.read(cx).transcript.scroll.clone());
        assert!(scroll.max_offset().height > scroll.bounds().size.height);
        for (distance, close) in [
            (px(0.), "escape"),
            (px(180.), "backdrop"),
            (px(180.), "button"),
        ] {
            cx.update(|_, cx| {
                shell.update(cx, |shell, cx| {
                    shell
                        .transcript
                        .reading
                        .scroll_to(&scroll, distance - scroll.max_offset().height);
                    shell.repaint_transcript(cx);
                })
            });
            cx.run_until_parked();
            let position = || {
                (
                    scroll.bounds().size,
                    scroll.max_offset().height,
                    scroll.offset().y,
                )
            };
            let before = position();
            let thumbnail = cx
                .debug_bounds("attachment-image")
                .expect("message thumbnail");
            assert!(
                scroll.bounds().contains(&thumbnail.center()),
                "{thumbnail:?} {before:?}"
            );
            cx.simulate_click(thumbnail.center(), Default::default());
            cx.run_until_parked();
            let stage = cx.debug_bounds("image-viewer-stage").unwrap();
            let during = position();
            cx.update(|_, cx| assert!(!shell.read(cx).browser_surface_available()));
            cx.simulate_event(gpui::ScrollWheelEvent {
                position: stage.center(),
                delta: gpui::ScrollDelta::Pixels(point(px(0.), px(120.))),
                ..Default::default()
            });
            cx.run_until_parked();
            assert_eq!(position(), before, "zoom must not scroll the conversation");
            match close {
                "escape" => cx.simulate_keystrokes("escape"),
                "button" => {
                    let button = cx.debug_bounds("image-viewer-close").unwrap();
                    cx.simulate_click(button.center(), Default::default());
                }
                _ => cx.simulate_click(point(px(15.), px(120.)), Default::default()),
            }
            cx.run_until_parked();
            cx.update(|_, cx| {
                let shell = shell.read(cx);
                assert!(shell.attachment_panel.viewer.is_none());
                assert!(shell.browser_surface_available());
                assert!(!shell.desktop_inspector_open());
                assert_eq!(shell.transcript.reading.later_content(), distance > px(0.));
            });
            assert_eq!(position(), before, "after close, during preview {during:?}");
            assert_eq!(
                during, before,
                "opening an image must not reflow the conversation"
            );
            assert_eq!(cx.debug_bounds("attachment-image").unwrap(), thumbnail);
        }
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn viewer_zooms_and_switches_images_and_escape_closes_it(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::updates::Updates::initialize(vec![], cx);
        });
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| {
                Shell::new(
                    crate::data::Snapshot::fixture(),
                    None,
                    window.appearance(),
                    cx,
                )
            });
            crate::prepare_node_view(&view, window, cx, false);
            crate::Workbench::root(view, window, cx)
        });
        cx.simulate_resize(size(px(1024.), px(768.)));
        let raster = Arc::new(RenderImage::new([image::Frame::new(
            image::RgbaImage::new(600, 400),
        )]));
        let first = raster.clone();
        let second = raster.clone();
        let entries = Arc::from([
            ImageEntry::new("first.png".into(), move || Some(first.clone())),
            ImageEntry::new("second.png".into(), move || Some(second.clone())),
        ]);
        let shell = cx.update(|window, cx| {
            let shell = crate::Workbench::from_window(window, cx)
                .unwrap()
                .read(cx)
                .active();
            shell.update(cx, |shell, cx| {
                shell.open_image_viewer(entries, 0, raster, window, cx);
            });
            shell
        });
        cx.run_until_parked();
        let stage = cx.debug_bounds("image-viewer-stage").unwrap();
        let original = cx.debug_bounds("image-viewer-raster").unwrap();
        cx.simulate_mouse_move(stage.center(), None, Default::default());
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: stage.center(),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(120.))),
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("image-viewer-raster").unwrap().size.width > original.size.width);
        cx.simulate_keystrokes("right");
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(
                shell
                    .read(cx)
                    .attachment_panel
                    .viewer
                    .as_ref()
                    .unwrap()
                    .index,
                1
            );
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        // GPUI's debug selector bounds can still contain an unmounted element.
        cx.update(|_, cx| assert!(shell.read(cx).attachment_panel.viewer.is_none()));
    }

    #[test]
    fn zoom_and_drag_respect_the_viewport_and_fit_resets_the_image() {
        let stage = Bounds::new(point(px(32.), px(72.)), size(px(300.), px(200.)));
        let image = size(px(800.), px(400.));
        let mut transform = Transform::default();
        assert_eq!(
            transform.bounds(stage, image).size,
            size(px(300.), px(150.))
        );
        transform.toggle();
        assert_eq!(transform.bounds(stage, image).size, image);
        transform.pan(stage, image, point(px(800.), px(-800.)));
        let bounds = transform.bounds(stage, image);
        assert_eq!(bounds.left(), stage.left());
        assert_eq!(bounds.bottom(), stage.bottom());
        transform.zoom(stage, image, stage.center(), 120.);
        assert!(transform.bounds(stage, image).size.width > image.width);
        transform.toggle();
        assert_eq!(transform.bounds(stage, image).center(), stage.center());
        assert_eq!(
            transform.bounds(stage, image).size,
            size(px(300.), px(150.))
        );
    }
}
