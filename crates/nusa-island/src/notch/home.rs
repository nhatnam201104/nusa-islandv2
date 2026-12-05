//! Màn home 1050 × 146 chia 5 ô có chủ cố định (nền chung T7).
//!
//! Bốn vạch chia dọc vẽ trực tiếp tại x = 224, 483, 654, 825 (từ y = 35 tới y = 138, theo video và
//! `views/home.py` của spike). Ô chưa có chủ để trống; vạch chia vẫn vẽ và bố cục không co giãn.

use std::cell::RefCell;

use gtk::prelude::*;

use crate::feature::HomeSlot;
use crate::layout::{self, HOME_DIVIDER_BOTTOM, HOME_DIVIDER_TOP, HOME_DIVIDERS_X};
use crate::metrics::View;

const DIVIDER_ALPHA: f64 = 0.10;

pub struct HomeView {
    fixed: gtk::Fixed,
    slots: RefCell<[Option<gtk::Widget>; HomeSlot::COUNT]>,
}

impl Default for HomeView {
    fn default() -> Self {
        Self::new()
    }
}

impl HomeView {
    pub fn new() -> Self {
        let size = View::Home.size();
        let fixed = gtk::Fixed::new();
        fixed.set_size_request(size.width as i32, size.height as i32);

        let dividers = gtk::DrawingArea::new();
        dividers.set_content_width(size.width as i32);
        dividers.set_content_height(size.height as i32);
        dividers.set_can_target(false);
        dividers.set_draw_func(|_, cr, _, _| {
            cr.set_source_rgba(1.0, 1.0, 1.0, DIVIDER_ALPHA);
            let h = HOME_DIVIDER_BOTTOM - HOME_DIVIDER_TOP;
            for x in HOME_DIVIDERS_X {
                cr.rectangle(x, HOME_DIVIDER_TOP, 1.0, h);
            }
            let _ = cr.fill();
        });
        fixed.put(&dividers, 0.0, 0.0);

        Self {
            fixed,
            slots: RefCell::new(std::array::from_fn(|_| None)),
        }
    }

    pub fn widget(&self) -> gtk::Widget {
        self.fixed.clone().upcast()
    }

    /// Đặt hoặc gỡ (`None`) widget cho một trong 5 ô cố định.
    pub fn set_slot(&self, slot: HomeSlot, widget: Option<gtk::Widget>) {
        let mut slots = self.slots.borrow_mut();
        if let Some(old) = slots[slot.index()].take() {
            self.fixed.remove(&old);
        }
        if let Some(w) = widget {
            let r = layout::home_slot_rect(slot);
            w.set_size_request(r.w as i32, r.h as i32);
            self.fixed.put(&w, r.x, r.y);
            slots[slot.index()] = Some(w);
        }
    }
}
