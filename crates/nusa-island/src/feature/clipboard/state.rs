//! Máy trạng thái thuần (bất biến) cho feature `clipboard` (Mốc 4).

use super::db::ClipboardEntry;
use super::protocol::{
    DEFAULT_MAX_ITEMS, MAX_CLIPBOARD_TEXT_BYTES, MAX_MAX_ITEMS, MIN_MAX_ITEMS,
};

/// Trạng thái thuần của feature `clipboard`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardState {
    pub entries: Vec<ClipboardEntry>,
    pub query: String,
    pub max_items: usize,
    pub loaded: bool,
}

impl Default for ClipboardState {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipboardState {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            query: String::new(),
            max_items: DEFAULT_MAX_ITEMS,
            loaded: false,
        }
    }

    /// Chuyển trạng thái thuần `apply(self, event, now_ms) -> (Self, Vec<ClipboardEffect>)`.
    pub fn apply(mut self, event: ClipboardEvent, now_ms: i64) -> (Self, Vec<ClipboardEffect>) {
        let mut effects = Vec::new();
        match event {
            ClipboardEvent::Loaded(entries) | ClipboardEvent::DbSynced(entries) => {
                self.entries = entries;
                self.loaded = true;
                effects.push(ClipboardEffect::NotifyView);
            }
            ClipboardEvent::Copied { text } => {
                if !text.trim().is_empty() && text.len() <= MAX_CLIPBOARD_TEXT_BYTES {
                    effects.push(ClipboardEffect::DbRecordCopy {
                        content: text,
                        now_ms,
                        max_unpinned: self.max_items,
                    });
                }
            }
            ClipboardEvent::SetConfig { max_items } => {
                let clamped = max_items.clamp(MIN_MAX_ITEMS, MAX_MAX_ITEMS);
                let old = self.max_items;
                self.max_items = clamped;
                if clamped < old {
                    effects.push(ClipboardEffect::DbPrune {
                        max_unpinned: clamped,
                    });
                }
            }
            ClipboardEvent::SetQuery(q) => {
                if self.query != q {
                    self.query = q;
                    effects.push(ClipboardEffect::NotifyView);
                }
            }
            ClipboardEvent::SelectEntry(id) => {
                if let Some(entry) = self.entries.iter().find(|e| e.id == id) {
                    effects.push(ClipboardEffect::SendWrite {
                        text: entry.content.clone(),
                    });
                }
            }
            ClipboardEvent::TogglePin(id) => {
                if let Some(entry) = self.entries.iter().find(|e| e.id == id) {
                    effects.push(ClipboardEffect::DbSetPinned {
                        id,
                        pinned: !entry.pinned,
                    });
                }
            }
            ClipboardEvent::DeleteEntry(id) => {
                if self.entries.iter().any(|e| e.id == id) {
                    effects.push(ClipboardEffect::DbDelete(id));
                }
            }
            ClipboardEvent::ClearUnpinned => {
                if self.has_unpinned() {
                    effects.push(ClipboardEffect::DbClearUnpinned);
                }
            }
        }
        (self, effects)
    }

    /// Trả về danh sách bản ghi khớp truy vấn tìm kiếm hiện tại (không phân biệt hoa/thường).
    pub fn filtered_entries(&self) -> Vec<&ClipboardEntry> {
        let trimmed = self.query.trim();
        if trimmed.is_empty() {
            return self.entries.iter().collect();
        }
        let needle = trimmed.to_lowercase();
        self.entries
            .iter()
            .filter(|e| {
                e.content.to_lowercase().contains(&needle)
                    || e.preview.to_lowercase().contains(&needle)
            })
            .collect()
    }

    /// Cho biết hiện có ít nhất một mục chưa ghim hay không.
    pub fn has_unpinned(&self) -> bool {
        self.entries.iter().any(|e| !e.pinned)
    }
}

