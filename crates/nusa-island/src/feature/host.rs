//! Nối các feature với Controller (nền chung T2): chuyển tin vào đúng feature, gắn id vào tin ra,
//! log và activity, báo ẩn/hiện layer, giữ bảng ai là chủ màn/ô nào. Controller chỉ gọi host,
//! không gọi thẳng feature nào.
//!
//! Một feature panic thì host bắt lại, ghi log lỗi và tắt hẳn feature đó; các feature khác chạy tiếp.

use std::cell::Cell;
use std::collections::HashMap;
use std::panic::{self, AssertUnwindSafe};
use std::rc::Rc;

use super::{
    ActivityUpdate, CollapsedParts, Contributions, Feature, FeatureId, FeatureIn, FeatureOut,
    HomeSlot, Ports, ViewTarget,
};
use crate::layout;
use crate::metrics::View;
use crate::protocol::LogLevel;

/// Cổng của Controller. Host chia ra thành [`Ports`] riêng cho từng feature.
#[derive(Clone)]
pub struct HostPorts {
    pub send: Rc<dyn Fn(FeatureOut)>,
    pub log: Rc<dyn Fn(LogLevel, String)>,
    pub activity: Rc<dyn Fn(FeatureId, ActivityUpdate)>,
    pub select: Rc<dyn Fn(View)>,
}

pub struct Host {
    slots: Vec<Slot>,
    ports: HostPorts,
    is_started: Cell<bool>,
    view_owners: HashMap<View, FeatureId>,
    slot_owners: HashMap<HomeSlot, FeatureId>,
    home_slot_active: Cell<[bool; HomeSlot::COUNT]>,
}

struct Slot {
    feature: Rc<dyn Feature>,
    contributions: Contributions,
    collapsed_width: Option<f64>,
    has_failed: Rc<Cell<bool>>,
}

impl Host {
    /// Hai feature trùng id: chỉ giữ cái đầu. Hai feature nhận cùng một màn hay ô: cái đầu làm chủ.
    /// Cả hai trường hợp đều ghi log lỗi, vì đó là lỗi lắp ráp chứ không phải lỗi lúc chạy.
    pub fn new(features: Vec<Rc<dyn Feature>>, ports: HostPorts) -> Self {
        let mut host = Self {
            slots: Vec::new(),
            ports,
            is_started: Cell::new(false),
            view_owners: HashMap::new(),
            slot_owners: HashMap::new(),
            home_slot_active: Cell::new([false; HomeSlot::COUNT]),
        };
        for feature in features {
            host.register(feature);
        }
        host
    }

    fn register(&mut self, feature: Rc<dyn Feature>) {
        let id = feature.id();
        if self.slot(id).is_some() {
            self.error(format!(
                "feature {} registered twice, keeping the first",
                id.as_str()
            ));
            return;
        }
        let contributions = feature.contributions();
        for &view in &contributions.views {
            claim(&mut self.view_owners, view, id, &self.ports.log, "view");
        }
        for &home_slot in &contributions.home_slots {
            claim(
                &mut self.slot_owners,
                home_slot,
                id,
                &self.ports.log,
                "home slot",
            );
        }
        let collapsed_width = if contributions.collapsed {
            feature
                .collapsed_width()
                .and_then(layout::clamp_collapsed_width)
        } else {
            None
        };
        self.slots.push(Slot {
            feature,
            contributions,
            collapsed_width,
            has_failed: Rc::new(Cell::new(false)),
        });
    }

    /// Gọi `start` của mọi feature, chỉ lần đầu (extension có thể gửi `hello` lại).
    pub fn start(&self) {
        if self.is_started.replace(true) {
            return;
        }
        for slot in &self.slots {
            let ports = self.ports_for(slot);
            self.call(slot, "start", |f| f.start(ports));
        }
    }

    /// Chuyển tin cho feature có id trùng. Không có feature đó thì ghi log và bỏ.
    pub fn dispatch(&self, msg: &FeatureIn) {
        let id = msg.id();
        match self.slot(id) {
            Some(slot) => {
                self.call(slot, "on_message", |f| f.on_message(msg));
            }
            None => self.warn(format!("no feature {} for message, dropped", id.as_str())),
        }
    }

