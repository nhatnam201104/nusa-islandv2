//! Màn Home co giãn động theo `HomeLayout`, hỗ trợ kéo-thả sắp xếp lại, kéo ra ngoài để ẩn
//! khỏi tab Chính và chế độ Tuỳ chỉnh (`✎`/`✓`) để bấm `×` ẩn hoặc `+ <Tên>` khôi phục.
//!
//! Toàn bộ CSS cô lập dưới `.nusa-home` ở `STYLE_PROVIDER_PRIORITY_USER + 1`, không dùng
//! `gtk::Button`, và không tạo timer hay tick callback ở trạng thái nghỉ.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::feature::HomeSlot;
use crate::layout::{HOME_DIVIDER_BOTTOM, HOME_DIVIDER_TOP, HOME_HEIGHT, HomeLayout};
use crate::metrics::pt;

const CSS_ROOT: &str = "nusa-home";
const CSS_PRIORITY: u32 = gtk::STYLE_PROVIDER_PRIORITY_USER + 1;

const CSS: &str = r#"
.nusa-home, .nusa-home label {
  font-family: "Inter", "Cantarell", sans-serif;
  color: #ffffff;
  text-shadow: none;
  -gtk-icon-shadow: none;
}
.nusa-home .home-dim {
  color: rgba(255, 255, 255, 0.58);
}
.nusa-home .home-t11 {
  font-size: 13.75px;
  font-weight: 600;
}
.nusa-home .home-t12 {
  font-size: 15px;
  font-weight: 500;
}
.nusa-home .home-t14 {
  font-size: 17.5px;
  font-weight: 600;
}
.nusa-home .home-restore-bar {
  background: rgba(18, 18, 22, 0.88);
  border: 1px solid rgba(255, 255, 255, 0.14);
  border-radius: 999px;
  padding: 4px 8px;
}
.nusa-home .home-chip {
  background: rgba(255, 255, 255, 0.12);
  border-radius: 999px;
  padding: 3px 11px;
}
.nusa-home .home-chip:hover {
  background: rgba(255, 255, 255, 0.24);
}
.nusa-home .home-remove-banner {
  background: rgba(242, 72, 46, 0.90);
  border-radius: 999px;
  padding: 5px 14px;
}
"#;

const DIVIDER_ALPHA: f64 = 0.10;
const HANDLE_TOP: f64 = pt(4.0);
const HANDLE_HIT_H: f64 = pt(22.0);
const HANDLE_PILL_W: f64 = pt(24.0);
const HANDLE_PILL_H: f64 = pt(3.5);
const HANDLE_MIN_DRAG_PX: f64 = 4.0;
const EDIT_BTN_SIZE: f64 = pt(20.0);
const EDIT_BTN_MARGIN_RIGHT: f64 = pt(26.0);
const EDIT_BTN_TOP: f64 = pt(5.0);
const CLOSE_BTN_SIZE: f64 = pt(16.0);
const CLOSE_BTN_MARGIN_LEFT: f64 = pt(8.0);
const CLOSE_BTN_TOP: f64 = pt(6.0);
const RESTORE_BAR_BOTTOM_MARGIN: f64 = pt(24.0);

thread_local! {
    static INSTALLED_DISPLAYS: RefCell<Vec<glib::WeakRef<gdk::Display>>> = const { RefCell::new(Vec::new()) };
}