/// Sự kiện đầu vào của máy trạng thái `ClipboardState`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardEvent {
    Loaded(Vec<ClipboardEntry>),
    DbSynced(Vec<ClipboardEntry>),
    Copied { text: String },
    SetConfig { max_items: usize },
    SetQuery(String),
    SelectEntry(i64),
    TogglePin(i64),
    DeleteEntry(i64),
    ClearUnpinned,
}

/// Hiệu ứng phụ phát ra từ `ClipboardState::apply` để tầng `mod.rs` / `service.rs` thực thi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardEffect {
    #[allow(dead_code)]
    DbLoad,
    DbRecordCopy {
        content: String,
        now_ms: i64,
        max_unpinned: usize,
    },
    DbPrune {
        max_unpinned: usize,
    },
    DbSetPinned {
        id: i64,
        pinned: bool,
    },
    DbDelete(i64),
    DbClearUnpinned,
    SendWrite {
        text: String,
    },
    NotifyView,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry(id: i64, content: &str, preview: &str, pinned: bool) -> ClipboardEntry {
        ClipboardEntry {
            id,
            hash: format!("h{id}"),
            content: content.to_owned(),
            preview: preview.to_owned(),
            pinned,
            updated_at_ms: id * 100,
        }
    }

    #[test]
    fn loaded_and_synced_update_entries_and_notify_view() {
        let state = ClipboardState::default();
        assert!(!state.loaded);
        assert_eq!(state.max_items, DEFAULT_MAX_ITEMS);

        let rows = vec![sample_entry(1, "hello", "hello", false)];
        let (state, fx) = state.apply(ClipboardEvent::Loaded(rows.clone()), 1000);
        assert!(state.loaded);
        assert_eq!(state.entries, rows);
        assert_eq!(fx, vec![ClipboardEffect::NotifyView]);

        let rows2 = vec![sample_entry(2, "world", "world", true)];
        let (state, fx) = state.apply(ClipboardEvent::DbSynced(rows2.clone()), 2000);
        assert!(state.loaded);
        assert_eq!(state.entries, rows2);
        assert_eq!(fx, vec![ClipboardEffect::NotifyView]);
    }

    #[test]
    fn copied_filters_whitespace_and_oversized_text() {
        let state = ClipboardState::new();

        let (state, fx) = state.apply(
            ClipboardEvent::Copied {
                text: "  \n\t ".to_owned(),
            },
            100,
        );
        assert!(fx.is_empty());

        let oversized = "x".repeat(MAX_CLIPBOARD_TEXT_BYTES + 1);
        let (state, fx) = state.apply(ClipboardEvent::Copied { text: oversized }, 100);
        assert!(fx.is_empty());

        let (state, fx) = state.apply(
            ClipboardEvent::Copied {
                text: "valid text".to_owned(),
            },
            500,
        );
        assert_eq!(
            fx,
            vec![ClipboardEffect::DbRecordCopy {
                content: "valid text".to_owned(),
                now_ms: 500,
                max_unpinned: DEFAULT_MAX_ITEMS,
            }]
        );
        assert_eq!(state.max_items, DEFAULT_MAX_ITEMS);
    }

    #[test]
    fn set_config_clamps_and_prunes_only_on_decrease() {
        let state = ClipboardState::new();

        // Tăng lên 500 (hoặc clamp về 1000): không prune.
        let (state, fx) = state.apply(ClipboardEvent::SetConfig { max_items: 5000 }, 1);
        assert_eq!(state.max_items, MAX_MAX_ITEMS);
        assert!(fx.is_empty());

        // Giảm xuống 50: phát DbPrune(50).
        let (state, fx) = state.apply(ClipboardEvent::SetConfig { max_items: 50 }, 2);
        assert_eq!(state.max_items, 50);
        assert_eq!(fx, vec![ClipboardEffect::DbPrune { max_unpinned: 50 }]);

        // Giảm dưới ngưỡng tối thiểu 10: clamp về 10 và prune(10).
        let (state, fx) = state.apply(ClipboardEvent::SetConfig { max_items: 2 }, 3);
        assert_eq!(state.max_items, MIN_MAX_ITEMS);
        assert_eq!(
            fx,
            vec![ClipboardEffect::DbPrune {
                max_unpinned: MIN_MAX_ITEMS
            }]
        );

        // Bằng giá trị hiện tại: không prune.
        let (_state, fx) = state.apply(ClipboardEvent::SetConfig { max_items: 10 }, 4);
        assert!(fx.is_empty());
    }

    #[test]
    fn search_query_filters_case_insensitively_across_ascii_and_vietnamese() {
        let entries = vec![
            sample_entry(1, "Xin Chào Việt Nam", "Xin Chào Việt Nam", true),
            sample_entry(2, "Rust GTK4 Clipboard", "Rust GTK4 Clipboard", false),
            sample_entry(3, "raw\n\tcontent", "raw content", false),
        ];
        let (state, _) = ClipboardState::new().apply(ClipboardEvent::Loaded(entries), 1);

        assert_eq!(state.filtered_entries().len(), 3);

        // Đổi sang cùng query -> không NotifyView.
        let (state, fx) = state.apply(ClipboardEvent::SetQuery(String::new()), 2);
        assert!(fx.is_empty());

        let (state, fx) = state.apply(ClipboardEvent::SetQuery("việt nam".to_owned()), 3);
        assert_eq!(fx, vec![ClipboardEffect::NotifyView]);
        let hits = state.filtered_entries();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, 1);

        let (state, _) = state.apply(ClipboardEvent::SetQuery("gtk4".to_owned()), 4);
        assert_eq!(state.filtered_entries().iter().map(|e| e.id).collect::<Vec<_>>(), vec![2]);

        let (state, _) = state.apply(ClipboardEvent::SetQuery("raw content".to_owned()), 5);
        assert_eq!(state.filtered_entries().iter().map(|e| e.id).collect::<Vec<_>>(), vec![3]);
    }

    #[test]
    fn selection_pin_delete_and_clear_unpinned_handle_found_and_missing() {
        let entries = vec![
            sample_entry(10, "pinned item", "pinned item", true),
            sample_entry(20, "normal item", "normal item", false),
        ];
        let (state, _) = ClipboardState::new().apply(ClipboardEvent::Loaded(entries), 1);
        assert!(state.has_unpinned());

        let (state, fx) = state.apply(ClipboardEvent::SelectEntry(20), 2);
        assert_eq!(
            fx,
            vec![ClipboardEffect::SendWrite {
                text: "normal item".to_owned()
            }]
        );
        let (state, fx) = state.apply(ClipboardEvent::SelectEntry(999), 2);
        assert!(fx.is_empty());

        let (state, fx) = state.apply(ClipboardEvent::TogglePin(10), 3);
        assert_eq!(
            fx,
            vec![ClipboardEffect::DbSetPinned {
                id: 10,
                pinned: false
            }]
        );
        let (state, fx) = state.apply(ClipboardEvent::TogglePin(20), 3);
        assert_eq!(
            fx,
            vec![ClipboardEffect::DbSetPinned {
                id: 20,
                pinned: true
            }]
        );
        let (state, fx) = state.apply(ClipboardEvent::TogglePin(999), 3);
        assert!(fx.is_empty());

        let (state, fx) = state.apply(ClipboardEvent::DeleteEntry(20), 4);
        assert_eq!(fx, vec![ClipboardEffect::DbDelete(20)]);
        let (state, fx) = state.apply(ClipboardEvent::DeleteEntry(999), 4);
        assert!(fx.is_empty());

        let (state, fx) = state.apply(ClipboardEvent::ClearUnpinned, 5);
        assert_eq!(fx, vec![ClipboardEffect::DbClearUnpinned]);

        // Khi chỉ còn mục đã ghim, ClearUnpinned không phát hiệu ứng DB.
        let only_pinned = vec![sample_entry(10, "pinned item", "pinned item", true)];
        let (state, _) = state.apply(ClipboardEvent::Loaded(only_pinned), 6);
        assert!(!state.has_unpinned());
        let (_state, fx) = state.apply(ClipboardEvent::ClearUnpinned, 7);
        assert!(fx.is_empty());
    }
}
