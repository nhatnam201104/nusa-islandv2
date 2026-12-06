//! Máy trạng thái thuần (bất biến) cho feature `tray` (Mốc 6b).

use super::db::TrayItem;
use super::protocol::{
    DEFAULT_ENABLED, DEFAULT_MAX_ITEMS, MAX_MAX_ITEMS, MAX_URIS_PER_MESSAGE, MIN_MAX_ITEMS,
    is_valid_file_uri,
};
use crate::metrics::View;

/// Trạng thái thuần của feature `tray`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayState {
    pub items: Vec<TrayItem>,
    pub enabled: bool,
    pub max_items: usize,
    pub loaded: bool,
}

impl Default for TrayState {
    fn default() -> Self {
        Self::new()
    }
}

impl TrayState {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            enabled: DEFAULT_ENABLED,
            max_items: DEFAULT_MAX_ITEMS,
            loaded: false,
        }
    }

    /// Chuyển trạng thái thuần `apply(self, event, now_ms) -> (Self, Vec<TrayEffect>)`.
    pub fn apply(mut self, event: TrayEvent, now_ms: i64) -> (Self, Vec<TrayEffect>) {
        let mut effects = Vec::new();
        match event {
            TrayEvent::Loaded(items) => {
                let needs_prune = items.len() > self.max_items;
                self.items = items;
                self.loaded = true;
                if needs_prune {
                    effects.push(TrayEffect::DbPrune {
                        max_items: self.max_items,
                    });
                }
                effects.push(TrayEffect::SendStatus {
                    count: self.items.len(),
                });
                effects.push(TrayEffect::NotifyView);
            }
            TrayEvent::DbSynced(items) => {
                self.items = items;
                self.loaded = true;
                effects.push(TrayEffect::SendStatus {
                    count: self.items.len(),
                });
                effects.push(TrayEffect::NotifyView);
            }
            TrayEvent::DndHover { active } => {
                if active && self.enabled {
                    effects.push(TrayEffect::SelectView(View::Tray));
                }
            }
            TrayEvent::SetConfig { enabled, max_items } => {
                self.enabled = enabled;
                let clamped = max_items.clamp(MIN_MAX_ITEMS, MAX_MAX_ITEMS);
                let old = self.max_items;
                self.max_items = clamped;
                if clamped < old {
                    effects.push(TrayEffect::DbPrune { max_items: clamped });
                }
            }
            TrayEvent::AddUris { uris } => {
                if self.enabled {
                    let valid: Vec<String> = uris
                        .into_iter()
                        .filter(|u| is_valid_file_uri(u))
                        .take(MAX_URIS_PER_MESSAGE)
                        .collect();
                    if !valid.is_empty() {
                        effects.push(TrayEffect::DbAddUris {
                            uris: valid,
                            now_ms,
                            max_items: self.max_items,
                        });
                    }
                }
            }
            TrayEvent::DeleteItem(id) => {
                if self.items.iter().any(|item| item.id == id) {
                    effects.push(TrayEffect::DbDelete(id));
                }
            }
            TrayEvent::Clear => {
                if !self.items.is_empty() {
                    effects.push(TrayEffect::DbClear);
                }
            }
        }
        (self, effects)
    }
}

/// Sự kiện đầu vào của máy trạng thái `TrayState`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayEvent {
    Loaded(Vec<TrayItem>),
    DbSynced(Vec<TrayItem>),
    DndHover { active: bool },
    SetConfig { enabled: bool, max_items: usize },
    AddUris { uris: Vec<String> },
    DeleteItem(i64),
    Clear,
}