fn ensure_css(widget: &impl IsA<gtk::Widget>) {
    let display = WidgetExt::display(widget);
    let already = INSTALLED_DISPLAYS.with(|list| {
        let mut guard = list.borrow_mut();
        guard.retain(|w| w.upgrade().is_some());
        if guard.iter().any(|w| w.upgrade().as_ref() == Some(&display)) {
            return true;
        }
        guard.push(display.downgrade());
        false
    });
    if already {
        return;
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    gtk::style_context_add_provider_for_display(&display, &provider, CSS_PRIORITY);
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum DropFeedback {
    None,
    MoveIndicator { x: f64 },
    RemoveWarning,
}

#[derive(Debug, Clone, Copy, Default)]
struct DragSession {
    active: bool,
    moved: bool,
    start_home_x: f64,
    start_home_y: f64,
}

/// Tên hiển thị ngắn gọn cho từng ô trên màn `Home` (nút khôi phục ở chế độ Tuỳ chỉnh).
pub fn slot_label(slot: HomeSlot) -> &'static str {
    match slot {
        HomeSlot::Media => "Nhạc",
        HomeSlot::Timer => "Hẹn giờ",
        HomeSlot::Mixer => "Âm lượng",
        HomeSlot::Meters => "CPU & RAM",
        HomeSlot::Week => "Lịch tuần",
    }
}

struct HomeInner {
    fixed: gtk::Fixed,
    dividers: gtk::DrawingArea,
    overlay: gtk::Fixed,
    overlay_draw: gtk::DrawingArea,
    remove_banner: gtk::Box,
    slots: RefCell<[Option<gtk::Widget>; HomeSlot::COUNT]>,
    chrome: RefCell<Vec<gtk::Widget>>,
    layout: Cell<HomeLayout>,
    edit_mode: Cell<bool>,
    drop_feedback: Cell<DropFeedback>,
    on_layout_change: Rc<dyn Fn(HomeLayout)>,
    on_drag_active: Rc<dyn Fn(bool)>,
}

/// Màn `Home` hỗ trợ co giãn theo ô đang bật và kéo-thả tuỳ chỉnh thứ tự / ẩn widget.
#[derive(Clone)]
pub struct HomeView {
    inner: Rc<HomeInner>,
}

impl HomeView {
    pub fn new(
        initial_layout: HomeLayout,
        on_layout_change: Rc<dyn Fn(HomeLayout)>,
        on_drag_active: Rc<dyn Fn(bool)>,
    ) -> Self {
        let panel_w = initial_layout.panel_size().width;
        let fixed = gtk::Fixed::new();
        fixed.add_css_class(CSS_ROOT);
        fixed.set_size_request(panel_w as i32, HOME_HEIGHT as i32);
        ensure_css(&fixed);

        let dividers = gtk::DrawingArea::new();
        dividers.set_content_width(panel_w as i32);
        dividers.set_content_height(HOME_HEIGHT as i32);
        dividers.set_can_target(false);

        let overlay = gtk::Fixed::new();
        overlay.set_size_request(panel_w as i32, HOME_HEIGHT as i32);
        overlay.set_can_target(false);

        let overlay_draw = gtk::DrawingArea::new();
        overlay_draw.set_content_width(panel_w as i32);
        overlay_draw.set_content_height(HOME_HEIGHT as i32);
        overlay_draw.set_can_target(false);
        overlay.put(&overlay_draw, 0.0, 0.0);

        let remove_banner = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        remove_banner.add_css_class("home-remove-banner");
        remove_banner.set_can_target(false);
        remove_banner.set_visible(false);
        let remove_lbl = gtk::Label::new(Some("Thả ra ngoài để ẩn khỏi Chính"));
        remove_lbl.add_css_class("home-t11");
        remove_banner.append(&remove_lbl);
        overlay.put(&remove_banner, 0.0, pt(10.0));

        let inner = Rc::new(HomeInner {
            fixed,
            dividers,
            overlay,
            overlay_draw,
            remove_banner,
            slots: RefCell::new(std::array::from_fn(|_| None)),
            chrome: RefCell::new(Vec::new()),
            layout: Cell::new(initial_layout),
            edit_mode: Cell::new(false),
            drop_feedback: Cell::new(DropFeedback::None),
            on_layout_change,
            on_drag_active,
        });

        wire_overlay_and_dividers(&inner);
        rebuild(&inner);
        Self { inner }
    }

    pub fn widget(&self) -> gtk::Widget {
        self.inner.fixed.clone().upcast()
    }

    /// Đặt hoặc gỡ (`None`) widget của một ô; tự bố trí lại nếu ô đó đang hiện trên `Home`.
    pub fn set_slot(&self, slot: HomeSlot, widget: Option<gtk::Widget>) {
        {
            let mut slots = self.inner.slots.borrow_mut();
            if let Some(old) = slots[slot.index()].take()
                && old.parent().as_ref() == Some(self.inner.fixed.upcast_ref::<gtk::Widget>())
            {
                self.inner.fixed.remove(&old);
            }
            slots[slot.index()] = widget;
        }
        rebuild(&self.inner);
    }

    /// Cập nhật bố cục theo `HomeLayout` mới từ `Model` (GSettings, kéo-thả, hoặc `demo.fill`).
    pub fn apply_layout(&self, next: HomeLayout) {
        if self.inner.layout.replace(next) != next {
            rebuild(&self.inner);
        }
    }

    /// Thoát chế độ Tuỳ chỉnh khi rời khỏi màn `Home`.
    pub fn reset_edit_mode(&self) {
        if self.inner.edit_mode.replace(false) {
            rebuild(&self.inner);
        }
    }
}

fn wire_overlay_and_dividers(inner: &Rc<HomeInner>) {
    let weak_div = Rc::downgrade(inner);
    inner.dividers.set_draw_func(move |_, cr, _, _| {
        let Some(inner) = weak_div.upgrade() else {
            return;
        };
        let xs = inner.layout.get().dividers_x();
        if xs.is_empty() {
            return;
        }
        cr.set_source_rgba(1.0, 1.0, 1.0, DIVIDER_ALPHA);
        let h = HOME_DIVIDER_BOTTOM - HOME_DIVIDER_TOP;
        for x in xs {
            cr.rectangle(x, HOME_DIVIDER_TOP, 1.0, h);
        }
        let _ = cr.fill();
    });

    let weak_ov = Rc::downgrade(inner);
    inner.overlay_draw.set_draw_func(move |_, cr, w, h| {
        let Some(inner) = weak_ov.upgrade() else {
            return;
        };
        let (wf, hf) = (f64::from(w), f64::from(h));
        match inner.drop_feedback.get() {
            DropFeedback::None => {}
            DropFeedback::MoveIndicator { x } => {
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.88);
                rounded_rect_path(cr, x - 1.5, pt(10.0), 3.0, hf - pt(20.0), 1.5);
                let _ = cr.fill();
            }
            DropFeedback::RemoveWarning => {
                cr.set_source_rgba(1.0, 0.36, 0.22, 0.14);
                cr.rectangle(0.0, 0.0, wf, hf);
                let _ = cr.fill();
            }
        }
    });
}

