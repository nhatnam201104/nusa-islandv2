//! Widget nội dung của notch (nền chung T5): dựng lười từng lớp qua hook, đặt vị trí theo
//! `layout`, ẩn những lớp không còn trong cross-fade. Vẽ và cắt do `stage` lo.

use std::collections::HashMap;

use gtk::prelude::*;
use gtk::{graphene, gsk};

use crate::feature::{CollapsedParts, FeatureId};
use crate::layout::{self, Layer};
use crate::metrics::{PanelSize, View};
use crate::shape::{Outline, Rect};

/// Widget của một lớp, do feature dựng (qua host).
pub enum LayerWidgets {
    View(gtk::Widget),
    Collapsed(CollapsedParts),
    /// Nội dung thu gọn phủ toàn thân (vd. OSD có thanh mức hoặc nhãn dài ở giữa).
    CollapsedBar(gtk::Widget),
}

impl LayerWidgets {
    fn all(&self) -> Vec<&gtk::Widget> {
        match self {
            LayerWidgets::View(w) | LayerWidgets::CollapsedBar(w) => vec![w],
            LayerWidgets::Collapsed(p) => vec![&p.left, &p.right],
        }
    }
}

/// Callback ra Controller. `build` gọi một lần cho mỗi lớp, kể cả khi trả `None` (lớp không có
/// chủ hoặc chủ không dựng gì: lớp đó trống). `on_active` báo lớp vừa vào/ra khỏi cây vẽ.
pub struct ContentHooks {
    pub build: Box<dyn Fn(Layer) -> Option<LayerWidgets>>,
    pub on_active: Box<dyn Fn(Layer, bool)>,
}

#[derive(Default)]
pub struct Layers {
    built: HashMap<Layer, Option<LayerWidgets>>,
}

impl Layers {
    pub fn is_built(&self, layer: Layer) -> bool {
        self.built.contains_key(&layer)
    }

    /// Gắn widget vào `parent`, ẩn cho tới khi lớp vào cross-fade ([`Self::show_only`]).
    pub fn insert(&mut self, layer: Layer, widgets: Option<LayerWidgets>, parent: &gtk::Widget) {
        for w in widgets.iter().flat_map(LayerWidgets::all) {
            w.set_child_visible(false);
            w.set_parent(parent);
        }
        self.built.insert(layer, widgets);
    }

    /// Widget của lớp, theo thứ tự vẽ.
    pub fn widgets(&self, layer: Layer) -> Vec<&gtk::Widget> {
        match self.built.get(&layer) {
            Some(Some(widgets)) => widgets.all(),
            _ => Vec::new(),
        }
    }

    /// Chỉ lớp trong `members` được vẽ và nhận chuột.
    pub fn show_only(&self, members: &[Layer]) {
        for (layer, widgets) in &self.built {
            for w in widgets.iter().flat_map(LayerWidgets::all) {
                w.set_child_visible(members.contains(layer));
            }
        }
    }

    /// Màn ở giữa mép trên đúng cỡ màn (riêng `View::Home` co giãn theo `home_width`); nội dung thu
    /// gọn đặt theo hình thu gọn riêng của chính feature đó (`collapsed_for`), nên khi cross-fade
    /// giữa hai bề rộng khác nhau lớp cũ không nhảy.
    pub fn allocate(&self, home_width: f64, collapsed_for: impl Fn(FeatureId) -> Outline) {
        for (&layer, widgets) in &self.built {
            let rect = match layer {
                Layer::View(View::Home) => layout::view_layer_rect(PanelSize {
                    width: home_width,
                    height: layout::HOME_HEIGHT,
                }),
                Layer::View(_) => layout::layer_rect(layer, &Outline::collapsed()),
                Layer::Collapsed(id) => layout::layer_rect(layer, &collapsed_for(id)),
            };
            match widgets {
                Some(LayerWidgets::View(w)) | Some(LayerWidgets::CollapsedBar(w)) => {
                    place(w, rect);
                }
                Some(LayerWidgets::Collapsed(parts)) => {
                    let (left, right) = layout::collapsed_regions(rect.w, rect.h);
                    place_centered(&parts.left, offset(left, rect));
                    place_centered(&parts.right, offset(right, rect));
                }
                None => {}
            }
        }
    }

    /// Gỡ mọi widget khỏi cha (khi stage bị huỷ).
    pub fn clear(&mut self) {
        for w in self.built.values().flatten().flat_map(LayerWidgets::all) {
            w.unparent();
        }
        self.built.clear();
    }
}

fn offset(r: Rect, by: Rect) -> Rect {
    Rect {
        x: r.x + by.x,
        y: r.y + by.y,
        ..r
    }
}

fn place(widget: &gtk::Widget, rect: Rect) {
    // GTK đòi đo trước khi cấp chỗ, dù cỡ đã định sẵn.
    widget.preferred_size();
    allocate_at(widget, rect);
}

/// Cỡ tự nhiên của widget, không vượt vùng, căn giữa trong vùng.
fn place_centered(widget: &gtk::Widget, region: Rect) {
    let (_, natural) = widget.preferred_size();
    let w = f64::from(natural.width()).min(region.w);
    let h = f64::from(natural.height()).min(region.h);
    allocate_at(
        widget,
        Rect {
            x: region.x + (region.w - w) / 2.0,
            y: region.y + (region.h - h) / 2.0,
            w,
            h,
        },
    );
}

fn allocate_at(widget: &gtk::Widget, r: Rect) {
    let at = gsk::Transform::new().translate(&graphene::Point::new(r.x as f32, r.y as f32));
    widget.allocate(r.w.round() as i32, r.h.round() as i32, -1, Some(at));
}
