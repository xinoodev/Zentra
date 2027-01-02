//! Fullscreen visual layout editor: a transparent popup drawn over the primary monitor.

use gpui::{App, Bounds, Context, FocusHandle, KeyDownEvent, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, Task, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, prelude::*, px, relative, rgb, rgba, size, TaskExt};
use gpui::MouseButton as GpuiMouseButton;

use crate::config::{Settings, Spacing};
use crate::geometry::{NormalizedRect, Rect};
use crate::platform::windows::{monitors, zone_target};
use crate::ui::windows_ui::{new_layout_id, CARET_BLINK_INTERVAL};
use crate::zones::editor::{self, SplitAxis};
use crate::zones::layout::Layout;

/// Guide positions (normalized) that drags snap to.
const GUIDES: [f32; 3] = [0.25, 0.5, 0.75];
const SNAP_TOLERANCE: f32 = 0.015;
/// Distance (normalized) within which the pointer grabs a divider.
const DIVIDER_GRAB_TOLERANCE: f32 = 0.02;
const RESIZE_STEP: f32 = 0.05;
const EDGE_EPSILON: f32 = 1e-4;
const MAX_NAME_CHARS: usize = 40;
/// Step and upper bound for the gap and margin controls; `validate_fields` caps both at 200.
const SPACING_STEP: i32 = 1;
const MAX_SPACING: i32 = 200;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum SpacingKind {
    Gap,
    Margin,
}

/// Applies one key press to a gap or margin value: Up/Down step by `SPACING_STEP`, a digit
/// appends to the value, Backspace drops its last digit. Returns `None` for any other key.
pub(super) fn edit_spacing(value: u32, key: &str, key_char: Option<&str>) -> Option<u32> {
    let value = value as i32;
    let next = match key {
        "up" => value + SPACING_STEP,
        "down" => value - SPACING_STEP,
        "backspace" => value / 10,
        _ => {
            let mut chars = key_char?.chars();
            let digit = chars.next()?.to_digit(10)?;
            if chars.next().is_some() {
                return None;
            }
            value * 10 + digit as i32
        }
    };
    Some(next.clamp(0, MAX_SPACING) as u32)
}

/// Snaps a divider position to the nearest guide when it is close enough.
pub fn snap(value: f32) -> f32 {
    GUIDES.iter().copied().find(|guide| (guide - value).abs() <= SNAP_TOLERANCE).unwrap_or(value)
}

/// Callback that receives the settings to persist when the visual editor saves.
type SaveHandler = Box<dyn Fn(Settings, &mut App)>;

/// Opens the visual editor for `existing` (or a new layout). `on_save` receives the updated settings.
pub fn open(cx: &mut App, settings: Settings, existing: Option<String>, on_save: impl Fn(Settings, &mut App) + 'static) {
    let (id, name, zones) = match existing.and_then(|id| settings.layouts.iter().find(|l| l.id == id).cloned()) {
        Some(layout) => (layout.id, layout.name, layout.zones),
        None => (
            new_layout_id(),
            format!("Custom {}", settings.layouts.len() + 1),
            vec![NormalizedRect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 }],
        ),
    };
    let Some(monitor) = monitors::enumerate().into_iter().find(|m| m.is_primary) else { return };
    let display = cx.primary_display();
    let bounds = display.as_ref().map(|d| d.bounds())
        .unwrap_or_else(|| Bounds::centered(None, size(px(1280.0), px(720.0)), cx));
    let screen = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let spacing = settings.spacing_for(&id);
    let (gap, margin) = (spacing.gap, spacing.margin);
    let initial = zones.clone();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        display_id: display.as_ref().map(|d| d.id()),
        ..Default::default()
    };
    let on_save: SaveHandler = Box::new(on_save);
    cx.open_window(options, move |window, cx| {
        let view = cx.new(|cx| VisualEditor {
            id,
            name,
            name_editing: false,
            spacing_focus: None,
            caret_on: true,
            _blink: None,
            settings,
            screen,
            zones,
            initial,
            past: Vec::new(),
            future: Vec::new(),
            selected: Some(0),
            drag: None,
            error: None,
            monitor: monitor.bounds,
            work: monitor.work_area,
            gap,
            margin,
            focus_handle: cx.focus_handle(),
            on_save,
        });
        let focus = view.read(cx).focus_handle.clone();
        window.focus(&focus, cx);
        view
    }).detach_and_log_err(cx);
}

