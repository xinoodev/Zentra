use gpui::{App, Bounds, Context, Render, SharedString, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size, TaskExt};
use gpui_platform::application;

use crate::config::{Modifier, MouseButton, Settings};

struct ZentraUi {
    gesture: SharedString,
    layout: SharedString,
    config_path: SharedString,
}

impl Render for ZentraUi {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let zone = |number: &str, title: &str| {
            div().flex().flex_col().justify_center().items_center().gap_2()
                .rounded_lg().border_1().border_color(rgb(0x3B526D)).bg(rgb(0x172638))
                .text_color(rgb(0xE8F0FA)).child(div().text_2xl().child(number.to_string()))
                .child(div().text_sm().child(title.to_string())).flex_1()
        };
        div().size_full().flex().flex_col().bg(rgb(0x0D1520)).text_color(rgb(0xE8F0FA)).p_6().gap_4()
            .child(div().flex().items_center().justify_between()
                .child(div().flex().flex_col().gap_1()
                    .child(div().text_2xl().child("Zentra"))
                    .child(div().text_sm().text_color(rgb(0x91A3B8)).child("Native window zoning for Windows")))
                .child(div().rounded_md().bg(rgb(0x203A54)).px_3().py_2().text_sm().child("Single process")))
            .child(div().text_base().child("Activation gesture"))
            .child(div().rounded_md().bg(rgb(0x172638)).p_4().flex().flex_col().gap_2()
                .child(div().text_lg().child(self.gesture.clone()))
                .child(div().text_sm().text_color(rgb(0x91A3B8)).child("Hold the modifier and mouse button, move the window, then release to snap.")))
            .child(div().text_base().child("Active layout"))
            .child(div().flex().flex_1().gap_3().min_h(px(210.0))
                .child(zone("01", "Left · 50%"))
                .child(zone("02", "Right · 50%")))
            .child(div().rounded_md().bg(rgb(0x172638)).p_4().flex().flex_col().gap_2()
                .child(div().text_sm().child(self.layout.clone()))
                .child(div().text_xs().text_color(rgb(0x91A3B8)).child("Settings file"))
                .child(div().text_xs().text_color(rgb(0x9FB0C4)).child(self.config_path.clone())))
            .child(div().text_xs().text_color(rgb(0x91A3B8)).child("Gesture editing and live overlay controls are not yet exposed in this build."))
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
    let layout: SharedString = layouts.iter().find(|layout| layout.id == settings.active_layout)
        .or_else(|| layouts.first()).map(|layout| layout.name.clone())
        .unwrap_or_else(|| "Two columns".into()).into();
    let config_path: SharedString = config_path.into();
    application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(760.0), px(560.0)), cx);
        cx.open_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        }, move |_, cx| cx.new(|_| ZentraUi {
            gesture: gesture.clone(), layout: layout.clone(), config_path: config_path.clone(),
        })).detach_and_log_err(cx);
        cx.activate(true);
    });
}
