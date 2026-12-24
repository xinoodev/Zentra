//! Zentra settings and layout editor.
//!
//! This is a separate executable so the background window manager never has
//! to load GPUI, its renderer, or its UI resources.

use gpui::{
    App, Bounds, Context, Render, SharedString, Window, WindowBounds, WindowOptions,
    div, prelude::*, px, rgb, size,
};
use gpui_platform::application;

struct ZentraUi {
    selected_layout: SharedString,
}

impl Render for ZentraUi {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let zone = |number: &str, title: &str, subtitle: &str| {
            div()
                .flex()
                .flex_col()
                .justify_center()
                .items_center()
                .gap_2()
                .rounded_lg()
                .border_1()
                .border_color(rgb(0x3B526D))
                .bg(rgb(0x172638))
                .text_color(rgb(0xE8F0FA))
                .child(div().text_2xl().child(number.to_string()))
                .child(div().text_sm().child(title.to_string()))
                .child(div().text_xs().text_color(rgb(0x9FB0C4)).child(subtitle.to_string()))
                .flex_1()
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x0D1520))
            .text_color(rgb(0xE8F0FA))
            .p_6()
            .gap_5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_2xl().child("Zentra"))
                            .child(div().text_sm().text_color(rgb(0x91A3B8)).child("Window layouts, without the overhead")),
                    )
                    .child(
                        div()
                            .rounded_md()
                            .bg(rgb(0x203A54))
                            .px_3()
                            .py_2()
                            .text_sm()
                            .child("Settings preview"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().text_base().child("Layouts"))
                    .child(div().text_sm().text_color(rgb(0x91A3B8)).child("/"))
                    .child(div().text_sm().text_color(rgb(0x91A3B8)).child(self.selected_layout.clone())),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .gap_3()
                    .min_h(px(250.0))
                    .child(zone("01", "Left", "50% width"))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .gap_3()
                            .child(zone("02", "Top right", "50% height"))
                            .child(zone("03", "Bottom right", "50% height")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_sm().child("Two-column + split layout"))
                            .child(div().text_xs().text_color(rgb(0x91A3B8)).child("Preview only · zone editing is the next UI milestone")),
                    )
                    .child(
                        div()
                            .rounded_md()
                            .bg(rgb(0x2563A6))
                            .px_4()
                            .py_2()
                            .text_sm()
                            
                            .child("New layout"),
                    ),
            )
    }
}

fn main() {
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(900.0), px(620.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|_| ZentraUi {
                    selected_layout: "Desktop · Primary monitor".into(),
                })
            },
        )
        .expect("failed to open Zentra settings window");
        cx.activate(true);
    });
}