/// Styled toolbar button for the editor: white label, rounded, with a hover state.
fn button(id: &'static str, label: &'static str, primary: bool) -> gpui::Stateful<gpui::Div> {
    div().id(id)
        .rounded_lg().px_4().py_2().text_sm().font_weight(gpui::FontWeight::MEDIUM)
        .cursor_pointer().border_1().border_color(rgb(if primary { 0x6BB6F0 } else { 0x3B526D }))
        .bg(rgb(if primary { 0x2F7FD0 } else { 0x1B2B40 }))
        .text_color(rgb(0xFFFFFF))
        .hover(|style| style.bg(rgb(if primary { 0x4A95E0 } else { 0x2A4060 })))
        .child(label)
}

/// Divider being dragged. `base` keeps the zones from drag start so moves are not cumulative.
struct Drag {
    axis: SplitAxis,
    position: f32,
    current: f32,
    base: Vec<NormalizedRect>,
}

#[derive(Clone, Copy)]
enum Action {
    Split(SplitAxis),
    Remove,
    Nudge { horizontal: bool, delta: f32 },
}

pub struct VisualEditor {
    id: String,
    name: String,
    /// True while keyboard input goes to the layout name instead of the shortcuts.
    name_editing: bool,
    /// Gap or margin value currently receiving arrow and digit keys.
    spacing_focus: Option<SpacingKind>,
    /// Blinking caret shown after the name while it is being edited.
    caret_on: bool,
    /// Drives the caret blink; it is dropped when name editing ends.
    _blink: Option<Task<()>>,
    settings: Settings,
    /// Monitor size in logical pixels.
    screen: (f32, f32),
    zones: Vec<NormalizedRect>,
    /// Layout as it was when the editor opened, used by "Reset".
    initial: Vec<NormalizedRect>,
    /// Earlier states for undo, most recent last.
    past: Vec<Vec<NormalizedRect>>,
    /// States undone and available for redo, most recent last.
    future: Vec<Vec<NormalizedRect>>,
    selected: Option<usize>,

    drag: Option<Drag>,
    error: Option<String>,
    /// Physical pixel bounds of the primary monitor, used to place zones exactly as the overlay does.
    monitor: Rect,
    /// Physical pixel work area (monitor minus taskbar) that zones are normalized against.
    work: Rect,
    /// Pixels between neighbouring windows; saved with the layout.
    gap: u32,
    /// Pixels between the outer windows and the work-area border; saved with the layout.
    margin: u32,
    focus_handle: FocusHandle,
    on_save: SaveHandler,
}

/// Converts a physical pixel rect into `[x, y, width, height]` fractions of the monitor.
fn fraction(monitor: Rect, rect: Rect) -> [f32; 4] {
    let (monitor_w, monitor_h) = (monitor.width() as f32, monitor.height() as f32);
    [
        (rect.left - monitor.left) as f32 / monitor_w,
        (rect.top - monitor.top) as f32 / monitor_h,
        rect.width() as f32 / monitor_w,
        rect.height() as f32 / monitor_h,
    ]
}

const HISTORY_LIMIT: usize = 100;

/// Snaps every divider that is close to a guide onto it, keeping the result valid.
fn auto_align(zones: Vec<NormalizedRect>) -> Vec<NormalizedRect> {
    let mut aligned = zones.clone();
    for divider in editor::dividers(&zones) {
        let target = snap(divider.position);
        if (target - divider.position).abs() < f32::EPSILON {
            continue;
        }
        let candidate = editor::move_divider(&aligned, divider.axis, divider.position, target);
        if editor::validate_tiling(&candidate).is_ok() {
            aligned = candidate;
        }
    }
    aligned
}

impl VisualEditor {
    fn work_fraction(&self) -> [f32; 4] {
        fraction(self.monitor, self.work)
    }

    /// Fractions of the monitor for the window-visible frame of `zone`, plus its size in physical px.
    fn zone_box(&self, zone: NormalizedRect) -> ([f32; 4], i32, i32) {
        match zone_target(zone, self.work, self.gap, self.margin) {
            Some(target) => (fraction(self.monitor, target), target.width(), target.height()),
            None => {
                let [wx, wy, ww, wh] = self.work_fraction();
                ([wx + zone.x * ww, wy + zone.y * wh, zone.width * ww, zone.height * wh], 0, 0)
            }
        }
    }

