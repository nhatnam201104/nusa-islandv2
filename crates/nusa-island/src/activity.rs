//! Bảng activity của dạng thu gọn (quyết định 10e, nền chung Q3 và T3). Thuần, không GTK, không đọc
//! đồng hồ: mọi hàm nhận `now_ms` (đồng hồ monotonic) từ bên gọi.
//!
//! Luật **mới nhất thắng, dạng ngăn xếp**: activity bật gần nhất giữ dạng thu gọn; nó tắt hoặc hết
//! hạn thì activity còn sống bật gần nhất trước đó giữ lại. Không có thứ tự ưu tiên giữa feature.
//! - Loại dài gửi lại `on` khi đang bật: không đổi thứ tự (nhạc báo lại không đè OSD).
//! - Loại ngắn: mỗi lần `on` là một sự kiện mới, lên đầu và tính lại hạn (bấm âm lượng lần nữa thì
//!   OSD hiện lại dù nhạc mới bật sau OSD trước).
//!
//! Mỗi feature giữ nhiều nhất một activity.

use crate::feature::{ActivityKind, ActivityUpdate, FeatureId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    /// Thứ tự bật: lớn hơn là mới hơn.
    seq: u64,
    /// `None`: loại dài.
    expires_at: Option<u64>,
}

impl Entry {
    fn is_live(self, now_ms: u64) -> bool {
        self.expires_at.is_none_or(|t| t > now_ms)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivityBoard {
    entries: [Option<Entry>; FeatureId::COUNT],
    next_seq: u64,
}

impl Default for ActivityBoard {
    fn default() -> Self {
        Self::new()
    }
}

impl ActivityBoard {
    pub const fn new() -> Self {
        Self {
            entries: [None; FeatureId::COUNT],
            next_seq: 0,
        }
    }

    /// Feature `id` báo activity bật/tắt lúc `now_ms`. Entry đã hết hạn được bỏ trước.
    pub fn apply(self, id: FeatureId, update: ActivityUpdate, now_ms: u64) -> Self {
        let board = self.expire(now_ms);
        let current = board.entries[id.index()];
        let (entry, next_seq) = match (update.on, update.kind, current) {
            (false, _, _) => (None, board.next_seq),
            (true, ActivityKind::Long, Some(e)) => (
                Some(Entry {
                    expires_at: None,
                    ..e
                }),
                board.next_seq,
            ),
            (true, ActivityKind::Long, None) => (board.fresh(None), board.next_seq + 1),
            (true, ActivityKind::Short { ms }, _) => (
                board.fresh(Some(now_ms.saturating_add(u64::from(ms)))),
                board.next_seq + 1,
            ),
        };
        let mut entries = board.entries;
        entries[id.index()] = entry;
        // Bỏ luôn loại ngắn dài 0 ms, để không có hẹn giờ cho một thứ chưa từng hiện.
        Self { entries, next_seq }.expire(now_ms)
    }

    /// Bỏ các entry đã hết hạn tại `now_ms`. Gọi khi hẹn giờ ở [`Self::deadline`] tới.
    pub fn expire(self, now_ms: u64) -> Self {
        Self {
            entries: self.entries.map(|e| e.filter(|e| e.is_live(now_ms))),
            ..self
        }
    }

    /// Feature đang giữ dạng thu gọn tại `now_ms`, bỏ qua entry đã quá hạn dù chưa `expire`.
    pub fn holder(&self, now_ms: u64) -> Option<FeatureId> {
        self.holder_entry(now_ms).map(|(id, _)| id)
    }

    /// Trạng thái loại của activity đang giữ dạng thu gọn tại `now_ms`:
    /// `Some(true)` nếu là `Short`, `Some(false)` nếu là `Long`, `None` nếu không có entry sống.
    pub fn holder_is_short(&self, now_ms: u64) -> Option<bool> {
        self.holder_entry(now_ms)
            .map(|(_, e)| e.expires_at.is_some())
    }

    fn holder_entry(&self, now_ms: u64) -> Option<(FeatureId, Entry)> {
        FeatureId::ALL
            .iter()
            .copied()
            .filter_map(|id| {
                self.entries[id.index()]
                    .filter(|e| e.is_live(now_ms))
                    .map(|e| (id, e))
            })
            .max_by_key(|&(_, e)| e.seq)
    }

    /// Hạn gần nhất cần hẹn giờ, kể cả của loại ngắn đang bị che. `None`: không cần timer nào.
    pub fn deadline(&self) -> Option<u64> {
        self.entries
            .iter()
            .flatten()
            .filter_map(|e| e.expires_at)
            .min()
    }

    fn fresh(&self, expires_at: Option<u64>) -> Option<Entry> {
        Some(Entry {
            seq: self.next_seq,
            expires_at,
        })
    }
}

#[cfg(test)]
mod tests;