fn sync_overlay_feedback(inner: &HomeInner, feedback: DropFeedback) {
    inner.drop_feedback.set(feedback);
    let show_banner = matches!(feedback, DropFeedback::RemoveWarning);
    if show_banner {
        let panel_w = inner.layout.get().panel_size().width;
        let (_, nat) = inner.remove_banner.preferred_size();
        let bw = f64::from(nat.width()).max(pt(120.0));
        inner
            .overlay
            .move_(&inner.remove_banner, ((panel_w - bw) / 2.0).max(pt(8.0)), pt(10.0));
    }
    inner.remove_banner.set_visible(show_banner);
    inner.overlay_draw.queue_draw();
}

fn detach_if_parent(fixed: &gtk::Fixed, widget: &impl IsA<gtk::Widget>) {
    let w: &gtk::Widget = widget.as_ref();
    if w.parent().as_ref() == Some(fixed.upcast_ref::<gtk::Widget>()) {
        fixed.remove(w);
    }
}

fn rebuild(inner: &Rc<HomeInner>) {
    let fixed = &inner.fixed;
    let layout = inner.layout.get();
    let edit_mode = inner.edit_mode.get();
    let panel_w = layout.panel_size().width;

    detach_if_parent(fixed, &inner.dividers);
    detach_if_parent(fixed, &inner.overlay);
    for w in inner.slots.borrow().iter().flatten() {
        detach_if_parent(fixed, w);
    }
    for w in inner.chrome.borrow_mut().drain(..) {
        detach_if_parent(fixed, &w);
    }

    fixed.set_size_request(panel_w as i32, HOME_HEIGHT as i32);
    inner.dividers.set_content_width(panel_w as i32);
    inner.dividers.set_content_height(HOME_HEIGHT as i32);
    inner.overlay.set_size_request(panel_w as i32, HOME_HEIGHT as i32);
    inner.overlay_draw.set_content_width(panel_w as i32);
    inner.overlay_draw.set_content_height(HOME_HEIGHT as i32);

    fixed.put(&inner.dividers, 0.0, 0.0);
    inner.dividers.queue_draw();

    let rects = layout.slot_rects();
    let active_count = rects.len();

    // 1. Gắn các widget con đang hoạt động vào đúng vị trí.
    {
        let slots_guard = inner.slots.borrow();
        for &(slot, r) in &rects {
            if let Some(ref w) = slots_guard[slot.index()] {
                w.set_opacity(1.0);
                w.set_size_request(r.w as i32, r.h as i32);
                fixed.put(w, r.x, r.y);
            }
        }
    }

    let mut chrome = Vec::new();

    // 2. Thanh nắm kéo-thả ở mép trên từng ô (bỏ chừa góc trên phải cho nút Tuỳ chỉnh ở ô cuối).
    for (idx, &(slot, r)) in rects.iter().enumerate() {
        let is_last = idx + 1 == active_count;
        let handle_w = if is_last {
            (r.w - pt(30.0)).max(pt(40.0))
        } else {
            r.w
        };
        let handle = build_drag_handle(inner, slot, r.x, HANDLE_TOP, handle_w, edit_mode);
        fixed.put(&handle, r.x, HANDLE_TOP);
        chrome.push(handle);

        if edit_mode {
            let close_btn = build_close_button(inner, slot);
            fixed.put(&close_btn, r.x + CLOSE_BTN_MARGIN_LEFT, CLOSE_BTN_TOP);
            chrome.push(close_btn);
        }
    }

    // 3. Hàng chip khôi phục các ô đã ẩn (khi ở chế độ Tuỳ chỉnh hoặc khi đã ẩn hết mọi widget).
    let hidden = layout.hidden_available_slots();
    if rects.is_empty() {
        let empty = build_empty_state(inner, &hidden);
        empty.set_size_request(panel_w as i32, HOME_HEIGHT as i32);
        fixed.put(&empty, 0.0, 0.0);
        chrome.push(empty);
    } else if edit_mode && !hidden.is_empty() {
        let bar = build_restore_bar(inner, &hidden);
        let (_, nat) = bar.preferred_size();
        let bar_w = f64::from(nat.width()).min(panel_w - pt(16.0)).max(1.0);
        let bar_h = f64::from(nat.height()).max(pt(24.0));
        fixed.put(
            &bar,
            (panel_w - bar_w) / 2.0,
            HOME_HEIGHT - bar_h - RESTORE_BAR_BOTTOM_MARGIN / 2.0,
        );
        chrome.push(bar);
    }

    // 4. Nút Tuỳ chỉnh (✎ / ✓) luôn nằm trên cùng bên góc phải (chỉ ẩn nếu không có ô khả dụng nào).
    if !rects.is_empty() || !hidden.is_empty() {
        let edit_btn = build_edit_button(inner, edit_mode);
        fixed.put(&edit_btn, panel_w - EDIT_BTN_MARGIN_RIGHT, EDIT_BTN_TOP);
        chrome.push(edit_btn);
    }

    *inner.chrome.borrow_mut() = chrome;
    fixed.put(&inner.overlay, 0.0, 0.0);
    sync_overlay_feedback(inner, inner.drop_feedback.get());
}

