use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{App, Bounds, Context, FocusHandle, KeyDownEvent, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Point, Render, ScrollEvent, ScrollHandle, SharedString, Stateful, Task, Window, WindowBounds, WindowOptions, canvas, div, point, prelude::*, px, relative, rgb, size, TaskExt};
use gpui::MouseButton as GpuiMouseButton;
use gpui_platform::application;

use crate::config::{GestureSettings, MouseButton, Settings, Spacing, VK_CONTROL, VK_SHIFT};
use crate::input::windows as input_windows;
use crate::geometry::{NormalizedRect, Rect};
use crate::platform::windows::{monitors, zone_target};
use crate::ui::zone_editor;
use crate::zones::editor::{self, SplitAxis};
use crate::zones::layout::Layout;

const SCROLLBAR_MIN_THUMB: f32 = 32.0;
/// Distance (normalized) within which the pointer grabs a divider.
const DIVIDER_GRAB_TOLERANCE: f32 = 0.02;
const RESIZE_STEP: f32 = 0.05;
const SMOOTH_SCROLL_FRAME: Duration = Duration::from_millis(8);
/// Time constant (ms) of the exponential ease: roughly 63% of the distance is covered after this time.
const SMOOTH_SCROLL_TIME_CONSTANT_MS: f32 = 60.0;
/// Pixels per wheel line when the device reports lines instead of pixels.
const WHEEL_LINE_HEIGHT: f32 = 40.0;

impl Drop for ZentraUi {
    fn drop(&mut self) {
        // Closing the window mid-recording must not leave the hook capturing keys.
        if self.gesture_recording {
            input_windows::stop_recording();
        }
    }
}

struct ZentraUi {
    settings: Settings,
    layouts: Vec<Layout>,
    /// Result of the last gesture test: what was pressed, and whether it matched the configured gesture.
    gesture_test: Option<String>,
    /// A new gesture is being recorded from the keyboard hook.
    gesture_recording: bool,
    /// Keys captured so far while recording, in press order.
    gesture_draft_keys: Vec<u16>,
    gesture_draft_button: MouseButton,
    _gesture_poll: Option<Task<()>>,
    config_path: SharedString,
    /// Layout chosen in the picker; choosing it also activates and saves it.
    selected: String,
    /// Delete was requested and is waiting for confirmation.
    confirm_delete: bool,
    /// Configuration problems found while loading, shown until dismissed.
    notices: Vec<String>,
    tab: LayoutTab,
    status: SharedString,
    scroll: ScrollHandle,
    /// Pointer y and scroll offset y at the moment the scrollbar thumb was grabbed.
    thumb_drag: Option<(f32, f32)>,
    /// Offset y that the smooth scroll is easing towards; `None` when idle.
    smooth_target: Option<f32>,
    smooth_running: bool,
    smooth_last_step: Option<Instant>,
    /// Layout being created or edited; `None` when not in editing mode.
    editor: Option<Editor>,
    /// Preview origin x, y and size w, h in pixels, written during prepaint.
    preview_rect: Rc<Cell<[f32; 4]>>,
    /// Receives keyboard input while a layout is being renamed.
    focus_handle: FocusHandle,
    /// Receives arrow and digit keys while a gap or margin value is focused.
    spacing_focus_handle: FocusHandle,
    spacing_focus: Option<zone_editor::SpacingKind>,
    /// Drives the caret shown after the focused gap or margin value.
    spacing_caret_on: bool,
    _spacing_blink: Option<Task<()>>,
    rename: Option<Rename>,
}

/// Name being typed for the custom layout `id`.
struct Rename {
    id: String,
    text: String,
    caret_on: bool,
    /// Drives the caret blink; dropping the rename cancels the task.
    _blink: Task<()>,
}

const MAX_LAYOUT_NAME_CHARS: usize = 40;
pub(super) const CARET_BLINK_INTERVAL: Duration = Duration::from_millis(500);
const GESTURE_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Zones being edited, plus the in-progress divider drag.
struct Editor {
    /// `None` for a new layout; otherwise the id of the custom layout being edited.
    id: Option<String>,
    zones: Vec<NormalizedRect>,
    /// Gap and margin of the layout; stored under its id when saved.
    spacing: Spacing,
    selected: Option<usize>,
    drag: Option<DividerDrag>,
    error: Option<String>,
}

/// A divider being dragged; `base` is the zone list at drag start so moves are not cumulative.
struct DividerDrag {
    axis: SplitAxis,
    position: f32,
    base: Vec<NormalizedRect>,
}

#[derive(Clone, Copy)]
enum EditAction {
    Split(SplitAxis),
    Remove,
    /// Resizes the selected zone along x (`horizontal`) or y by `delta`.
    Resize { horizontal: bool, delta: f32 },
    Save,
    Cancel,
}

impl Editor {
    fn new(id: Option<String>, zones: Vec<NormalizedRect>, spacing: Spacing) -> Self {
        Self { id, zones, spacing, selected: Some(0), drag: None, error: None }
    }

