use std::time::{Duration, Instant};

use gpui::{App, Bounds, Context, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render, ScrollEvent, ScrollHandle, SharedString, Window, WindowBounds, WindowOptions, div, point, prelude::*, px, relative, rgb, size, TaskExt};
use gpui::MouseButton as GpuiMouseButton;
use gpui_platform::application;

use crate::config::{Modifier, MouseButton, Settings};
use crate::zones::layout::Layout;

const SCROLLBAR_MIN_THUMB: f32 = 32.0;
const SMOOTH_SCROLL_FRAME: Duration = Duration::from_millis(8);
/// Time constant (ms) of the exponential ease: roughly 63% of the distance is covered after this time.
const SMOOTH_SCROLL_TIME_CONSTANT_MS: f32 = 60.0;
/// Pixels per wheel line when the device reports lines instead of pixels.
const WHEEL_LINE_HEIGHT: f32 = 40.0;

struct ZentraUi {
    settings: Settings,
    layouts: Vec<Layout>,
    gesture: SharedString,
    config_path: SharedString,
    /// Layout chosen in the picker; it becomes active only when saved.
    selected: String,
    tab: LayoutTab,
    status: SharedString,
    scroll: ScrollHandle,
    /// Pointer y and scroll offset y at the moment the scrollbar thumb was grabbed.
    thumb_drag: Option<(f32, f32)>,
    /// Offset y that the smooth scroll is easing towards; `None` when idle.
    smooth_target: Option<f32>,
    smooth_running: bool,
    smooth_last_step: Option<Instant>,
}


/// Returns (track height, thumb height, maximum scroll distance), all in pixels.
fn scroll_metrics(scroll: &ScrollHandle) -> (f32, f32, f32) {
    let track = f32::from(scroll.bounds().size.height);
    let max = f32::from(scroll.max_offset().y);
    let content = track + max;
    let thumb = if content > 0.0 {
        (track * track / content).clamp(SCROLLBAR_MIN_THUMB.min(track), track)
    } else {
        track
    };
    (track, thumb, max)
}

#[derive(Clone, Copy, PartialEq)]
enum LayoutTab {
    Default,
    Custom,
}

impl ZentraUi {
    fn set_tab(&mut self, tab: LayoutTab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    fn select(&mut self, id: String, cx: &mut Context<Self>) {
        self.selected = id;
        self.status = "".into();
        cx.notify();
    }

    fn drag_thumb(&mut self, pointer_y: f32, cx: &mut Context<Self>) {
        let Some((start_y, start_offset)) = self.thumb_drag else { return };
        let (track, thumb, max) = scroll_metrics(&self.scroll);
        if max <= 0.0 {
            return;
        }
        let travel = (track - thumb).max(1.0);
        let offset = (start_offset - (pointer_y - start_y) * max / travel).clamp(-max, 0.0);
        self.scroll.set_offset(point(px(0.0), px(offset)));
        cx.notify();
    }

    fn scroll_wheel(&mut self, delta_y: f32, cx: &mut Context<Self>) {
        let (_, _, max) = scroll_metrics(&self.scroll);
        let base = self.smooth_target.unwrap_or_else(|| f32::from(self.scroll.offset().y));
        self.smooth_target = Some((base + delta_y).clamp(-max, 0.0));
        if !self.smooth_running {
            self.smooth_running = true;
            self.smooth_last_step = Some(Instant::now());
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(SMOOTH_SCROLL_FRAME).await;
                    let keep_going = this.update(cx, |this, cx| this.smooth_scroll_step(cx)).unwrap_or(false);
                    if !keep_going {
                        break;
                    }
                }
            }).detach();
        }
    }

    /// Advances the smooth scroll by one frame; returns `true` while it still has to run.
    fn smooth_scroll_step(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(target) = self.smooth_target else {
            self.smooth_running = false;
            return false;
        };
        let current = f32::from(self.scroll.offset().y);
        let now = Instant::now();
        let elapsed_ms = self.smooth_last_step.map_or(0.0, |last| (now - last).as_secs_f32() * 1000.0);
        self.smooth_last_step = Some(now);
        let remaining = target - current;
        let next = if remaining.abs() < 0.5 {
            self.smooth_target = None;
            self.smooth_running = false;
            self.smooth_last_step = None;
            target
        } else {
            let ease = 1.0 - (-elapsed_ms / SMOOTH_SCROLL_TIME_CONSTANT_MS).exp();
            current + remaining * ease
        };
        self.scroll.set_offset(point(px(0.0), px(next)));
        cx.notify();
        self.smooth_running
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let mut next = self.settings.clone();
        next.active_layout = self.selected.clone();
        self.status = match next.save() {
            Ok(()) => {
                crate::input::windows::update_settings(next.clone());
                self.settings = next;
                "Settings saved.".into()
            }
            Err(error) => format!("Could not save settings: {error}").into(),
        };
        cx.notify();
    }
}