/// Hiệu ứng phụ phát ra từ `TrayState::apply` để tầng `mod.rs` / `service.rs` thực thi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayEffect {
    #[allow(dead_code)]
    DbLoad,
    DbAddUris {
        uris: Vec<String>,
        now_ms: i64,
        max_items: usize,
    },
    DbPrune {
        max_items: usize,
    },
    DbDelete(i64),
    DbClear,
    SelectView(View),
    SendStatus {
        count: usize,
    },
    NotifyView,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_item(id: i64, name: &str) -> TrayItem {
        TrayItem {
            id,
            uri: format!("file:///tmp/{name}"),
            display_name: name.to_owned(),
            mime_type: "text/plain".to_owned(),
            added_at_ms: id * 100,
        }
    }

    #[test]
    fn loaded_and_synced_update_state_emit_status_and_notify_view() {
        let state = TrayState::default();
        assert!(state.enabled);
        assert_eq!(state.max_items, DEFAULT_MAX_ITEMS);
        assert!(!state.loaded);

        let rows = vec![sample_item(1, "a.txt"), sample_item(2, "b.png")];
        let (state, fx) = state.apply(TrayEvent::Loaded(rows.clone()), 1000);
        assert!(state.loaded);
        assert_eq!(state.items, rows);
        assert_eq!(
            fx,
            vec![
                TrayEffect::SendStatus { count: 2 },
                TrayEffect::NotifyView
            ]
        );

        let rows2 = vec![sample_item(3, "c.pdf")];
        let (state, fx) = state.apply(TrayEvent::DbSynced(rows2.clone()), 2000);
        assert_eq!(state.items, rows2);
        assert_eq!(
            fx,
            vec![
                TrayEffect::SendStatus { count: 1 },
                TrayEffect::NotifyView
            ]
        );

        // Nếu Loaded vượt quá max_items đã cấu hình trước đó thì phát DbPrune.
        let (state, _) = state.apply(
            TrayEvent::SetConfig {
                enabled: true,
                max_items: MIN_MAX_ITEMS,
            },
            2500,
        );
        let many: Vec<TrayItem> = (1..=12).map(|i| sample_item(i, &format!("f{i}.txt"))).collect();
        let (_state, fx) = state.apply(TrayEvent::Loaded(many), 3000);
        assert_eq!(
            fx,
            vec![
                TrayEffect::DbPrune {
                    max_items: MIN_MAX_ITEMS
                },
                TrayEffect::SendStatus { count: 12 },
                TrayEffect::NotifyView,
            ]
        );
    }

    #[test]
    fn dnd_hover_selects_tray_only_when_active_and_enabled() {
        let state = TrayState::new();

        let (state, fx) = state.apply(TrayEvent::DndHover { active: false }, 10);
        assert!(fx.is_empty());

        let (state, fx) = state.apply(TrayEvent::DndHover { active: true }, 20);
        assert_eq!(fx, vec![TrayEffect::SelectView(View::Tray)]);

        let (state, _) = state.apply(
            TrayEvent::SetConfig {
                enabled: false,
                max_items: 50,
            },
            30,
        );
        let (_state, fx) = state.apply(TrayEvent::DndHover { active: true }, 40);
        assert!(fx.is_empty());
    }

    #[test]
    fn set_config_clamps_and_prunes_only_on_decrease() {
        let state = TrayState::new();

        let (state, fx) = state.apply(
            TrayEvent::SetConfig {
                enabled: true,
                max_items: 999,
            },
            1,
        );
        assert_eq!(state.max_items, MAX_MAX_ITEMS);
        assert!(fx.is_empty());

        let (state, fx) = state.apply(
            TrayEvent::SetConfig {
                enabled: true,
                max_items: 25,
            },
            2,
        );
        assert_eq!(state.max_items, 25);
        assert_eq!(fx, vec![TrayEffect::DbPrune { max_items: 25 }]);

        let (state, fx) = state.apply(
            TrayEvent::SetConfig {
                enabled: true,
                max_items: 2,
            },
            3,
        );
        assert_eq!(state.max_items, MIN_MAX_ITEMS);
        assert_eq!(
            fx,
            vec![TrayEffect::DbPrune {
                max_items: MIN_MAX_ITEMS
            }]
        );

        let (_state, fx) = state.apply(
            TrayEvent::SetConfig {
                enabled: false,
                max_items: MIN_MAX_ITEMS,
            },
            4,
        );
        assert!(fx.is_empty());
    }

    #[test]
    fn add_uris_delete_and_clear_respect_enabled_and_boundaries() {
        let state = TrayState::new();

        // Lọc các URI không hợp lệ & rỗng -> không phát DbAddUris.
        let (state, fx) = state.apply(
            TrayEvent::AddUris {
                uris: vec!["https://example.com/a".into(), "/tmp/raw".into()],
            },
            100,
        );
        assert!(fx.is_empty());

        let (state, fx) = state.apply(
            TrayEvent::AddUris {
                uris: vec![
                    "https://invalid".into(),
                    "file:///tmp/valid.txt".into(),
                ],
            },
            200,
        );
        assert_eq!(
            fx,
            vec![TrayEffect::DbAddUris {
                uris: vec!["file:///tmp/valid.txt".into()],
                now_ms: 200,
                max_items: DEFAULT_MAX_ITEMS,
            }]
        );

        // Khi tắt tray-enabled -> AddUris bỏ qua.
        let (disabled, _) = state.apply(
            TrayEvent::SetConfig {
                enabled: false,
                max_items: 50,
            },
            250,
        );
        let (_disabled, fx) = disabled.apply(
            TrayEvent::AddUris {
                uris: vec!["file:///tmp/valid.txt".into()],
            },
            300,
        );
        assert!(fx.is_empty());

        // Delete & Clear khi có hoặc không có mục.
        let (empty_state, fx) = TrayState::new().apply(TrayEvent::Clear, 1);
        assert!(fx.is_empty());
        let (_empty_state, fx) = empty_state.apply(TrayEvent::DeleteItem(99), 2);
        assert!(fx.is_empty());

        let (populated, _) = TrayState::new().apply(
            TrayEvent::Loaded(vec![sample_item(10, "x.txt")]),
            3,
        );
        let (populated, fx) = populated.apply(TrayEvent::DeleteItem(999), 4);
        assert!(fx.is_empty());
        let (populated, fx) = populated.apply(TrayEvent::DeleteItem(10), 5);
        assert_eq!(fx, vec![TrayEffect::DbDelete(10)]);
        let (_populated, fx) = populated.apply(TrayEvent::Clear, 6);
        assert_eq!(fx, vec![TrayEffect::DbClear]);
    }
}
