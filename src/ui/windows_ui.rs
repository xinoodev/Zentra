use gpui::{App, Bounds, Context, Render, SharedString, Window, WindowBounds, WindowOptions, div, prelude::*, px, relative, rgb, size, TaskExt};
use gpui_platform::application;

use crate::config::{Modifier, MouseButton, Settings};
use crate::zones::layout::Layout;

struct ZentraUi {
    settings: Settings,
    layouts: Vec<Layout>,
    gesture: SharedString,
    config_path: SharedString,
    /// Layout chosen in the picker; it becomes active only when saved.
    selected: String,
    tab: LayoutTab,
    status: SharedString,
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

        div().id("root").size_full().overflow_y_scroll().bg(rgb(0x0D1520)).text_color(rgb(0xE8F0FA)).child(div().flex().flex_col().p_6().gap_4()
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
            .child(div().text_xs().text_color(rgb(0x91A3B8)).child("Gesture and overlay editing are not yet exposed in this build.")))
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
            config_path: config_path.clone(),             selected: selected.clone(), tab: LayoutTab::Default, status: "".into(),
        })).detach_and_log_err(cx);
        cx.activate(true);
    });
}