impl Render for ZentraUi {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tab;
        let custom_ids: Vec<String> = self.settings.layouts.iter().map(|layout| layout.id.clone()).collect();
        let buttons = self.layouts.iter()
            .filter(|layout| (tab == LayoutTab::Custom) == custom_ids.contains(&layout.id))
            .map(|layout| {
            let id = layout.id.clone();
            let active = layout.id == self.selected;
            let (base, hover) = if active { (0x2F6FA8, 0x3B82C4) } else { (0x203A54, 0x2C4D6B) };
            div().id(format!("layout-{}", layout.id))
                .rounded_md().px_3().py_2().text_sm().cursor_pointer()
                .bg(rgb(base))
                .hover(|style| style.bg(rgb(hover)))
                .child(layout.name.clone())
                .on_click(cx.listener(move |this, _, _, cx| this.select(id.clone(), cx)))
        }).collect::<Vec<_>>();

        let preview = self.layouts.iter().find(|layout| layout.id == self.selected)
            .or_else(|| self.layouts.first())
            .map(|layout| {
                let zones = layout.zones.iter().enumerate().map(|(index, zone)| {
                    div().absolute()
                        .left(relative(zone.x)).top(relative(zone.y))
                        .w(relative(zone.width)).h(relative(zone.height))
                        .p_1().border_1().border_color(rgb(0x3B526D)).bg(rgb(0x172638))
                        .rounded_md().flex().items_center().justify_center()
                        .text_color(rgb(0xE8F0FA)).child(format!("{:02}", index + 1))
                }).collect::<Vec<_>>();
                div().relative().flex_shrink_0().w_full().h(px(200.0)).rounded_lg().bg(rgb(0x0A111B)).children(zones)
            });

        let dirty = self.selected != self.settings.active_layout;
        let active_name = self.layouts.iter().find(|layout| layout.id == self.settings.active_layout)
            .map(|layout| layout.name.clone()).unwrap_or_default();
        let feedback: SharedString = if dirty { "Unsaved layout change".into() } else { self.status.clone() };

        let (track, thumb, max) = scroll_metrics(&self.scroll);
        let thumb_top = if max > 0.0 {
            (track - thumb).max(0.0) * (-f32::from(self.scroll.offset().y) / max).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let scrollbar = (max > 0.0).then(|| div().absolute().top_0().bottom_0().right_0().w(px(10.0)).rounded_full().bg(rgb(0x101A26))
            .child(div().id("scroll-thumb").absolute().left(px(2.0)).right(px(2.0))
                .top(px(thumb_top)).h(px(thumb)).rounded_full()
                .bg(rgb(0x4A5D74)).hover(|style| style.bg(rgb(0x6B819C))).cursor_pointer()
                .on_mouse_down(GpuiMouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, _| {
                    this.thumb_drag = Some((f32::from(event.position.y), f32::from(this.scroll.offset().y)));
                    this.smooth_target = None;
                }))));

