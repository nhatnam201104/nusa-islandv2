//! Máy trạng thái thuần, bất biến cho feature `notifications`.

use std::collections::HashSet;

use super::protocol::{
    DEFAULT_BANNER_PREVIEW, DEFAULT_ENABLED, DEFAULT_MAX_ITEMS, MAX_MAX_ITEMS, MIN_MAX_ITEMS,
    NotificationItem, NotificationUrgency, NotificationsIn, NotificationsOut,
};
use crate::feature::{ActivityKind, ActivityUpdate};

/// Thời lượng hiện nhanh thông báo mới trên notch thu gọn (ms).
pub const SHORT_BANNER_MS: u32 = 3000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationsState {
    pub items: Vec<NotificationItem>,
    pub latest_banner: Option<NotificationItem>,
    pub enabled: bool,
    pub banner_preview: bool,
    pub dnd: bool,
    pub max_items: usize,
}

impl Default for NotificationsState {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationsEvent {
    Inbound(NotificationsIn),
    ClickRow(u64),
    DismissRow(u64),
    ClearAll,
    ToggleDnd,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationsEffect {
    Send(NotificationsOut),
    Activity(ActivityUpdate),
    NotifyView,
    NotifyBanner,
}

fn activity_off() -> ActivityUpdate {
    ActivityUpdate {
        on: false,
        kind: ActivityKind::Short { ms: 0 },
    }
}

impl NotificationsState {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            latest_banner: None,
            enabled: DEFAULT_ENABLED,
            banner_preview: DEFAULT_BANNER_PREVIEW,
            dnd: false,
            max_items: DEFAULT_MAX_ITEMS,
        }
    }

    pub fn has_clearable_items(&self) -> bool {
        self.items.iter().any(|item| !item.resident)
    }