    /// Maps a window position (logical px, window covers the monitor) to work-area normalized coordinates.
    fn to_normalized(&self, position: Point<Pixels>) -> Option<(f32, f32)> {
        let (screen_w, screen_h) = self.screen;
        let [wx, wy, ww, wh] = self.work_fraction();
        if screen_w <= 0.0 || screen_h <= 0.0 || ww <= 0.0 || wh <= 0.0 {
            return None;
        }
        let fx = f32::from(position.x) / screen_w;
        let fy = f32::from(position.y) / screen_h;
        Some(((fx - wx) / ww, (fy - wy) / wh))
    }

    fn pointer_down(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((nx, ny)) = self.to_normalized(position) else { return };
        let divider = editor::dividers(&self.zones).into_iter().find(|d| match d.axis {
            SplitAxis::LeftRight => (d.position - nx).abs() < DIVIDER_GRAB_TOLERANCE && ny >= d.start && ny <= d.end,
            SplitAxis::TopBottom => (d.position - ny).abs() < DIVIDER_GRAB_TOLERANCE && nx >= d.start && nx <= d.end,
        });
        match divider {
            Some(d) => {
                self.drag = Some(Drag { axis: d.axis, position: d.position, current: d.position, base: self.zones.clone() });
            }
            None => {
                self.selected = self.zones.iter().position(|z| {
                    nx >= z.x && nx <= z.x + z.width && ny >= z.y && ny <= z.y + z.height
                });
            }
        }
        cx.notify();
    }

    fn pointer_move(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((nx, ny)) = self.to_normalized(position) else { return };
        let Some(drag) = self.drag.as_mut() else { return };
        let raw = if drag.axis == SplitAxis::LeftRight { nx } else { ny };
        let target = snap(raw.clamp(0.0, 1.0));
        let zones = editor::move_divider(&drag.base, drag.axis, drag.position, target);
        drag.current = target;
        // Clamping keeps the layout valid; a rejected move leaves the previous preview in place.
        if editor::validate_tiling(&zones).is_ok() {
            self.zones = zones;
        }
        cx.notify();
    }

    fn push_history(&mut self, before: Vec<NormalizedRect>) {
        self.past.push(before);
        if self.past.len() > HISTORY_LIMIT {
            self.past.remove(0);
        }
        self.future.clear();
    }

    /// Replaces the zones with `zones` and records the previous state for undo.
    fn commit(&mut self, zones: Vec<NormalizedRect>) {
        let before = std::mem::replace(&mut self.zones, zones);
        self.push_history(before);
    }

    fn clamp_selection(&mut self) {
        self.selected = self.selected.filter(|index| *index < self.zones.len());
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(previous) = self.past.pop() {
            self.future.push(std::mem::replace(&mut self.zones, previous));
            self.error = None;
            self.clamp_selection();
        }
        cx.notify();
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        if let Some(next) = self.future.pop() {
            self.past.push(std::mem::replace(&mut self.zones, next));
            self.error = None;
            self.clamp_selection();
        }
        cx.notify();
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        if self.zones != self.initial {
            let initial = self.initial.clone();
            self.commit(initial);
            self.error = None;
            self.clamp_selection();
        }
        cx.notify();
    }