        div().relative().size_full().bg(rgb(0x0D1520)).text_color(rgb(0xE8F0FA))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.drag_thumb(f32::from(event.position.y), cx)))
            .on_mouse_up(GpuiMouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                this.thumb_drag = None;
                cx.notify();
            }))
            .child(div().id("root").size_full().overflow_hidden().track_scroll(&self.scroll)
                .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                    let delta_y = f32::from(event.delta.pixel_delta(px(WHEEL_LINE_HEIGHT)).y);
                    this.scroll_wheel(delta_y, cx);
                }))
                .child(div().flex().flex_col().p_6().gap_4()
            .child(div().flex().items_center().justify_between()
                .child(div().flex().flex_col().gap_1()
                    .child(div().text_2xl().child("Zentra"))
                    .child(div().text_sm().text_color(rgb(0x91A3B8)).child("Native window zoning for Windows")))
                .child(div().rounded_md().bg(rgb(0x203A54)).px_3().py_2().text_sm().child("Single process")))
            .child(div().text_base().child("Activation gesture"))
            .child(div().rounded_md().bg(rgb(0x172638)).p_4().flex().flex_col().gap_2()
                .child(div().text_lg().child(self.gesture.clone()))
                .child(div().text_sm().text_color(rgb(0x91A3B8)).child("Hold the modifier and mouse button, move the window, then release to snap.")))
            .child(div().text_base().child(format!("Layout · active: {active_name}")))
            .child(div().flex().gap_2()
                .child(div().id("tab-default")
                    .rounded_md().px_4().py_2().text_sm().cursor_pointer()
                    .bg(if tab == LayoutTab::Default { rgb(0x2F6FA8) } else { rgb(0x203A54) })
                    .hover(|style| style.bg(rgb(0x3B82C4)))
                    .child("Default")
                    .on_click(cx.listener(|this, _, _, cx| this.set_tab(LayoutTab::Default, cx))))
                .child(div().id("tab-custom")
                    .rounded_md().px_4().py_2().text_sm().cursor_pointer()
                    .bg(if tab == LayoutTab::Custom { rgb(0x2F6FA8) } else { rgb(0x203A54) })
                    .hover(|style| style.bg(rgb(0x3B82C4)))
                    .child("Custom")
                    .on_click(cx.listener(|this, _, _, cx| this.set_tab(LayoutTab::Custom, cx)))))
            .child(div().flex().flex_wrap().gap_2().children(buttons))
            .children((tab == LayoutTab::Custom && custom_ids.is_empty())
                .then(|| div().text_sm().text_color(rgb(0x91A3B8)).child("No custom layouts yet.")))
            .children(preview)
            .child(div().flex().items_center().gap_3()
                .child(div().id("save-settings")
                    .rounded_md().px_4().py_2().text_sm().cursor_pointer()
                    .bg(if dirty { rgb(0x2F6FA8) } else { rgb(0x203A54) })
                    .hover(|style| style.bg(rgb(0x3B82C4)))
                    .child("Save settings")
                    .on_click(cx.listener(|this, _, _, cx| this.save(cx))))
                .child(div().text_sm().text_color(rgb(0x91A3B8)).child(feedback)))
            .child(div().rounded_md().bg(rgb(0x172638)).p_4().flex().flex_col().gap_2()
                .child(div().text_xs().text_color(rgb(0x91A3B8)).child("Settings file"))
                .child(div().text_xs().text_color(rgb(0x9FB0C4)).child(self.config_path.clone())))
            .child(div().text_xs().text_color(rgb(0x91A3B8)).child("Gesture and overlay editing are not yet exposed in this build."))))
            .children(scrollbar)
    }
}

fn gesture_label(settings: &Settings) -> String {
    let modifier = match settings.gesture.modifier {
        Modifier::Shift => "Shift", Modifier::Ctrl => "Ctrl", Modifier::Alt => "Alt",
        Modifier::CtrlShift => "Ctrl + Shift", Modifier::AltShift => "Alt + Shift",
        Modifier::CtrlAlt => "Ctrl + Alt", Modifier::Win => "Win",
    };
    let button = match settings.gesture.mouse_button {
        MouseButton::Left => "Left click", MouseButton::Right => "Right click", MouseButton::Middle => "Middle click",
    };
    format!("{modifier} + {button}")
}

pub fn run(settings: Settings, config_path: String) {
    let gesture: SharedString = gesture_label(&settings).into();
    let layouts = settings.available_layouts();
    let selected = settings.active_layout.clone();
    let config_path: SharedString = config_path.into();
    application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(740.0), px(700.0)), cx);
        cx.open_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        }, move |_, cx| cx.new(|_| ZentraUi {
            settings: settings.clone(), layouts: layouts.clone(), gesture: gesture.clone(),
            config_path: config_path.clone(), selected: selected.clone(), tab: LayoutTab::Default, status: "".into(),
            scroll: ScrollHandle::new(), thumb_drag: None, smooth_target: None, smooth_running: false, smooth_last_step: None,
        })).detach_and_log_err(cx);
        cx.activate(true);
    });
}