    /// Layer ẩn/hiện: báo mọi feature.
    pub fn set_visible(&self, on: bool) {
        for slot in &self.slots {
            self.call(slot, "set_visible", |f| f.set_visible(on));
        }
    }

    /// Báo cho `owner` rằng một phần giao diện của nó vừa hiện/ẩn. Ai là chủ: xem `owner_of_*`.
    pub fn set_active(&self, owner: FeatureId, target: ViewTarget, on: bool) {
        if let Some(slot) = self.slot(owner) {
            self.call(slot, "set_active", |f| f.set_active(target, on));
        }
    }

    /// Màn home vừa hiện/ẩn: báo mọi feature đang giữ một ô trên home.
    pub fn set_home_active(&self, on: bool) {
        self.sync_home_active(on, &HomeSlot::ALL);
    }

    /// Đồng bộ trạng thái `set_active(HomeSlot(..))` theo danh sách ô thật sự đang hiện trên màn
    /// `Home`, chỉ gọi feature khi trạng thái active của ô đó đổi (ẩn ô đi sẽ tắt timer ngay).
    pub fn sync_home_active(&self, is_home_shown: bool, active_slots: &[HomeSlot]) {
        let mut current = self.home_slot_active.get();
        for slot in HomeSlot::ALL {
            let desired = is_home_shown && active_slots.contains(&slot);
            let idx = slot.index();
            if current[idx] == desired {
                continue;
            }
            current[idx] = desired;
            self.home_slot_active.set(current);
            if let Some(owner) = self.owner_of_slot(slot) {
                self.set_active(owner, ViewTarget::HomeSlot(slot), desired);
            }
        }
    }

    /// Danh sách các ô `Home` đã có feature làm chủ, giữ thứ tự chuẩn [`HomeSlot::ALL`].
    pub fn owned_home_slots(&self) -> Vec<HomeSlot> {
        HomeSlot::ALL
            .into_iter()
            .filter(|&slot| self.slot_owners.contains_key(&slot))
            .collect()
    }

    pub fn owner_of_view(&self, view: View) -> Option<FeatureId> {
        self.view_owners.get(&view).copied()
    }

    pub fn owner_of_slot(&self, home_slot: HomeSlot) -> Option<FeatureId> {
        self.slot_owners.get(&home_slot).copied()
    }

    /// Danh sách các màn đã có chủ (để dựng thanh tab).
    pub fn owned_views(&self) -> Vec<View> {
        self.view_owners.keys().copied().collect()
    }

    /// Feature có nội dung cho dạng thu gọn (và đang chạy).
    pub fn has_collapsed(&self, id: FeatureId) -> bool {
        self.slot(id)
            .is_some_and(|s| s.contributions.collapsed && !s.has_failed.get())
    }

    /// Widget của màn, do chủ của nó dựng. Màn không có chủ, chủ đã hỏng hoặc không dựng gì: `None`.
    pub fn build_view(&self, view: View) -> Option<gtk::Widget> {
        let slot = self.slot(self.owner_of_view(view)?)?;
        self.call(slot, "build_view", |f| f.build_view(view))
            .flatten()
    }

    /// Widget của một ô trên màn home, do chủ của ô đó dựng.
    pub fn build_home_slot(&self, home_slot: HomeSlot) -> Option<gtk::Widget> {
        let slot = self.slot(self.owner_of_slot(home_slot)?)?;
        self.call(slot, "build_home_slot", |f| f.build_home_slot(home_slot))
            .flatten()
    }

    pub fn build_collapsed(&self, id: FeatureId) -> Option<CollapsedParts> {
        if !self.has_collapsed(id) {
            return None;
        }
        self.call(self.slot(id)?, "build_collapsed", |f| f.build_collapsed())
            .flatten()
    }

    /// Nội dung dạng thu gọn phủ toàn thân (vd. OSD Mốc 3). `None` nếu feature dùng [`Self::build_collapsed`].
    pub fn build_collapsed_bar(&self, id: FeatureId) -> Option<gtk::Widget> {
        if !self.has_collapsed(id) {
            return None;
        }
        self.call(self.slot(id)?, "build_collapsed_bar", |f| {
            f.build_collapsed_bar()
        })
        .flatten()
    }

