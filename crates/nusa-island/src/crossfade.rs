//! Cross-fade nội dung khi đổi màn (nền chung T5): màn cũ mờ đi trong `CONTENT_FADE_OUT_S`, màn mới
//! mờ vào trong `CONTENT_FADE_IN_S`, bắt đầu khi màn cũ đi được nửa đường. Thuần, bất biến, không GTK.
//!
//! Nhiều nhất hai lớp: lớp đích (đang hoặc đã hiện) và một lớp đang mờ đi. Đổi đích giữa chừng thì
//! lớp đang hiện dở mờ đi từ độ mờ hiện tại, không nhảy; quay lại đúng lớp đang mờ đi thì nó hiện lại
//! từ chỗ đang dừng.

use crate::metrics::{CONTENT_FADE_IN_S, CONTENT_FADE_OUT_S};
use crate::motion::Fade;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrossFade<K: Copy + PartialEq> {
    incoming: Option<Incoming<K>>,
    outgoing: Option<Outgoing<K>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Incoming<K> {
    key: K,
    fade: Fade,
}

impl<K> Incoming<K> {
    /// Hiện dần từ độ mờ `opacity`, cùng tốc độ như từ 0.
    fn from_opacity(key: K, opacity: f64) -> Self {
        Self {
            key,
            fade: Fade::new(CONTENT_FADE_IN_S, 0.0).advance(opacity * CONTENT_FADE_IN_S),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Outgoing<K> {
    key: K,
    /// Độ mờ lúc bắt đầu mờ đi.
    from: f64,
    fade: Fade,
    duration: f64,
}

impl<K> Outgoing<K> {
    /// Mờ đi từ `from` về 0 cùng tốc độ như từ 1: thời gian tỉ lệ với `from`.
    fn start(key: K, from: f64) -> Self {
        let duration = CONTENT_FADE_OUT_S * from;
        Self {
            key,
            from,
            fade: Fade::new(duration, 0.0),
            duration,
        }
    }

    fn opacity(&self) -> f64 {
        self.from * (1.0 - self.fade.value())
    }

    /// Còn bao lâu nữa thì đi được nửa đường (lúc lớp mới bắt đầu hiện).
    fn until_halfway(&self) -> f64 {
        (self.duration / 2.0 - self.fade.value() * self.duration).max(0.0)
    }
}

impl<K: Copy + PartialEq> CrossFade<K> {
    /// Đứng yên: `key` hiện hẳn (hoặc không có gì).
    pub fn settled(key: Option<K>) -> Self {
        Self {
            incoming: key.map(|key| Incoming {
                key,
                fade: Fade::finished(),
            }),
            outgoing: None,
        }
    }

    pub fn target(&self) -> Option<K> {
        self.incoming.map(|i| i.key)
    }

    pub fn retarget(self, key: Option<K>) -> Self {
        if self.target() == key {
            return self;
        }
        let shown =
            |i: Incoming<K>| (i.fade.value() > 0.0).then(|| Outgoing::start(i.key, i.fade.value()));
        if let (Some(key), Some(out)) = (key, self.outgoing)
            && out.key == key
        {
            return Self {
                incoming: Some(Incoming::from_opacity(key, out.opacity())),
                outgoing: self.incoming.and_then(shown),
            };
        }
        // Lớp đích chưa kịp hiện thì lớp đang mờ đi cứ mờ tiếp.
        let outgoing = self.incoming.and_then(shown).or(self.outgoing);
        let delay = outgoing.map_or(0.0, |o| o.until_halfway());
        Self {
            incoming: key.map(|key| Incoming {
                key,
                fade: Fade::new(CONTENT_FADE_IN_S, delay),
            }),
            outgoing,
        }
    }

    pub fn advance(self, dt: f64) -> Self {
        Self {
            incoming: self.incoming.map(|i| Incoming {
                fade: i.fade.advance(dt),
                ..i
            }),
            outgoing: self
                .outgoing
                .map(|o| Outgoing {
                    fade: o.fade.advance(dt),
                    ..o
                })
                .filter(|o| !o.fade.is_done()),
        }
    }

    /// Nhảy tới đích (layer bị ẩn: không tốn khung nào).
    pub fn finish(self) -> Self {
        Self::settled(self.target())
    }

    pub fn is_resting(&self) -> bool {
        self.outgoing.is_none() && self.incoming.is_none_or(|i| i.fade.is_done())
    }

    pub fn opacity(&self, key: K) -> f64 {
        match (self.incoming, self.outgoing) {
            (Some(i), _) if i.key == key => i.fade.value(),
            (_, Some(o)) if o.key == key => o.opacity(),
            _ => 0.0,
        }
    }

    /// Các lớp cần có trong cây widget: đích trước, lớp đang mờ đi sau. Lớp ngoài danh sách này
    /// không được vẽ và feature của nó nhận `set_active(false)`.
    pub fn members(&self) -> Vec<K> {
        self.incoming
            .map(|i| i.key)
            .into_iter()
            .chain(self.outgoing.map(|o| o.key))
            .collect()
    }
}

#[cfg(test)]
mod tests;