    fn pointer_up(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            if drag.base != self.zones {
                self.push_history(drag.base);
            }
        }
        cx.notify();
    }

    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        let Some(index) = self.selected.filter(|index| *index < self.zones.len()) else {
            self.error = Some("Select a zone first.".into());
            cx.notify();
            return;
        };
        let result = match action {
            Action::Split(axis) => editor::split(&self.zones, index, axis, 0.5),
            Action::Remove => editor::remove(&self.zones, index),
            Action::Nudge { horizontal, delta } => Ok(self.nudged(index, horizontal, delta)),
        };
        match result.and_then(|zones| editor::validate_tiling(&zones).map(|_| zones)) {
            Ok(zones) => {
                self.commit(auto_align(zones));
                self.error = None;
                if matches!(action, Action::Remove) {
                    self.selected = self.zones.len().checked_sub(1).map(|last| index.min(last));
                }
            }
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }

    /// Moves the trailing edge of the zone when it is internal, otherwise the leading edge.
    fn nudged(&self, index: usize, horizontal: bool, delta: f32) -> Vec<NormalizedRect> {
        let zone = self.zones[index];
        let (axis, near, far) = if horizontal {
            (SplitAxis::LeftRight, zone.x, zone.x + zone.width)
        } else {
            (SplitAxis::TopBottom, zone.y, zone.y + zone.height)
        };
        let position = if far < 1.0 - EDGE_EPSILON { far } else { near };
        editor::move_divider(&self.zones, axis, position, position + delta)
    }

    /// Types into the layout name while the name field is focused; Enter or Escape leaves the field.
    fn name_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        match keystroke.key.as_str() {
            "enter" | "escape" => self.stop_name_editing(),
            "backspace" => {
                self.name.pop();
            }
            _ if keystroke.modifiers.control || keystroke.modifiers.alt || keystroke.modifiers.platform => {}
            _ => {
                if let Some(text) = keystroke.key_char.as_ref() {
                    if !text.chars().any(char::is_control) && self.name.chars().count() + text.chars().count() <= MAX_NAME_CHARS {
                        self.name.push_str(text);
                    }
                }
            }
        }
        self.caret_on = true;
        self.error = None;
        cx.notify();
    }

    /// Starts editing the name and blinks the caret until editing stops.
    fn start_name_editing(&mut self, cx: &mut Context<Self>) {
        self.spacing_focus = None;
        self.name_editing = true;
        self.start_blink(cx);
    }

    /// Blinks the caret until `stop_name_editing` or a spacing release drops the task.
    fn start_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_on = true;
        self._blink = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CARET_BLINK_INTERVAL).await;
                let alive = this.update(cx, |this, cx| {
                    this.caret_on = !this.caret_on;
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn stop_name_editing(&mut self) {
        self.name_editing = false;
        self.caret_on = true;
        self._blink = None;
    }

    /// Focuses a gap or margin value so arrows and digits edit it, with a blinking caret.
    fn focus_spacing(&mut self, kind: SpacingKind, cx: &mut Context<Self>) {
        self.stop_name_editing();
        self.spacing_focus = Some(kind);
        self.start_blink(cx);
    }

    /// Edits the focused gap or margin value; Escape releases it.
    fn spacing_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(kind) = self.spacing_focus else { return };
        let keystroke = &event.keystroke;
        if keystroke.key == "escape" {
            self.spacing_focus = None;
            self.stop_name_editing();
        } else if !(keystroke.modifiers.control || keystroke.modifiers.alt || keystroke.modifiers.platform) {
            self.caret_on = true;
            let target = match kind {
                SpacingKind::Gap => &mut self.gap,
                SpacingKind::Margin => &mut self.margin,
            };
            if let Some(value) = edit_spacing(*target, &keystroke.key, keystroke.key_char.as_deref()) {
                *target = value;
            }
        }
        cx.notify();
    }

    /// Clickable gap or margin value; it turns highlighted while arrows and digits edit it.
    fn spacing_value(&self, id: &'static str, label: &'static str, value: u32, kind: SpacingKind, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let focused = self.spacing_focus == Some(kind);
        let caret = if focused && self.caret_on { "|" } else { "" };
        div().id(id)
            .rounded_lg().px_4().py_2().text_sm().font_weight(gpui::FontWeight::MEDIUM)
            .cursor_pointer().border_1().border_color(rgb(if focused { 0x6BB6F0 } else { 0x3B526D }))
            .bg(rgb(if focused { 0x2F7FD0 } else { 0x1B2B40 }))
            .text_color(rgb(0xFFFFFF))
            .child(format!("{label} {value} px{caret}"))
            .on_click(cx.listener(move |this, _, _, cx| this.focus_spacing(kind, cx)))
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            self.error = Some("The layout needs a name.".into());
            cx.notify();
            return;
        }
        if let Err(error) = editor::validate_tiling(&self.zones) {
            self.error = Some(error);
            cx.notify();
            return;
        }
        let layout = Layout {
            id: self.id.clone(),
            name,
            monitor: "primary".into(),
            zones: self.zones.clone(),
        };
        let mut next = self.settings.clone();
        match next.layouts.iter_mut().find(|l| l.id == self.id) {
            Some(slot) => *slot = layout,
            None => next.layouts.push(layout),
        }
        next.active_layout = self.id.clone();
        next.layout_spacing.insert(self.id.clone(), Spacing { gap: self.gap, margin: self.margin });
        (self.on_save)(next, cx);
        window.remove_window();
    }
}