    /// Bề rộng thu gọn riêng của một feature (đã kẹp hợp lệ). `None` nếu dùng chuẩn hoặc đã hỏng.
    pub fn collapsed_width(&self, id: FeatureId) -> Option<f64> {
        self.slot(id)
            .filter(|s| s.contributions.collapsed && !s.has_failed.get())
            .and_then(|s| s.collapsed_width)
    }

    /// Bảng bề rộng thu gọn riêng của mọi feature, theo thứ tự [`FeatureId::ALL`].
    pub fn collapsed_widths(&self) -> [Option<f64>; FeatureId::COUNT] {
        std::array::from_fn(|i| self.collapsed_width(FeatureId::ALL[i]))
    }

    /// Màn, ô home, vùng thu gọn của từng feature, theo thứ tự đăng ký.
    pub fn contributions(&self) -> impl Iterator<Item = (FeatureId, &Contributions)> {
        self.slots
            .iter()
            .map(|s| (s.feature.id(), &s.contributions))
    }

    /// `false` sau khi feature panic: host không gọi nó nữa và bỏ mọi thứ nó gửi qua cổng.
    pub fn is_running(&self, id: FeatureId) -> bool {
        self.slot(id).is_some_and(|s| !s.has_failed.get())
    }

    fn slot(&self, id: FeatureId) -> Option<&Slot> {
        self.slots.iter().find(|s| s.feature.id() == id)
    }

    /// Gọi feature, bắt panic. `None` khi feature đã hỏng hoặc vừa panic.
    fn call<T>(&self, slot: &Slot, what: &str, f: impl FnOnce(&dyn Feature) -> T) -> Option<T> {
        if slot.has_failed.get() {
            return None;
        }
        let feature = &*slot.feature;
        let result = panic::catch_unwind(AssertUnwindSafe(|| f(feature)));
        if result.is_err() {
            slot.has_failed.set(true);
            self.error(format!(
                "feature {} panicked in {what}, disabled until restart",
                feature.id().as_str()
            ));
        }
        result.ok()
    }

    fn ports_for(&self, slot: &Slot) -> Ports {
        let id = slot.feature.id();
        let flag = &slot.has_failed;
        let HostPorts {
            send,
            log,
            activity,
            select,
        } = self.ports.clone();
        let (log_flag, feature_log) = (Rc::clone(flag), Rc::clone(&log));
        Ports {
            send: unless_failed(flag, move |msg: FeatureOut| {
                if msg.id() == id {
                    send(msg);
                } else {
                    log(
                        LogLevel::Error,
                        format!(
                            "feature {} tried to send a {} message, dropped",
                            id.as_str(),
                            msg.id().as_str()
                        ),
                    );
                }
            }),
            log: Rc::new(move |level, msg| {
                if !log_flag.get() {
                    feature_log(level, format!("{}: {msg}", id.as_str()));
                }
            }),
            activity: unless_failed(flag, move |update| activity(id, update)),
            select: unless_failed(flag, move |view| select(view)),
        }
    }

    fn warn(&self, msg: String) {
        (self.ports.log)(LogLevel::Warn, msg);
    }

    fn error(&self, msg: String) {
        (self.ports.log)(LogLevel::Error, msg);
    }
}

/// Cổng của feature đã hỏng (panic) thì im: mọi lời gọi bị bỏ.
fn unless_failed<A: 'static>(flag: &Rc<Cell<bool>>, f: impl Fn(A) + 'static) -> Rc<dyn Fn(A)> {
    let flag = Rc::clone(flag);
    Rc::new(move |arg| {
        if !flag.get() {
            f(arg);
        }
    })
}

fn claim<K: std::hash::Hash + Eq + Copy + std::fmt::Debug>(
    owners: &mut HashMap<K, FeatureId>,
    key: K,
    id: FeatureId,
    log: &Rc<dyn Fn(LogLevel, String)>,
    what: &str,
) {
    match owners.get(&key) {
        Some(owner) if *owner != id => log(
            LogLevel::Error,
            format!(
                "{what} {key:?} claimed by {} and {}, keeping {}",
                owner.as_str(),
                id.as_str(),
                owner.as_str()
            ),
        ),
        Some(_) => {}
        None => {
            owners.insert(key, id);
        }
    }
}

#[cfg(test)]
mod tests;
