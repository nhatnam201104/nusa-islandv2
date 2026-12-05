//! Giao thức pipe giữa extension và tiến trình Rust (quyết định 11).
//!
//! Mỗi dòng một object JSON có trường `"t"` (type). Extension ghi vào stdin,
//! tiến trình Rust ghi ra stdout. Xem `docs/milestone-1-plan.md` §4.
//! Dòng không hợp lệ trả về [`ProtocolError`] để bên gọi ghi log và bỏ qua, không crash.

use std::fmt;

use serde::{Deserialize, Serialize};

pub const PROTO_VERSION: u32 = 1;

/// Giới hạn một dòng nhận vào. Tin hợp lệ chỉ vài trăm byte; dòng dài hơn là lỗi phía gửi.
pub const MAX_LINE_BYTES: usize = 64 * 1024;

// ---------- Extension → Rust ----------

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Monitor {
    pub w: u32,
    pub h: u32,
    pub scale: f64,
    pub refresh: f64,
}

/// Kích thước viên nang khi notch ghép vào top bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DockSize {
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenReason {
    Hover,
    Click,
    Key,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RevealReason {
    Edge,
    Panel,
    Key,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Inbound {
    Hello {
        proto: u32,
        monitor: Monitor,
    },
    Open {
        reason: OpenReason,
    },
    Close {
        reason: OpenReason,
    },
    Toggle {
        reason: OpenReason,
    },
    /// `None`: về dạng dính mép trên.
    Dock(Option<DockSize>),
    /// Layer bị ẩn (overview/fullscreen/khoá máy): dừng mọi animation/timer.
    Visible {
        on: bool,
    },
    /// Hiện/ẩn dạng thu gọn theo quyết định 10. Extension quyết định, Rust chỉ vẽ.
    Reveal {
        on: bool,
        reason: RevealReason,
    },
}

/// Hình dạng trên dây. Tách khỏi [`Inbound`] để kiểm ngữ nghĩa sau khi parse.
#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum WireInbound {
    Hello {
        proto: u32,
        monitor: Monitor,
    },
    Open {
        reason: OpenReason,
    },
    Close {
        reason: OpenReason,
    },
    Toggle {
        reason: OpenReason,
    },
    Dock {
        #[serde(default)]
        w: Option<u32>,
        #[serde(default)]
        h: Option<u32>,
    },
    Visible {
        on: bool,
    },
    Reveal {
        on: bool,
        reason: RevealReason,
    },
}

impl TryFrom<WireInbound> for Inbound {
    type Error = ProtocolError;

    fn try_from(wire: WireInbound) -> Result<Self, Self::Error> {
        Ok(match wire {
            WireInbound::Hello { proto, monitor } => Inbound::Hello {
                proto,
                monitor: validate_monitor(monitor)?,
            },
            WireInbound::Open { reason } => Inbound::Open { reason },
            WireInbound::Close { reason } => Inbound::Close { reason },
            WireInbound::Toggle { reason } => Inbound::Toggle { reason },
            WireInbound::Dock { w, h } => Inbound::Dock(validate_dock(w, h)?),
            WireInbound::Visible { on } => Inbound::Visible { on },
            WireInbound::Reveal { on, reason } => Inbound::Reveal { on, reason },
        })
    }
}

fn validate_monitor(m: Monitor) -> Result<Monitor, ProtocolError> {
    let is_positive = |v: f64| v.is_finite() && v > 0.0;
    if m.w == 0 || m.h == 0 {
        return Err(semantic(format!(
            "monitor size must be non-zero, got {}x{}",
            m.w, m.h
        )));
    }
    if !is_positive(m.scale) {
        return Err(semantic(format!(
            "monitor scale must be > 0, got {}",
            m.scale
        )));
    }
    if !is_positive(m.refresh) {
        return Err(semantic(format!(
            "monitor refresh must be > 0, got {}",
            m.refresh
        )));
    }
    Ok(m)
}

fn validate_dock(w: Option<u32>, h: Option<u32>) -> Result<Option<DockSize>, ProtocolError> {
    match (w, h) {
        (None, None) => Ok(None),
        (Some(w), Some(h)) if w > 0 && h > 0 => Ok(Some(DockSize { w, h })),
        (Some(w), Some(h)) => Err(semantic(format!("dock size must be non-zero, got {w}x{h}"))),
        _ => Err(semantic("dock needs both w and h, or neither".to_owned())),
    }
}

/// Parse một dòng từ stdin. Bỏ qua khoảng trắng và `\r\n` ở hai đầu.
pub fn parse_line(line: &str) -> Result<Inbound, ProtocolError> {
    if line.len() > MAX_LINE_BYTES {
        return Err(ProtocolError::TooLong { len: line.len() });
    }
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Err(ProtocolError::Empty);
    }
    let wire: WireInbound =
        serde_json::from_str(trimmed).map_err(|e| ProtocolError::Invalid(e.to_string()))?;
    Inbound::try_from(wire)
}

// ---------- Rust → extension ----------

/// Dải kính ở đáy notch, toạ độ trong cửa sổ client. Trên dây là mảng `[x, y, w, h, r]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(from = "[f64; 5]", into = "[f64; 5]")]
pub struct GlassRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub r: f64,
}

impl From<[f64; 5]> for GlassRect {
    fn from([x, y, w, h, r]: [f64; 5]) -> Self {
        Self { x, y, w, h, r }
    }
}

impl From<GlassRect> for [f64; 5] {
    fn from(g: GlassRect) -> Self {
        [g.x, g.y, g.w, g.h, g.r]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Outbound {
    Ready {
        proto: u32,
        version: String,
    },
    State {
        expanded: bool,
        view: String,
    },
    /// Có/không có nhạc hoặc sự kiện cần hiện dạng thu gọn (từ Mốc 2).
    Activity {
        on: bool,
    },
    /// Chỉ gửi khi panel đã đứng yên (ràng buộc S12). `None` ghi ra `null`.
    Glass {
        rect: Option<GlassRect>,
    },
    Log {
        level: LogLevel,
        msg: String,
    },
}

/// Mã hoá thành đúng một dòng, kết thúc bằng `\n`. Xuống dòng trong chuỗi được escape.
pub fn encode_line(msg: &Outbound) -> String {
    // Các kiểu ở đây chỉ có khoá chuỗi và giá trị đơn giản nên serde_json không thể lỗi.
    let mut line = serde_json::to_string(msg).expect("Outbound is always serializable");
    line.push('\n');
    line
}

// ---------- Lỗi ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    Empty,
    TooLong {
        len: usize,
    },
    /// Không phải JSON, thiếu `t`, `t` lạ, thiếu trường hoặc sai kiểu.
    Invalid(String),
    /// Đúng cú pháp nhưng giá trị vô nghĩa.
    Semantic(String),
}

fn semantic(msg: String) -> ProtocolError {
    ProtocolError::Semantic(msg)
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "empty line"),
            Self::TooLong { len } => {
                write!(f, "line too long: {len} bytes (max {MAX_LINE_BYTES})")
            }
            Self::Invalid(e) => write!(f, "invalid message: {e}"),
            Self::Semantic(e) => write!(f, "invalid value: {e}"),
        }
    }
}

impl std::error::Error for ProtocolError {}

#[cfg(test)]
mod tests;