impl Render for VisualEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected;
        let [wx, wy, ww, wh] = self.work_fraction();

        let zone_views = self.zones.iter().enumerate().map(|(index, zone)| {
            let highlighted = selected == Some(index);
            let ([x, y, w, h], width_px, height_px) = self.zone_box(*zone);
            div().absolute()
                .left(relative(x)).top(relative(y))
                .w(relative(w)).h(relative(h))
                .p_2().border_2()
                .border_color(rgb(if highlighted { 0x7CC4FF } else { 0x6A8BB0 }))
                .bg(rgba(if highlighted { 0x4FA3E033 } else { 0x17263C99 }))
                .rounded_md().flex().flex_col().items_center().justify_center().gap_1()
                .text_color(rgb(0xE8F0FA))
                .child(div().text_lg().child(format!("{:02}", index + 1)))
                .child(div().text_xs().text_color(rgb(0x9FB0C4)).child(format!("{width_px} × {height_px} px")))
        }).collect::<Vec<_>>();

        let mut guides = Vec::new();
        for guide in GUIDES {
            let x = wx + guide * ww;
            let y = wy + guide * wh;
            guides.push(div().absolute().top(relative(wy)).h(relative(wh)).left(relative(x)).w(px(1.0)).bg(rgba(0xFFFFFF26)));
            guides.push(div().absolute().left(relative(wx)).w(relative(ww)).top(relative(y)).h(px(1.0)).bg(rgba(0xFFFFFF26)));
        }
        if let Some(drag) = self.drag.as_ref() {
            guides.push(match drag.axis {
                SplitAxis::LeftRight => div().absolute().top(relative(wy)).h(relative(wh)).left(relative(wx + drag.current * ww)).w(px(2.0)).bg(rgb(0x4FA3E0)),
                SplitAxis::TopBottom => div().absolute().left(relative(wx)).w(relative(ww)).top(relative(wy + drag.current * wh)).h(px(2.0)).bg(rgb(0x4FA3E0)),
            });
        }

        let name_label = if self.name_editing {
            format!("{}{}", self.name, if self.caret_on { "|" } else { "" })
        } else {
            self.name.clone()
        };
        let header = div().absolute().top(px(16.0)).left(px(48.0)).flex().flex_col().gap_1()
            .child(div().text_lg().font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(0xFFFFFF)).child("Visual editor"))
            .child(div().id("vz-name").flex().gap_2().text_sm().cursor_pointer()
                .child(div().text_color(rgb(0xC5D3E3)).child("Layout name:"))
                .child(div().text_color(rgb(0xFFFFFF)).child(name_label))
                .child(div().text_color(rgb(if self.name_editing { 0x6BB6F0 } else { 0x8FA3B8 }))
                    .child(if self.name_editing { "(press Enter to finish)" } else { "(click to edit)" }))
                .on_click(cx.listener(|this, _, _, cx| {
                    if !this.name_editing { this.start_name_editing(cx); }
                })))
            .child(div().text_xs().text_color(rgb(0xC5D3E3))
            .child("Click a zone to select it · Drag a divider to move it · Ctrl+Z / Ctrl+Y undo and redo · Delete removes the zone · Esc closes"));

        let toolbar = div().absolute().left_0().right_0().bottom(relative(1.0 - wy - wh)).mb(px(20.0)).flex().flex_col().items_center().gap_2()
            .children(self.error.clone().map(|error| div().text_sm().text_color(rgb(0xF2A65A)).child(error)))
            .child(div().flex().flex_wrap().justify_center().items_center().gap_2()
                .child(self.spacing_value("vz-gap", "Gap", self.gap, SpacingKind::Gap, cx))
                .child(self.spacing_value("vz-margin", "Margin", self.margin, SpacingKind::Margin, cx))                .child(button("vz-split-lr", "Split left/right", false)
                    .on_click(cx.listener(|this, _, _, cx| this.act(Action::Split(SplitAxis::LeftRight), cx))))
                .child(button("vz-split-tb", "Split top/bottom", false)
                    .on_click(cx.listener(|this, _, _, cx| this.act(Action::Split(SplitAxis::TopBottom), cx))))
                .child(button("vz-remove", "Delete zone", false)
                    .on_click(cx.listener(|this, _, _, cx| this.act(Action::Remove, cx))))
                .child(button("vz-wider", "Wider", false)
                    .on_click(cx.listener(|this, _, _, cx| this.act(Action::Nudge { horizontal: true, delta: RESIZE_STEP }, cx))))
                .child(button("vz-narrower", "Narrower", false)
                    .on_click(cx.listener(|this, _, _, cx| this.act(Action::Nudge { horizontal: true, delta: -RESIZE_STEP }, cx))))
                .child(button("vz-taller", "Taller", false)
                    .on_click(cx.listener(|this, _, _, cx| this.act(Action::Nudge { horizontal: false, delta: RESIZE_STEP }, cx))))
                .child(button("vz-shorter", "Shorter", false)
                    .on_click(cx.listener(|this, _, _, cx| this.act(Action::Nudge { horizontal: false, delta: -RESIZE_STEP }, cx))))
                .child(button("vz-undo", "Undo", false)
                    .on_click(cx.listener(|this, _, _, cx| this.undo(cx))))
                .child(button("vz-redo", "Redo", false)
                    .on_click(cx.listener(|this, _, _, cx| this.redo(cx))))
                .child(button("vz-reset", "Reset", false)
                    .on_click(cx.listener(|this, _, _, cx| this.reset(cx))))
                .child(button("vz-save", "Save layout", true)
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))))
                .child(button("vz-cancel", "Cancel", false)
                    .on_click(cx.listener(|_, _, window, _| window.remove_window()))));

        div().size_full().relative()
            .track_focus(&self.focus_handle)
            .bg(rgba(0x05080FE0))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let modifiers = event.keystroke.modifiers;
                if this.spacing_focus.is_some() {
                    this.spacing_key(event, cx);
                    return;
                }
                if this.name_editing {
                    this.name_key(event, cx);
                    return;
                }
                match event.keystroke.key.as_str() {
                    "escape" => window.remove_window(),
                    "delete" | "backspace" => this.act(Action::Remove, cx),
                    "z" if modifiers.control && modifiers.shift => this.redo(cx),
                    "z" if modifiers.control => this.undo(cx),
                    "y" if modifiers.control => this.redo(cx),
                    _ => {}
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.pointer_move(event.position, cx)))
            .on_mouse_up(GpuiMouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.pointer_up(cx)))
            .child(div().absolute().top(px(4.0)).left(px(2.0)).right(px(2.0)).bottom(px(2.0))
                .on_mouse_down(GpuiMouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.spacing_focus = None;
                    this.pointer_down(event.position, cx)
                }))
                .children(zone_views)
                .children(guides))
            .child(header)
            .child(toolbar)
    }
}