    /// Replaces the zones only if the result still tiles the area; otherwise keeps the previous zones.
    fn replace(&mut self, result: Result<Vec<NormalizedRect>, String>) {
        match result.and_then(|zones| editor::validate_tiling(&zones).map(|_| zones)) {
            Ok(zones) => {
                self.zones = zones;
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn apply(&mut self, action: EditAction) {
        let Some(index) = self.selected.filter(|index| *index < self.zones.len()) else {
            self.error = Some("select a zone first".into());
            return;
        };
        match action {
            EditAction::Split(axis) => {
                let result = editor::split(&self.zones, index, axis, 0.5);
                self.replace(result);
            }
            EditAction::Remove => {
                let result = editor::remove(&self.zones, index);
                let ok = result.is_ok();
                self.replace(result);
                if ok {
                    self.selected = Some(index.min(self.zones.len() - 1));
                }
            }
            EditAction::Resize { horizontal, delta } => {
                let zone = self.zones[index];
                let (axis, near, far) = if horizontal {
                    (SplitAxis::LeftRight, zone.x, zone.x + zone.width)
                } else {
                    (SplitAxis::TopBottom, zone.y, zone.y + zone.height)
                };
                // Move the trailing edge when it is internal; otherwise move the leading edge.
                let zones = if far < 1.0 - 1e-4 {
                    editor::move_divider(&self.zones, axis, far, far + delta)
                } else {
                    editor::move_divider(&self.zones, axis, near, near - delta)
                };
                self.replace(Ok(zones));
            }
            EditAction::Save | EditAction::Cancel => {}
        }
    }
}

pub(super) fn button(id: &'static str, label: &'static str, primary: bool) -> Stateful<gpui::Div> {
    div().id(id)
        .rounded_md().px_3().py_2().text_sm().cursor_pointer()
        .bg(if primary { rgb(0x2F6FA8) } else { rgb(0x203A54) })
        .hover(|style| style.bg(rgb(0x3B82C4)))
        .child(label)
}

/// Unique id for a custom layout, based on the current time.
pub(super) fn new_layout_id() -> String {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    format!("custom-{millis}")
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

/// Work area of the primary monitor, used to scale the preview to real pixels.
fn primary_work_area() -> Rect {
    monitors::enumerate().into_iter().find(|m| m.is_primary)
        .map(|m| m.work_area)
        .unwrap_or(Rect { left: 0, top: 0, right: 1920, bottom: 1080 })
}

/// Fractions `[x, y, width, height]` of the work area that `zone` occupies once gap and margin apply.
fn preview_fraction(zone: NormalizedRect, work: Rect, gap: u32, margin: u32) -> [f32; 4] {
    match zone_target(zone, work, gap, margin) {
        Some(target) => {
            let (ww, wh) = (work.width() as f32, work.height() as f32);
            [
                (target.left - work.left) as f32 / ww,
                (target.top - work.top) as f32 / wh,
                target.width() as f32 / ww,
                target.height() as f32 / wh,
            ]
        }
        None => [zone.x, zone.y, zone.width, zone.height],
    }
}

/// Small preview of a layout: each zone is drawn at its relative position.
fn thumbnail(zones: &[NormalizedRect], width: f32, height: f32) -> gpui::Div {
    div().relative().flex_shrink_0().w(px(width)).h(px(height)).rounded_sm().bg(rgb(0x0A111B))
        .children(zones.iter().map(|zone| {
            div().absolute()
                .left(relative(zone.x)).top(relative(zone.y))
                .w(relative(zone.width)).h(relative(zone.height))
                .border_1().border_color(rgb(0x3B526D)).bg(rgb(0x172638))
        }))
}

impl ZentraUi {
    fn set_tab(&mut self, tab: LayoutTab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.editor = None;
        self.confirm_delete = false;
        cx.notify();
    }

    fn to_normalized(&self, position: Point<gpui::Pixels>) -> Option<(f32, f32)> {
        let [x, y, w, h] = self.preview_rect.get();
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        Some(((f32::from(position.x) - x) / w, (f32::from(position.y) - y) / h))
    }

    /// Selects the zone under the pointer, or starts dragging the divider under it.
    fn preview_down(&mut self, position: Point<gpui::Pixels>, cx: &mut Context<Self>) {
        let Some((nx, ny)) = self.to_normalized(position) else { return };
        let Some(ed) = self.editor.as_mut() else { return };
        let divider = editor::dividers(&ed.zones).into_iter().find(|d| match d.axis {
            SplitAxis::LeftRight => (d.position - nx).abs() < DIVIDER_GRAB_TOLERANCE && ny >= d.start && ny <= d.end,
            SplitAxis::TopBottom => (d.position - ny).abs() < DIVIDER_GRAB_TOLERANCE && nx >= d.start && nx <= d.end,
        });
        if let Some(d) = divider {
            ed.drag = Some(DividerDrag { axis: d.axis, position: d.position, base: ed.zones.clone() });
        } else {
            ed.selected = ed.zones.iter().position(|z| {
                nx >= z.x && nx <= z.x + z.width && ny >= z.y && ny <= z.y + z.height
            });
        }
        cx.notify();
    }

    fn pointer_move(&mut self, position: Point<gpui::Pixels>, cx: &mut Context<Self>) {
        self.drag_thumb(f32::from(position.y), cx);
        let Some((nx, ny)) = self.to_normalized(position) else { return };
        let Some(ed) = self.editor.as_mut() else { return };
        let Some(drag) = ed.drag.as_ref() else { return };
        let target = if drag.axis == SplitAxis::LeftRight { nx } else { ny };
        let zones = editor::move_divider(&drag.base, drag.axis, drag.position, target);
        // Clamping keeps the layout valid; this guards against edges that do not line up exactly.
        if editor::validate_tiling(&zones).is_ok() {
            ed.zones = zones;
        }
        cx.notify();
    }

    fn pointer_up(&mut self, cx: &mut Context<Self>) {
        self.thumb_drag = None;
        if let Some(ed) = self.editor.as_mut() {
            ed.drag = None;
        }
        cx.notify();
    }

    fn open_editor(&mut self, existing: Option<String>, cx: &mut Context<Self>) {
        self.editor = Some(match existing {
            Some(id) => {
                let zones = self.settings.layouts.iter().find(|l| l.id == id).map(|l| l.zones.clone()).unwrap_or_default();
                let spacing = self.settings.spacing_for(&id);
                Editor::new(Some(id), zones, spacing)
            }
            None => Editor::new(None, vec![NormalizedRect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 }], Spacing::default()),
        });
        cx.notify();
    }

    /// Opens the fullscreen visual editor; the saved settings are applied through `apply_visual_save`.
    fn open_visual_editor(&mut self, existing: Option<String>, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        zone_editor::open(cx, self.settings.clone(), existing, move |next, cx| {
            let _ = weak.update(cx, |this, cx| this.apply_visual_save(next, cx));
        });
    }

    fn apply_visual_save(&mut self, next: Settings, cx: &mut Context<Self>) {
        let id = next.active_layout.clone();
        let result = self.commit(next);
        if result.is_ok() {
            self.selected = id;
            self.tab = LayoutTab::Custom;
        }
        self.set_status(result, "Layout saved and applied.", "Could not save layout", cx);
    }

    fn edit_action(&mut self, action: EditAction, cx: &mut Context<Self>) {
        match action {
            EditAction::Save => self.save_layout(cx),
            EditAction::Cancel => {
                self.editor = None;
                cx.notify();
            }
            other => {
                if let Some(ed) = self.editor.as_mut() {
                    ed.apply(other);
                }
                cx.notify();
            }
        }
    }

    fn save_layout(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = self.editor.as_mut() else { return };
        if let Err(error) = editor::validate_tiling(&ed.zones) {
            ed.error = Some(error);
            cx.notify();
            return;
        }
        let id = ed.id.clone().unwrap_or_else(new_layout_id);
        let name = self.settings.layouts.iter().find(|l| l.id == id).map(|l| l.name.clone())
            .unwrap_or_else(|| format!("Custom {}", self.settings.layouts.len() + 1));
        let layout = Layout { id: id.clone(), name, monitor: "primary".into(), zones: ed.zones.clone() };

        let mut next = self.settings.clone();
        next.layout_spacing.insert(id.clone(), ed.spacing);
        match next.layouts.iter_mut().find(|l| l.id == id) {
            Some(slot) => *slot = layout,
            None => next.layouts.push(layout),
        }
        next.active_layout = id.clone();
        match self.commit(next) {
            Ok(()) => {
                self.selected = id;
                self.tab = LayoutTab::Custom;
                self.editor = None;
                self.status = "Layout saved and applied.".into();
            }
            Err(error) => {
                if let Some(ed) = self.editor.as_mut() {
                    ed.error = Some(format!("Could not save layout: {error}"));
                }
            }
        }
        cx.notify();
    }

    /// Persists `next` and applies it live. Only the caller decides what the UI shows afterwards.
    fn commit(&mut self, next: Settings) -> Result<(), String> {
        next.save().map_err(|error| error.to_string())?;
        crate::input::windows::update_settings(next.clone());
        self.layouts = next.available_layouts();
        self.settings = next;
        Ok(())
    }

    /// Gap and margin controls. They edit the custom layout open in the editor, otherwise the selected layout.
    fn spacing_controls(&self, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let spacing = self.spacing_target();
        div().id("spacing-controls").flex().flex_wrap().items_center().gap_2()
            .track_focus(&self.spacing_focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.spacing_key(event, cx)))
            .child(self.spacing_value("spacing-gap", "Gap", spacing.gap, zone_editor::SpacingKind::Gap, cx))
            .child(self.spacing_value("spacing-margin", "Margin", spacing.margin, zone_editor::SpacingKind::Margin, cx))
    }

    fn spacing_target(&self) -> Spacing {
        match self.editor.as_ref() {
            Some(ed) => ed.spacing,
            None => self.settings.spacing_for(&self.selected),
        }
    }

    fn spacing_value(&self, id: &'static str, label: &'static str, value: u32, kind: zone_editor::SpacingKind, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let focused = self.spacing_focus == Some(kind);
        let caret = if focused && self.spacing_caret_on { "|" } else { "" };
        div().id(id)
            .rounded_md().px_3().py_1().text_sm().cursor_pointer()
            .border_1().border_color(rgb(if focused { 0x4FA3E0 } else { 0x203A54 }))
            .bg(rgb(if focused { 0x2F6FA8 } else { 0x172638 }))
            .text_color(rgb(0xFFFFFF))
            .hover(|style| style.bg(rgb(0x3B82C4)))
            .child(format!("{label} {value} px{caret}"))
            .on_click(cx.listener(move |this, _, window, cx| this.focus_spacing(kind, window, cx)))
    }

    fn focus_spacing(&mut self, kind: zone_editor::SpacingKind, window: &mut Window, cx: &mut Context<Self>) {
        self.spacing_focus = Some(kind);
        window.focus(&self.spacing_focus_handle, cx);
        self.spacing_caret_on = true;
        self._spacing_blink = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CARET_BLINK_INTERVAL).await;
                let alive = this.update(cx, |this, cx| {
                    this.spacing_caret_on = !this.spacing_caret_on;
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
        cx.notify();
    }

    /// Edits the focused gap or margin with arrows (±1) and digits; Escape releases the value.
    fn spacing_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(kind) = self.spacing_focus else { return };
        let keystroke = &event.keystroke;
        if keystroke.key == "escape" {
            self.spacing_focus = None;
            self._spacing_blink = None;
            cx.notify();
            return;
        }
        if keystroke.modifiers.control || keystroke.modifiers.alt || keystroke.modifiers.platform {
            return;
        }
        let spacing = self.spacing_target();
        let current = match kind {
            zone_editor::SpacingKind::Gap => spacing.gap,
            zone_editor::SpacingKind::Margin => spacing.margin,
        };
        let Some(value) = zone_editor::edit_spacing(current, &keystroke.key, keystroke.key_char.as_deref()) else { return };
        self.spacing_caret_on = true;
        if value == current { return }
        self.set_spacing(kind, value, cx);
    }

    /// Writes one spacing value: into the open editor, or into the selected layout when no editor is open.
    fn set_spacing(&mut self, kind: zone_editor::SpacingKind, value: u32, cx: &mut Context<Self>) {
        if let Some(ed) = self.editor.as_mut() {
            match kind {
                zone_editor::SpacingKind::Gap => ed.spacing.gap = value,
                zone_editor::SpacingKind::Margin => ed.spacing.margin = value,
            }
            cx.notify();
            return;
        }
        let mut spacing = self.settings.spacing_for(&self.selected);
        match kind {
            zone_editor::SpacingKind::Gap => spacing.gap = value,
            zone_editor::SpacingKind::Margin => spacing.margin = value,
        }
        let mut next = self.settings.clone();
        next.layout_spacing.insert(self.selected.clone(), spacing);
        let result = self.commit(next);
        self.set_status(result, "Spacing updated", "Could not save spacing", cx);
    }

    /// Activation gesture editor: recorded key combination, mouse button, conflict hint and a test area.
    /// Outside recording, button changes are saved immediately; a recorded combination is saved with "Save gesture".
    fn gesture_controls(&self, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let gesture = &self.settings.gesture;
        let buttons = [
            ("gesture-button-left", "Left click", MouseButton::Left),
            ("gesture-button-right", "Right click", MouseButton::Right),
            ("gesture-button-middle", "Middle click", MouseButton::Middle),
        ];
        let panel = div().rounded_md().bg(rgb(0x172638)).p_4().flex().flex_col().gap_3();
        let panel = if self.gesture_recording {
            let draft = GestureSettings { combo: self.gesture_draft_keys.clone(), mouse_button: self.gesture_draft_button, ..GestureSettings::default() };
            let heading = if self.gesture_draft_keys.is_empty() { "Press the keys in the order you want…".to_string() } else { draft.label() };
            panel
                .child(div().text_lg().child(heading))
                .child(div().flex().flex_wrap().gap_2()
                    .children(buttons.into_iter().map(|(id, label, button_kind)| {
                        button(id, label, self.gesture_draft_button == button_kind)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.gesture_draft_button = button_kind;
                                cx.notify();
                            }))
                    })))
                .child(div().flex().gap_2()
                    .child(button("gesture-record-save", "Save gesture", true)
                        .on_click(cx.listener(|this, _, _, cx| this.save_recorded_gesture(cx))))
                    .child(button("gesture-record-cancel", "Cancel", false)
                        .on_click(cx.listener(|this, _, _, cx| this.stop_gesture_recording(cx)))))
                .child(div().text_sm().text_color(rgb(0x91A3B8)).child("Keys are recorded in press order until you save or cancel."))
        } else {
            let conflict = gesture_conflict(gesture);
            panel
                .child(div().text_lg().child(gesture.label()))
                .child(div().flex().gap_2()
                    .child(button("gesture-record", "Record new gesture", false)
                        .on_click(cx.listener(|this, _, _, cx| this.start_gesture_recording(cx)))))
                .child(div().flex().flex_wrap().gap_2()
                    .children(buttons.into_iter().map(|(id, label, button_kind)| {
                        button(id, label, gesture.mouse_button == button_kind)
                            .on_click(cx.listener(move |this, _, _, cx| this.set_gesture_button(button_kind, cx)))
                    })))
                .children(conflict.map(|text| div().text_sm().text_color(rgb(0xF2C14E)).child(format!("Possible conflict: {text}"))))
                .child(div().id("gesture-test").h(px(64.0)).rounded_md().border_1().border_color(rgb(0x3B526D)).bg(rgb(0x0A111B))
                    .flex().items_center().justify_center().text_sm().text_color(rgb(0x91A3B8)).cursor_pointer()
                    .child("Press the gesture here to test it")
                    .on_mouse_down(GpuiMouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, cx| this.test_gesture(MouseButton::Left, cx)))
                    .on_mouse_down(GpuiMouseButton::Right, cx.listener(|this, _: &MouseDownEvent, _, cx| this.test_gesture(MouseButton::Right, cx)))
                    .on_mouse_down(GpuiMouseButton::Middle, cx.listener(|this, _: &MouseDownEvent, _, cx| this.test_gesture(MouseButton::Middle, cx))))
                .children(self.gesture_test.clone().map(|result| div().text_sm().child(result)))
                .child(div().flex().child(button("gesture-restore", "Restore default gesture", false)
                    .on_click(cx.listener(|this, _, _, cx| this.save_gesture(GestureSettings::default(), cx)))))
                .child(div().text_sm().text_color(rgb(0x91A3B8)).child("Hold the keys and mouse button, move the window, then release to snap."))
        };
        panel.id("gesture-controls")
    }

    /// Starts capturing the pressed keys from the global hook; the panel refreshes while recording.
    fn start_gesture_recording(&mut self, cx: &mut Context<Self>) {
        input_windows::start_recording();
        self.gesture_recording = true;
        self.gesture_draft_keys.clear();
        self.gesture_draft_button = self.settings.gesture.mouse_button;
        self.gesture_test = None;
        self._gesture_poll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(GESTURE_POLL_INTERVAL).await;
                let alive = this.update(cx, |this, cx| {
                    this.gesture_draft_keys = input_windows::recorded_keys();
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn stop_recording_state(&mut self) -> Vec<u16> {
        let keys = input_windows::stop_recording();
        self.gesture_recording = false;
        self._gesture_poll = None;
        keys
    }

    fn stop_gesture_recording(&mut self, cx: &mut Context<Self>) {
        self.stop_recording_state();
        cx.notify();
    }

    fn save_recorded_gesture(&mut self, cx: &mut Context<Self>) {
        if self.gesture_draft_keys.is_empty() {
            self.status = "Press at least one key before saving.".into();
            cx.notify();
            return;
        }
        let combo = self.stop_recording_state();
        let gesture = GestureSettings { combo, mouse_button: self.gesture_draft_button, ..GestureSettings::default() };
        self.save_gesture(gesture, cx);
    }

    fn set_gesture_button(&mut self, button: MouseButton, cx: &mut Context<Self>) {
        let mut gesture = self.settings.gesture.clone();
        gesture.mouse_button = button;
        self.save_gesture(gesture, cx);
    }

    fn save_gesture(&mut self, gesture: GestureSettings, cx: &mut Context<Self>) {
        let mut next = self.settings.clone();
        next.gesture = gesture;
        let result = self.commit(next);
        self.gesture_test = None;
        self.set_status(result, "Gesture saved", "Could not save gesture", cx);
    }

    /// Checks a mouse press in the test area against the configured gesture, using the same key rule as the hook.
    fn test_gesture(&mut self, button: MouseButton, cx: &mut Context<Self>) {
        let gesture = &self.settings.gesture;
        let matched = button == gesture.mouse_button && gesture.keys_match(&input_windows::pressed_keys());
        let label = gesture.label();
        self.gesture_test = Some(if matched {
            format!("Detected: {label} works.")
        } else {
            format!("Not detected: expected {label}.")
        });
        cx.notify();
    }

    fn set_status(&mut self, result: Result<(), String>, success: &str, failure: &str, cx: &mut Context<Self>) {
        self.status = match result {
            Ok(()) => success.into(),
            Err(error) => format!("{failure}: {error}").into(),
        };
        cx.notify();
    }

    fn duplicate_selected(&mut self, cx: &mut Context<Self>) {
        // In the Custom tab only a custom layout can be duplicated.
        let custom_selected = self.settings.layouts.iter().any(|layout| layout.id == self.selected);
        if self.tab == LayoutTab::Custom && !custom_selected { return }
        let Some(source) = self.layouts.iter().find(|layout| layout.id == self.selected).cloned() else { return };
        let source_id = source.id.clone();
        let copy = Layout {
            id: new_layout_id(),
            name: format!("{} copy", source.name),
            monitor: source.monitor,
            zones: source.zones,
        };
        let id = copy.id.clone();
        let mut next = self.settings.clone();
        next.layout_spacing.insert(id.clone(), self.settings.spacing_for(&source_id));
        next.layouts.push(copy);
        let result = self.commit(next);
        if result.is_ok() {
            self.selected = id;
            self.tab = LayoutTab::Custom;
        }
        self.set_status(result, "Layout duplicated.", "Could not duplicate layout", cx);
    }

    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        self.confirm_delete = false;
        let id = self.selected.clone();
        if !self.settings.layouts.iter().any(|layout| layout.id == id) { return }
        let mut next = self.settings.clone();
        next.layouts.retain(|layout| layout.id != id);
        next.layout_spacing.remove(&id);
        if next.active_layout == id {
            next.active_layout = Settings::default().active_layout;
        }
        let result = self.commit(next);
        if result.is_ok() {
            self.rename = None;
            self.selected = self.settings.active_layout.clone();
            self.tab = LayoutTab::Default;
        }
        self.set_status(result, "Layout deleted.", "Could not delete layout", cx);
    }

    /// Makes the default layout active again. Custom layouts are kept.
    fn restore_defaults(&mut self, cx: &mut Context<Self>) {
        let mut next = self.settings.clone();
        next.active_layout = Settings::default().active_layout;
        let result = self.commit(next);
        if result.is_ok() {
            self.selected = self.settings.active_layout.clone();
            self.tab = LayoutTab::Default;
        }
        self.set_status(result, "Default layout restored and applied.", "Could not restore defaults", cx);
    }

    fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, text)) = self.settings.layouts.iter()
            .find(|layout| layout.id == self.selected)
            .map(|layout| (layout.id.clone(), layout.name.clone()))
        else { return };
        let blink = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CARET_BLINK_INTERVAL).await;
                let alive = this.update(cx, |this, cx| {
                    if let Some(rename) = this.rename.as_mut() {
                        rename.caret_on = !rename.caret_on;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        self.rename = Some(Rename { id, text, caret_on: true, _blink: blink });
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn rename_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.as_mut() else { return };
        let keystroke = &event.keystroke;
        if keystroke.modifiers.control || keystroke.modifiers.alt || keystroke.modifiers.platform {
            return;
        }
        // Keep the caret visible while typing.
        rename.caret_on = true;
        match keystroke.key.as_str() {
            "enter" => self.commit_rename(cx),
            "escape" => self.rename = None,
            "backspace" => {
                rename.text.pop();
            }
            _ => {
                if let Some(text) = keystroke.key_char.as_ref() {
                    if !text.chars().any(char::is_control)
                        && rename.text.chars().count() + text.chars().count() <= MAX_LAYOUT_NAME_CHARS
                    {
                        rename.text.push_str(text);
                    }
                }
            }
        }
        cx.notify();
    }

    fn commit_rename(&mut self, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.take() else { return };
        let name = rename.text.trim().to_string();
        if name.is_empty() {
            self.rename = Some(rename);
            self.status = "Layout name cannot be empty.".into();
            cx.notify();
            return;
        }
        let mut next = self.settings.clone();
        if let Some(layout) = next.layouts.iter_mut().find(|layout| layout.id == rename.id) {
            layout.name = name;
        }
        let result = self.commit(next);
        self.set_status(result, "Layout renamed.", "Could not rename layout", cx);
    }

    fn import_layout_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(path) = rfd::FileDialog::new().add_filter("TOML", &["toml"]).pick_file() else { return };
        let imported = std::fs::read_to_string(&path)
            .map_err(|error| error.to_string())
            .and_then(|text| crate::zones::layout::import_layout(&text));
        let (mut layout, spacing) = match imported {
            Ok(imported) => imported,
            Err(error) => return self.set_status(Err(error), "", "Import failed", cx),
        };
        // A fresh id so an import never overwrites an existing layout.
        let id = new_layout_id();
        layout.id = id.clone();
        let name = layout.name.clone();
        let mut next = self.settings.clone();
        next.layouts.push(layout);
        next.layout_spacing.insert(id.clone(), spacing);
        let result = self.commit(next);
        if result.is_ok() {
            self.selected = id;
            self.tab = LayoutTab::Custom;
        }
        self.set_status(result, &format!("Imported layout '{name}'."), "Could not save imported layout", cx);
    }

    fn export_layout_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(layout) = self.settings.layouts.iter().find(|layout| layout.id == self.selected).cloned() else {
            self.status = "Select a custom layout to export.".into();
            cx.notify();
            return;
        };
        let file_name = format!("{}.toml", layout.name.chars()
            .map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c })
            .collect::<String>());
        let Some(path) = rfd::FileDialog::new()
            .add_filter("TOML", &["toml"])
            .set_file_name(&file_name)
            .save_file() else { return };
        let spacing = self.settings.spacing_for(&layout.id);
        let result = crate::zones::layout::export_layout(&layout, spacing)
            .and_then(|text| std::fs::write(&path, text).map_err(|error| error.to_string()));
        self.set_status(result, "Layout exported.", "Export failed", cx);
    }

    fn select(&mut self, id: String, cx: &mut Context<Self>) {
        self.confirm_delete = false;
        self.selected = id.clone();
        self.status = "".into();
        if self.settings.active_layout == id {
            cx.notify();
            return;
        }
        // Choosing a layout applies and saves it straight away.
        let mut next = self.settings.clone();
        next.active_layout = id;
        let result = self.commit(next);
        self.set_status(result, "Layout applied.", "Could not apply layout", cx);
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
}