fn build_drag_handle(
    inner: &Rc<HomeInner>,
    slot: HomeSlot,
    handle_x: f64,
    handle_y: f64,
    handle_w: f64,
    edit_mode: bool,
) -> gtk::Widget {
    let area = gtk::DrawingArea::new();
    area.set_content_width(handle_w as i32);
    area.set_content_height(HANDLE_HIT_H as i32);
    area.set_cursor_from_name(Some("grab"));

    let hovered = Rc::new(Cell::new(false));
    let hovered_draw = Rc::clone(&hovered);
    area.set_draw_func(move |_, cr, w, _| {
        let alpha = if hovered_draw.get() {
            0.70
        } else if edit_mode {
            0.46
        } else {
            0.22
        };
        let pw = HANDLE_PILL_W.min(f64::from(w) - pt(16.0)).max(pt(10.0));
        let px = (f64::from(w) - pw) / 2.0;
        let py = pt(2.0);
        rounded_rect_path(cr, px, py, pw, HANDLE_PILL_H, HANDLE_PILL_H / 2.0);
        cr.set_source_rgba(1.0, 1.0, 1.0, alpha);
        let _ = cr.fill();
    });

    let motion = gtk::EventControllerMotion::new();
    let area_enter = area.downgrade();
    let hov_enter = Rc::clone(&hovered);
    motion.connect_enter(move |_, _, _| {
        hov_enter.set(true);
        if let Some(a) = area_enter.upgrade() {
            a.queue_draw();
        }
    });
    let area_leave = area.downgrade();
    let hov_leave = Rc::clone(&hovered);
    motion.connect_leave(move |_| {
        hov_leave.set(false);
        if let Some(a) = area_leave.upgrade() {
            a.queue_draw();
        }
    });
    area.add_controller(motion);

    let drag = gtk::GestureDrag::new();
    drag.set_button(gdk::BUTTON_PRIMARY);
    let session = Rc::new(RefCell::new(DragSession::default()));

    let inner_begin = Rc::downgrade(inner);
    let sess_begin = Rc::clone(&session);
    let area_begin = area.downgrade();
    drag.connect_drag_begin(move |gesture, start_x, start_y| {
        let Some(inner) = inner_begin.upgrade() else {
            return;
        };
        {
            let mut s = sess_begin.borrow_mut();
            s.active = true;
            s.moved = false;
            s.start_home_x = handle_x + start_x;
            s.start_home_y = handle_y + start_y;
        }
        gesture.set_state(gtk::EventSequenceState::Claimed);
        if let Some(a) = area_begin.upgrade() {
            a.set_cursor_from_name(Some("grabbing"));
        }
        (inner.on_drag_active)(true);
    });

    let inner_upd = Rc::downgrade(inner);
    let sess_upd = Rc::clone(&session);
    drag.connect_drag_update(move |_, offset_x, offset_y| {
        let Some(inner) = inner_upd.upgrade() else {
            return;
        };
        let (start_x, start_y, moved_now) = {
            let mut s = sess_upd.borrow_mut();
            if !s.active {
                return;
            }
            if offset_x.hypot(offset_y) >= HANDLE_MIN_DRAG_PX {
                s.moved = true;
            }
            (s.start_home_x, s.start_home_y, s.moved)
        };
        if !moved_now {
            return;
        }
        if let Some(Some(w)) = inner.slots.borrow().get(slot.index()) {
            w.set_opacity(0.45);
        }
        let layout = inner.layout.get();
        let cur_x = start_x + offset_x;
        let cur_y = start_y + offset_y;
        let feedback = if layout.is_drag_out_remove(cur_x, cur_y) {
            DropFeedback::RemoveWarning
        } else {
            let target = layout.drop_target_index(cur_x);
            match layout.drop_indicator_x(slot, target) {
                Some(x) => DropFeedback::MoveIndicator { x },
                None => DropFeedback::None,
            }
        };
        sync_overlay_feedback(&inner, feedback);
    });

    let inner_end = Rc::downgrade(inner);
    let sess_end = Rc::clone(&session);
    let area_end = area.downgrade();
    drag.connect_drag_end(move |_, offset_x, offset_y| {
        let (active, moved, start_x, start_y) = {
            let mut s = sess_end.borrow_mut();
            let prev = (s.active, s.moved, s.start_home_x, s.start_home_y);
            s.active = false;
            s.moved = false;
            prev
        };
        if !active {
            return;
        }
        if let Some(a) = area_end.upgrade() {
            a.set_cursor_from_name(Some("grab"));
        }
        let Some(inner) = inner_end.upgrade() else {
            return;
        };
        if let Some(Some(w)) = inner.slots.borrow().get(slot.index()) {
            w.set_opacity(1.0);
        }
        sync_overlay_feedback(&inner, DropFeedback::None);

        let next_layout = if moved || offset_x.hypot(offset_y) >= HANDLE_MIN_DRAG_PX {
            let layout = inner.layout.get();
            let cur_x = start_x + offset_x;
            let cur_y = start_y + offset_y;
            if layout.is_drag_out_remove(cur_x, cur_y) {
                Some(layout.remove_slot(slot))
            } else {
                let target = layout.drop_target_index(cur_x);
                let reordered = layout.move_slot(slot, target);
                (reordered != layout).then_some(reordered)
            }
        } else {
            None
        };

        (inner.on_drag_active)(false);
        if let Some(next) = next_layout {
            (inner.on_layout_change)(next);
        }
    });

    let inner_cancel = Rc::downgrade(inner);
    let sess_cancel = Rc::clone(&session);
    let area_cancel = area.downgrade();
    drag.connect_cancel(move |_, _| {
        let was_active = {
            let mut s = sess_cancel.borrow_mut();
            let prev = s.active;
            s.active = false;
            s.moved = false;
            prev
        };
        if !was_active {
            return;
        }
        if let Some(a) = area_cancel.upgrade() {
            a.set_cursor_from_name(Some("grab"));
        }
        if let Some(inner) = inner_cancel.upgrade() {
            if let Some(Some(w)) = inner.slots.borrow().get(slot.index()) {
                w.set_opacity(1.0);
            }
            sync_overlay_feedback(&inner, DropFeedback::None);
            (inner.on_drag_active)(false);
        }
    });

    area.add_controller(drag);
    area.upcast()
}