    pub fn apply(mut self, event: NotificationsEvent) -> (Self, Vec<NotificationsEffect>) {
        let mut effects = Vec::new();
        match event {
            NotificationsEvent::Inbound(NotificationsIn::Config {
                enabled,
                banner_preview,
                dnd,
                max_items,
            }) => {
                self.enabled = enabled;
                self.banner_preview = banner_preview;
                self.dnd = dnd;
                self.max_items = max_items.clamp(MIN_MAX_ITEMS, MAX_MAX_ITEMS);
                if !self.enabled {
                    self.items.clear();
                    self.latest_banner = None;
                    effects.push(NotificationsEffect::Activity(activity_off()));
                    effects.push(NotificationsEffect::NotifyBanner);
                } else {
                    self.items.truncate(self.max_items);
                    if !self.banner_preview
                        || (self.dnd
                            && self
                                .latest_banner
                                .as_ref()
                                .is_some_and(|b| b.urgency != NotificationUrgency::Critical))
                    {
                        effects.push(NotificationsEffect::Activity(activity_off()));
                    }
                }
                effects.push(NotificationsEffect::NotifyView);
            }
            NotificationsEvent::Inbound(NotificationsIn::Sync { items }) => {
                if !self.enabled {
                    return (self, effects);
                }
                let mut seen = HashSet::new();
                let mut next = Vec::with_capacity(items.len().min(self.max_items));
                for item in items {
                    if seen.insert(item.id) {
                        next.push(item);
                        if next.len() >= self.max_items {
                            break;
                        }
                    }
                }
                self.items = next;
                if let Some(banner) = &self.latest_banner
                    && !self.items.iter().any(|it| it.id == banner.id)
                {
                    self.latest_banner = None;
                    effects.push(NotificationsEffect::Activity(activity_off()));
                    effects.push(NotificationsEffect::NotifyBanner);
                }
                effects.push(NotificationsEffect::NotifyView);
            }
            NotificationsEvent::Inbound(NotificationsIn::Incoming { item }) => {
                if !self.enabled {
                    return (self, effects);
                }
                self.items.retain(|it| it.id != item.id);
                self.items.insert(0, item.clone());
                self.items.truncate(self.max_items);

                let should_banner = self.banner_preview
                    && item.urgency != NotificationUrgency::Low
                    && (!self.dnd || item.urgency == NotificationUrgency::Critical);
                self.latest_banner = Some(item);

                effects.push(NotificationsEffect::NotifyView);
                effects.push(NotificationsEffect::NotifyBanner);
                if should_banner {
                    effects.push(NotificationsEffect::Activity(ActivityUpdate {
                        on: true,
                        kind: ActivityKind::Short {
                            ms: SHORT_BANNER_MS,
                        },
                    }));
                }
            }
            NotificationsEvent::ClickRow(id) => {
                let mut changed = false;
                if let Some(idx) = self.items.iter().position(|it| it.id == id)
                    && !self.items[idx].resident
                {
                    self.items.remove(idx);
                    changed = true;
                }
                if self.latest_banner.as_ref().is_some_and(|b| b.id == id) {
                    self.latest_banner = None;
                    effects.push(NotificationsEffect::NotifyBanner);
                }
                effects.push(NotificationsEffect::Send(NotificationsOut::Activate { id }));
                effects.push(NotificationsEffect::Activity(activity_off()));
                if changed {
                    effects.push(NotificationsEffect::NotifyView);
                }
            }
            NotificationsEvent::DismissRow(id) => {
                let before = self.items.len();
                self.items.retain(|it| it.id != id);
                if self.latest_banner.as_ref().is_some_and(|b| b.id == id) {
                    self.latest_banner = None;
                    effects.push(NotificationsEffect::Activity(activity_off()));
                    effects.push(NotificationsEffect::NotifyBanner);
                }
                effects.push(NotificationsEffect::Send(NotificationsOut::Dismiss { id }));
                if self.items.len() != before {
                    effects.push(NotificationsEffect::NotifyView);
                }
            }
            NotificationsEvent::ClearAll => {
                self.items.retain(|it| it.resident);
                if self.latest_banner.as_ref().is_some_and(|b| !b.resident) {
                    self.latest_banner = None;
                    effects.push(NotificationsEffect::NotifyBanner);
                }
                effects.push(NotificationsEffect::Send(NotificationsOut::Clear));
                effects.push(NotificationsEffect::Activity(activity_off()));
                effects.push(NotificationsEffect::NotifyView);
            }
            NotificationsEvent::ToggleDnd => {
                self.dnd = !self.dnd;
                effects.push(NotificationsEffect::Send(NotificationsOut::SetDnd {
                    dnd: self.dnd,
                }));
                if self.dnd {
                    effects.push(NotificationsEffect::Activity(activity_off()));
                }
                effects.push(NotificationsEffect::NotifyView);
            }
        }
        (self, effects)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u64, urgency: NotificationUrgency, resident: bool) -> NotificationItem {
        NotificationItem {
            id,
            app_name: format!("App {id}"),
            icon: Some("dialog-information-symbolic".to_owned()),
            title: format!("Title {id}"),
            body: format!("Body {id}"),
            timestamp_ms: 1000 * (id as i64),
            urgency,
            resident,
        }
    }

    #[test]
    fn incoming_prepends_dedups_caps_and_respects_dnd_and_low_urgency() {
        let s = NotificationsState::new();
        let (s, fx) = s.apply(NotificationsEvent::Inbound(NotificationsIn::Incoming {
            item: item(1, NotificationUrgency::Normal, false),
        }));
        assert_eq!(s.items.len(), 1);
        assert_eq!(s.latest_banner.as_ref().map(|b| b.id), Some(1));
        assert!(fx.contains(&NotificationsEffect::Activity(ActivityUpdate {
            on: true,
            kind: ActivityKind::Short { ms: SHORT_BANNER_MS },
        })));

        // Low urgency cập nhật danh sách nhưng không bật banner thu gọn.
        let (s, fx) = s.apply(NotificationsEvent::Inbound(NotificationsIn::Incoming {
            item: item(2, NotificationUrgency::Low, false),
        }));
        assert_eq!(s.items.iter().map(|i| i.id).collect::<Vec<_>>(), [2, 1]);
        assert!(!fx.iter().any(|e| matches!(e, NotificationsEffect::Activity(u) if u.on)));

        // DND chặn Normal nhưng cho phép Critical.
        let (s, _) = s.apply(NotificationsEvent::ToggleDnd);
        assert!(s.dnd);
        let (s, fx) = s.apply(NotificationsEvent::Inbound(NotificationsIn::Incoming {
            item: item(3, NotificationUrgency::Normal, false),
        }));
        assert!(!fx.iter().any(|e| matches!(e, NotificationsEffect::Activity(u) if u.on)));

        let (s, fx) = s.apply(NotificationsEvent::Inbound(NotificationsIn::Incoming {
            item: item(4, NotificationUrgency::Critical, false),
        }));
        assert!(fx.contains(&NotificationsEffect::Activity(ActivityUpdate {
            on: true,
            kind: ActivityKind::Short { ms: SHORT_BANNER_MS },
        })));
        assert_eq!(s.items[0].id, 4);
    }