impl Render for ZentraUi {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tab;
        let custom_ids: Vec<String> = self.settings.layouts.iter().map(|layout| layout.id.clone()).collect();
        let buttons = self.layouts.iter()
            .filter(|layout| (tab == LayoutTab::Custom) == custom_ids.contains(&layout.id))
            .map(|layout| {
            let id = layout.id.clone();
            let selected_row = layout.id == self.selected;
            let active = layout.id == self.settings.active_layout;
            let (base, hover) = if selected_row { (0x2F6FA8, 0x3B82C4) } else { (0x172638, 0x203A54) };
            div().id(format!("layout-{}", layout.id))
                .rounded_md().p_2().flex().items_center().gap_3().cursor_pointer()
                .bg(rgb(base))
                .hover(|style| style.bg(rgb(hover)))
                .child(thumbnail(&layout.zones, 96.0, 54.0))
                .child(div().flex_1().flex().flex_col().gap_1()
                    .child(div().text_sm().child(layout.name.clone()))
                    .child(div().text_xs().text_color(rgb(0x91A3B8)).child(format!("{} zones", layout.zones.len()))))
                .children(active.then(|| div().rounded_sm().px_2().py_1().text_xs().bg(rgb(0x2E8B57)).child("Active")))
                .on_click(cx.listener(move |this, _, _, cx| this.select(id.clone(), cx)))
        }).collect::<Vec<_>>();