fn build_edit_button(inner: &Rc<HomeInner>, edit_mode: bool) -> gtk::Widget {
    let area = gtk::DrawingArea::new();
    area.set_content_width(EDIT_BTN_SIZE as i32);
    area.set_content_height(EDIT_BTN_SIZE as i32);
    area.set_cursor_from_name(Some("pointer"));
    area.set_tooltip_text(Some(if edit_mode {
        "Xong tuỳ chỉnh"
    } else {
        "Tuỳ chỉnh widget tab Chính"
    }));

    let hovered = Rc::new(Cell::new(false));
    let hovered_draw = Rc::clone(&hovered);
    area.set_draw_func(move |_, cr, w, h| {
        let (wf, hf) = (f64::from(w), f64::from(h));
        let bg_alpha = if edit_mode {
            if hovered_draw.get() { 0.32 } else { 0.22 }
        } else if hovered_draw.get() {
            0.16
        } else {
            0.06
        };
        cr.arc(wf / 2.0, hf / 2.0, wf.min(hf) / 2.0, 0.0, std::f64::consts::TAU);
        cr.set_source_rgba(1.0, 1.0, 1.0, bg_alpha);
        let _ = cr.fill();

        let fg_alpha = if edit_mode || hovered_draw.get() {
            0.94
        } else {
            0.55
        };
        cr.set_source_rgba(1.0, 1.0, 1.0, fg_alpha);
        cr.set_line_width(1.6);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        cr.set_line_join(gtk::cairo::LineJoin::Round);

        if edit_mode {
            // Dấu tích ✓ khi đang ở chế độ Tuỳ chỉnh.
            cr.move_to(wf * 0.28, hf * 0.53);
            cr.line_to(wf * 0.44, hf * 0.69);
            cr.line_to(wf * 0.74, hf * 0.34);
            let _ = cr.stroke();
        } else {
            // Biểu tượng cây bút chỉnh sửa tối giản.
            cr.move_to(wf * 0.30, hf * 0.70);
            cr.line_to(wf * 0.34, hf * 0.56);
            cr.line_to(wf * 0.66, hf * 0.24);
            cr.line_to(wf * 0.76, hf * 0.34);
            cr.line_to(wf * 0.44, hf * 0.66);
            cr.close_path();
            let _ = cr.stroke();
        }
    });

    attach_hover(&area, &hovered);

    let click = gtk::GestureClick::new();
    let weak = Rc::downgrade(inner);
    click.connect_released(move |g, _, _, _| {
        g.set_state(gtk::EventSequenceState::Claimed);
        if let Some(inner) = weak.upgrade() {
            inner.edit_mode.set(!inner.edit_mode.get());
            rebuild(&inner);
        }
    });
    area.add_controller(click);
    area.upcast()
}