    #[test]
    fn sync_dedups_caps_and_clears_stale_banner() {
        let (s, _) = NotificationsState::new().apply(NotificationsEvent::Inbound(
            NotificationsIn::Incoming {
                item: item(99, NotificationUrgency::Normal, false),
            },
        ));
        let (s, _) = s.apply(NotificationsEvent::Inbound(NotificationsIn::Config {
            enabled: true,
            banner_preview: true,
            dnd: false,
            max_items: 10,
        }));
        let dup_items: Vec<_> = (1..=12)
            .chain(std::iter::once(1))
            .map(|id| item(id, NotificationUrgency::Normal, false))
            .collect();
        let (s, fx) = s.apply(NotificationsEvent::Inbound(NotificationsIn::Sync {
            items: dup_items,
        }));
        assert_eq!(s.items.len(), 10);
        assert!(s.latest_banner.is_none());
        assert!(fx.contains(&NotificationsEffect::Activity(activity_off())));
    }

    #[test]
    fn click_dismiss_clear_and_disabled_behave_cleanly() {
        let s = NotificationsState::new();
        let (s, _) = s.apply(NotificationsEvent::Inbound(NotificationsIn::Sync {
            items: vec![
                item(1, NotificationUrgency::Normal, false),
                item(2, NotificationUrgency::Normal, true),
            ],
        }));
        assert!(s.has_clearable_items());

        // Bấm hàng resident giữ lại mục đó, bấm hàng thường xoá khỏi danh sách.
        let (s, fx) = s.apply(NotificationsEvent::ClickRow(2));
        assert_eq!(s.items.len(), 2);
        assert!(fx.contains(&NotificationsEffect::Send(NotificationsOut::Activate { id: 2 })));

        let (s, fx) = s.apply(NotificationsEvent::ClickRow(1));
        assert_eq!(s.items.iter().map(|i| i.id).collect::<Vec<_>>(), [2]);
        assert!(fx.contains(&NotificationsEffect::Send(NotificationsOut::Activate { id: 1 })));

        // Thêm lại mục thường rồi ClearAll -> chỉ giữ mục resident.
        let (s, _) = s.apply(NotificationsEvent::Inbound(NotificationsIn::Incoming {
            item: item(3, NotificationUrgency::High, false),
        }));
        let (s, fx) = s.apply(NotificationsEvent::ClearAll);
        assert_eq!(s.items.iter().map(|i| i.id).collect::<Vec<_>>(), [2]);
        assert!(!s.has_clearable_items());
        assert!(fx.contains(&NotificationsEffect::Send(NotificationsOut::Clear)));

        // Xoá thẳng mục resident.
        let (s, fx) = s.apply(NotificationsEvent::DismissRow(2));
        assert!(s.items.is_empty());
        assert!(fx.contains(&NotificationsEffect::Send(NotificationsOut::Dismiss { id: 2 })));

        // Tắt enabled -> xoá rỗng và bỏ qua sync/incoming mới.
        let (s, _) = s.apply(NotificationsEvent::Inbound(NotificationsIn::Config {
            enabled: false,
            banner_preview: true,
            dnd: false,
            max_items: 50,
        }));
        let (s, fx) = s.apply(NotificationsEvent::Inbound(NotificationsIn::Incoming {
            item: item(5, NotificationUrgency::Critical, false),
        }));
        assert!(s.items.is_empty());
        assert!(fx.is_empty());
    }
}