#[cfg(test)]
mod tests {
    use super::{auto_align, edit_spacing, snap};
    use crate::geometry::NormalizedRect;

    #[test]
    fn edits_spacing_from_arrows_digits_and_backspace() {
        assert_eq!(edit_spacing(10, "up", None), Some(11));
        assert_eq!(edit_spacing(0, "down", None), Some(0));
        assert_eq!(edit_spacing(200, "up", None), Some(200));
        assert_eq!(edit_spacing(4, "5", Some("5")), Some(45));
        assert_eq!(edit_spacing(45, "backspace", None), Some(4));
        assert_eq!(edit_spacing(15, "9", Some("9")), Some(159));
        assert_eq!(edit_spacing(150, "9", Some("9")), Some(200));
        assert_eq!(edit_spacing(10, "a", Some("a")), None);
        assert_eq!(edit_spacing(10, "enter", None), None);
    }

    #[test]
    fn snaps_only_near_guides() {
        assert_eq!(snap(0.51), 0.5);
        assert_eq!(snap(0.74), 0.75);
        assert_eq!(snap(0.7), 0.7);
        assert_eq!(snap(0.4), 0.4);
    }

    #[test]
    fn auto_align_moves_near_divider_onto_guide() {
        let zones = vec![
            NormalizedRect { x: 0.0, y: 0.0, width: 0.51, height: 1.0 },
            NormalizedRect { x: 0.51, y: 0.0, width: 0.49, height: 1.0 },
        ];
        let aligned = auto_align(zones);
        assert!((aligned[0].width - 0.5).abs() < 1e-6);
        assert!((aligned[1].x - 0.5).abs() < 1e-6);
    }
}