fn build_close_button(inner: &Rc<HomeInner>, slot: HomeSlot) -> gtk::Widget {
    let area = gtk::DrawingArea::new();
    area.set_content_width(CLOSE_BTN_SIZE as i32);
    area.set_content_height(CLOSE_BTN_SIZE as i32);
    area.set_cursor_from_name(Some("pointer"));
    area.set_tooltip_text(Some("Ẩn widget khỏi tab Chính"));

    let hovered = Rc::new(Cell::new(false));
    let hovered_draw = Rc::clone(&hovered);
    area.set_draw_func(move |_, cr, w, h| {
        let (wf, hf) = (f64::from(w), f64::from(h));
        let bg = if hovered_draw.get() {
            (0.95, 0.30, 0.22, 0.90)
        } else {
            (1.0, 1.0, 1.0, 0.18)
        };
        cr.arc(wf / 2.0, hf / 2.0, wf.min(hf) / 2.0, 0.0, std::f64::consts::TAU);
        cr.set_source_rgba(bg.0, bg.1, bg.2, bg.3);
        let _ = cr.fill();

        cr.set_source_rgba(1.0, 1.0, 1.0, 0.94);
        cr.set_line_width(1.5);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        cr.move_to(wf * 0.34, hf * 0.34);
        cr.line_to(wf * 0.66, hf * 0.66);
        cr.move_to(wf * 0.66, hf * 0.34);
        cr.line_to(wf * 0.34, hf * 0.66);
        let _ = cr.stroke();
    });

    attach_hover(&area, &hovered);

    let click = gtk::GestureClick::new();
    let weak = Rc::downgrade(inner);
    click.connect_released(move |g, _, _, _| {
        g.set_state(gtk::EventSequenceState::Claimed);
        if let Some(inner) = weak.upgrade() {
            let next = inner.layout.get().remove_slot(slot);
            (inner.on_layout_change)(next);
        }
    });
    area.add_controller(click);
    area.upcast()
}