        let editing = self.editor.is_some();
        let preview_rect = self.preview_rect.clone();
        let shown: Option<(Vec<NormalizedRect>, Option<usize>, Spacing)> = match self.editor.as_ref() {
            Some(ed) => Some((ed.zones.clone(), ed.selected, ed.spacing)),
            None => self.layouts.iter().find(|layout| layout.id == self.selected)
                .or_else(|| self.layouts.first())
                .map(|layout| (layout.zones.clone(), None, self.settings.spacing_for(&layout.id))),
        };
        let preview = shown.map(|(zones, selected, spacing)| {
            let (gap, margin) = (spacing.gap, spacing.margin);
            let work = primary_work_area();
            let zone_views = zones.iter().enumerate().map(|(index, zone)| {
                let highlighted = selected == Some(index);
                let [x, y, w, h] = preview_fraction(*zone, work, gap, margin);
                div().absolute()
                    .left(relative(x)).top(relative(y))
                    .w(relative(w)).h(relative(h))
                    .p_1().border_1().border_color(rgb(if highlighted { 0x4FA3E0 } else { 0x3B526D })).bg(rgb(0x172638))
                    .rounded_md().flex().items_center().justify_center()
                    .text_color(rgb(0xE8F0FA)).child(format!("{:02}", index + 1))
            }).collect::<Vec<_>>();
            div().relative().flex_shrink_0().w_full().h(px(200.0)).rounded_lg().bg(rgb(0x0A111B))
                .on_mouse_down(GpuiMouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, cx| this.preview_down(event.position, cx)))
                .child(canvas(
                    move |bounds, _, _| preview_rect.set([
                        f32::from(bounds.origin.x), f32::from(bounds.origin.y),
                        f32::from(bounds.size.width), f32::from(bounds.size.height),
                    ]),
                    |_, _, _, _| {},
                ).absolute().size_full())
                .children(zone_views)
        });

        let editor_panel = self.editor.as_ref().map(|ed| {
            let title = if ed.id.is_some() { "Editing custom layout" } else { "New custom layout" };
            let error = ed.error.clone();
            div().rounded_md().bg(rgb(0x172638)).p_3().flex().flex_col().gap_2()
                .child(div().text_sm().child(title))
                .child(self.spacing_controls(cx))
                .child(div().text_xs().text_color(rgb(0x91A3B8))
                    .child("Click a zone to select it. Drag a divider to move it."))
                .child(div().flex().flex_wrap().gap_2()
                    .child(button("split-lr", "Split left/right", false)
                        .on_click(cx.listener(|this, _, _, cx| this.edit_action(EditAction::Split(SplitAxis::LeftRight), cx))))
                    .child(button("split-tb", "Split top/bottom", false)
                        .on_click(cx.listener(|this, _, _, cx| this.edit_action(EditAction::Split(SplitAxis::TopBottom), cx))))
                    .child(button("zone-remove", "Remove zone", false)
                        .on_click(cx.listener(|this, _, _, cx| this.edit_action(EditAction::Remove, cx))))
                    .child(button("zone-wider", "Wider", false)
                        .on_click(cx.listener(|this, _, _, cx| this.edit_action(EditAction::Resize { horizontal: true, delta: RESIZE_STEP }, cx))))
                    .child(button("zone-narrower", "Narrower", false)
                        .on_click(cx.listener(|this, _, _, cx| this.edit_action(EditAction::Resize { horizontal: true, delta: -RESIZE_STEP }, cx))))
                    .child(button("zone-taller", "Taller", false)
                        .on_click(cx.listener(|this, _, _, cx| this.edit_action(EditAction::Resize { horizontal: false, delta: RESIZE_STEP }, cx))))
                    .child(button("zone-shorter", "Shorter", false)
                        .on_click(cx.listener(|this, _, _, cx| this.edit_action(EditAction::Resize { horizontal: false, delta: -RESIZE_STEP }, cx)))))
                .child(div().flex().gap_2()
                    .child(button("layout-save", "Save layout", true)
                        .on_click(cx.listener(|this, _, _, cx| this.edit_action(EditAction::Save, cx))))
                    .child(button("layout-cancel", "Cancel", false)
                        .on_click(cx.listener(|this, _, _, cx| this.edit_action(EditAction::Cancel, cx)))))
                .children(error.map(|error| div().text_sm().text_color(rgb(0xF2A65A)).child(error)))
        });

        let selected_is_custom = custom_ids.contains(&self.selected);
        let custom_selected = tab == LayoutTab::Custom && selected_is_custom;
        let selected_id = self.selected.clone();
        let actions = (!editing).then(|| div().flex().flex_wrap().gap_2()
            .children((tab == LayoutTab::Custom).then(|| button("layout-new", "New custom layout", false)
                .on_click(cx.listener(|this, _, _, cx| this.open_editor(None, cx)))))
            .children((tab == LayoutTab::Custom).then(|| button("layout-new-visual", "Visual editor", true)
                .on_click(cx.listener(|this, _, _, cx| this.open_visual_editor(None, cx)))))
            .children(custom_selected.then(|| button("layout-edit", "Edit selected layout", false)
                .on_click(cx.listener({
                    let selected_id = selected_id.clone();
                    move |this, _, _, cx| this.open_editor(Some(selected_id.clone()), cx)
                }))))
            .children(custom_selected.then(|| button("layout-edit-visual", "Edit visually", false)
                .on_click(cx.listener(move |this, _, _, cx| this.open_visual_editor(Some(selected_id.clone()), cx)))))
            .children((tab == LayoutTab::Default || selected_is_custom).then(|| button("layout-duplicate", "Duplicate", false)
                .on_click(cx.listener(|this, _, _, cx| this.duplicate_selected(cx)))))
            .children(custom_selected.then(|| button("layout-rename", "Rename", false)
                .on_click(cx.listener(|this, _, window, cx| this.start_rename(window, cx)))))
            .children((custom_selected && !self.confirm_delete).then(|| button("layout-delete", "Delete", false)
                .on_click(cx.listener(|this, _, _, cx| { this.confirm_delete = true; cx.notify(); }))))
            .child(button("layouts-restore", "Restore default", false)
                .on_click(cx.listener(|this, _, _, cx| this.restore_defaults(cx))))
            .children((tab == LayoutTab::Custom).then(|| button("layouts-import", "Import", false)
                .on_click(cx.listener(|this, _, _, cx| this.import_layout_dialog(cx)))))
            .children(custom_selected.then(|| button("layouts-export", "Export", false)
                .on_click(cx.listener(|this, _, _, cx| this.export_layout_dialog(cx))))));

        let rename_panel = self.rename.as_ref().filter(|_| !editing).map(|rename| {
            let caret = if rename.caret_on { "|" } else { "" };
            div().id("rename-input").track_focus(&self.focus_handle)
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.rename_key(event, cx)))
                .rounded_md().bg(rgb(0x172638)).p_3().border_1().border_color(rgb(0x4FA3E0))
                .flex().flex_col().gap_2()
                .child(div().text_sm().child(format!("{}{caret}", rename.text)))
                .child(div().text_xs().text_color(rgb(0x91A3B8)).child("Type a name. Enter saves, Escape cancels."))
                .child(div().flex().gap_2()
                    .child(button("rename-save", "Save name", true)
                        .on_click(cx.listener(|this, _, _, cx| this.commit_rename(cx))))
                    .child(button("rename-cancel", "Cancel", false)
                        .on_click(cx.listener(|this, _, _, cx| { this.rename = None; cx.notify(); }))))
        });

        let active_name = self.layouts.iter().find(|layout| layout.id == self.settings.active_layout)
            .map(|layout| layout.name.clone()).unwrap_or_default();
        let feedback: SharedString = self.status.clone();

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
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.pointer_move(event.position, cx)))
            .on_mouse_up(GpuiMouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.pointer_up(cx)))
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
            .child(self.gesture_controls(cx))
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
            .children((!editing).then(|| div().flex().flex_wrap().gap_2().children(buttons)))
            .children((tab == LayoutTab::Default && !editing).then(|| self.spacing_controls(cx)))
            .children(actions)
            .children(self.confirm_delete.then(|| div().rounded_md().bg(rgb(0x3A1F26)).p_4().flex().flex_col().gap_2()
                .child(div().text_sm().child(format!("Delete layout '{}'?", self.selected)))
                .child(div().flex().gap_2()
                    .child(button("delete-confirm", "Confirm delete", true)
                        .on_click(cx.listener(|this, _, _, cx| this.delete_selected(cx))))
                    .child(button("delete-cancel", "Cancel", false)
                        .on_click(cx.listener(|this, _, _, cx| { this.confirm_delete = false; cx.notify(); }))))))
            .children((!self.notices.is_empty()).then(|| div().rounded_md().bg(rgb(0x3A2E1F)).p_4().flex().flex_col().gap_2()
                .children(self.notices.iter().map(|notice| div().text_sm().child(notice.clone())))
                .child(button("notices-dismiss", "Dismiss", false)
                    .on_click(cx.listener(|this, _, _, cx| { this.notices.clear(); cx.notify(); })))))
            .children(rename_panel)
            .children(editor_panel)
            .children((tab == LayoutTab::Custom && custom_ids.is_empty() && !editing)
                .then(|| div().text_sm().text_color(rgb(0x91A3B8)).child("No custom layouts yet.")))
            .children(preview)
            .child(div().flex().items_center().gap_3()
                .child(div().text_sm().text_color(rgb(0x91A3B8)).child(feedback)))
            .child(div().rounded_md().bg(rgb(0x172638)).p_4().flex().flex_col().gap_2()
                .child(div().text_xs().text_color(rgb(0x91A3B8)).child("Settings file"))
                .child(div().text_xs().text_color(rgb(0x9FB0C4)).child(self.config_path.clone())))
            .child(div().text_xs().text_color(rgb(0x91A3B8)).child("Overlay settings are not yet exposed in this build."))))
            .children(scrollbar)
    }
}