fn build_restore_bar(inner: &Rc<HomeInner>, hidden: &[HomeSlot]) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.add_css_class("home-restore-bar");
    for &slot in hidden {
        row.append(&build_restore_chip(inner, slot));
    }
    row.upcast()
}

fn build_empty_state(inner: &Rc<HomeInner>, hidden: &[HomeSlot]) -> gtk::Widget {
    let col = gtk::Box::new(gtk::Orientation::Vertical, 8);
    col.set_halign(gtk::Align::Center);
    col.set_valign(gtk::Align::Center);

    let title = gtk::Label::new(Some("Đã ẩn hết widget tab Chính"));
    title.add_css_class("home-t14");
    col.append(&title);

    if hidden.is_empty() {
        let hint = gtk::Label::new(Some("Chưa có widget khả dụng"));
        hint.add_css_class("home-t12");
        hint.add_css_class("home-dim");
        col.append(&hint);
    } else {
        let hint = gtk::Label::new(Some("Bấm để thêm lại:"));
        hint.add_css_class("home-t12");
        hint.add_css_class("home-dim");
        col.append(&hint);

        let chips = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        chips.set_halign(gtk::Align::Center);
        for &slot in hidden {
            chips.append(&build_restore_chip(inner, slot));
        }
        col.append(&chips);
    }

    col.upcast()
}

fn build_restore_chip(inner: &Rc<HomeInner>, slot: HomeSlot) -> gtk::Widget {
    let chip = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    chip.add_css_class("home-chip");
    chip.set_cursor_from_name(Some("pointer"));
    let lbl = gtk::Label::new(Some(&format!("+ {}", slot_label(slot))));
    lbl.add_css_class("home-t11");
    chip.append(&lbl);

    let click = gtk::GestureClick::new();
    let weak = Rc::downgrade(inner);
    click.connect_released(move |g, _, _, _| {
        g.set_state(gtk::EventSequenceState::Claimed);
        if let Some(inner) = weak.upgrade() {
            let next = inner.layout.get().restore_slot(slot);
            (inner.on_layout_change)(next);
        }
    });
    chip.add_controller(click);
    chip.upcast()
}

fn attach_hover(area: &gtk::DrawingArea, hovered: &Rc<Cell<bool>>) {
    let motion = gtk::EventControllerMotion::new();
    let a1 = area.downgrade();
    let h1 = Rc::clone(hovered);
    motion.connect_enter(move |_, _, _| {
        h1.set(true);
        if let Some(a) = a1.upgrade() {
            a.queue_draw();
        }
    });
    let a2 = area.downgrade();
    let h2 = Rc::clone(hovered);
    motion.connect_leave(move |_| {
        h2.set(false);
        if let Some(a) = a2.upgrade() {
            a.queue_draw();
        }
    });
    area.add_controller(motion);
}

fn rounded_rect_path(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
    cr.arc(x + r, y + r, r, std::f64::consts::PI, 3.0 * std::f64::consts::FRAC_PI_2);
    cr.close_path();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_is_scoped_under_nusa_home_and_avoids_button_rules() {
        for raw_line in CSS.lines() {
            let line = raw_line.trim();
            if line.is_empty() || !line.contains('{') {
                continue;
            }
            let selector_part = line.split('{').next().unwrap_or("");
            for sel in selector_part.split(',') {
                let trimmed = sel.trim();
                assert!(
                    trimmed.starts_with(".nusa-home"),
                    "selector không cô lập dưới .nusa-home: {trimmed}"
                );
                assert!(
                    !trimmed.contains("button"),
                    "không dùng rule cho gtk::Button: {trimmed}"
                );
            }
        }
    }

    #[test]
    fn every_home_slot_has_a_non_empty_label() {
        for slot in HomeSlot::ALL {
            assert!(!slot_label(slot).is_empty(), "{slot:?}");
        }
    }
}