/// Well-known Windows/Explorer and browser bindings that overlap with the gesture.
/// Other applications can bind anything, so this list cannot be exhaustive.
fn gesture_conflict(gesture: &GestureSettings) -> Option<&'static str> {
    let only = |wanted: u16| gesture.combo.len() == 1 && gesture.combo[0] == wanted;
    match gesture.mouse_button {
        MouseButton::Middle => Some("middle click opens links in a new tab and starts autoscroll"),
        MouseButton::Right if only(VK_SHIFT) => Some("Shift + right click opens the extended Explorer menu"),
        MouseButton::Left if only(VK_SHIFT) => Some("Shift + click selects a range in Explorer and lists"),
        MouseButton::Left if only(VK_CONTROL) => Some("Ctrl + click multi-selects in Explorer and opens links in a new tab"),
        _ => None,
    }
}

pub fn run(settings: Settings, config_path: String, notices: Vec<String>) {
    let layouts = settings.available_layouts();
    let selected = settings.active_layout.clone();
    let config_path: SharedString = config_path.into();
    application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(740.0), px(700.0)), cx);
        cx.open_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        }, move |_, cx| cx.new(|cx| ZentraUi {
            settings: settings.clone(), layouts: layouts.clone(), gesture_test: None,
            config_path: config_path.clone(), selected: selected.clone(), tab: LayoutTab::Default, status: "".into(),
            scroll: ScrollHandle::new(), thumb_drag: None, smooth_target: None, smooth_running: false, smooth_last_step: None,
            editor: None, preview_rect: Rc::new(Cell::new([0.0; 4])), focus_handle: cx.focus_handle(),
            spacing_focus_handle: cx.focus_handle(), spacing_focus: None, spacing_caret_on: true, _spacing_blink: None, rename: None,
            confirm_delete: false, notices: notices.clone(),
            gesture_recording: false, gesture_draft_keys: Vec::new(), gesture_draft_button: MouseButton::Left, _gesture_poll: None,
        })).detach_and_log_err(cx);
        cx.activate(true);
    });
}
