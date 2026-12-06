//! Giao thức pipe giữa extension và tiến trình Rust (quyết định 11).
//!
//! Mỗi dòng một object JSON có trường `"t"` (type). Extension ghi vào stdin,
//! tiến trình Rust ghi ra stdout. Bảng tin: `docs/protocol.md`.
//! Dòng không hợp lệ trả về [`ProtocolError`] để bên gọi ghi log và bỏ qua, không crash.
//!
//! Tên tin có dạng `<feature>.<tên>` (nền chung Q1): tiền tố chọn parser của feature,
//! tên không có dấu chấm là tin của core (Mốc 1). Mỗi feature parse tin của mình trong
//! `feature/<feature>/protocol.rs`; file này chỉ định tuyến.

mod core;

use std::fmt;

pub use self::core::{
    ActivityKindWire, DockSize, GlassRect, LogLevel, Monitor, OpenReason, Outbound, RevealReason,
    encode_line,
};
use crate::feature::{
    FeatureIn, FeatureOut, HomeSlot, calendar, clipboard, media, notifications, system, tray,
};

pub const PROTO_VERSION: u32 = 1;

/// Giới hạn một dòng nhận vào. Tin hợp lệ chỉ vài trăm byte; dòng dài hơn là lỗi phía gửi.
pub const MAX_LINE_BYTES: usize = 64 * 1024;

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
    /// Danh sách và thứ tự các ô trên màn `Home` từ GSettings `home-slots`.
    HomeSlots {
        slots: Vec<HomeSlot>,
    },
    /// Chuyển sang tab đang bật liền trước/liền sau (điều hướng phím mũi tên).
    StepTab {
        dir: crate::tabs::TabStep,
    },
    /// Tin `<feature>.*`. Controller chuyển cho `feature::host`, không tới `Model`.
    Feature(FeatureIn),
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
    let value: serde_json::Value =
        serde_json::from_str(trimmed).map_err(|e| ProtocolError::Invalid(e.to_string()))?;
    let Some(tag) = value.get("t").and_then(serde_json::Value::as_str) else {
        // Thiếu `t`, `t` không phải chuỗi, hoặc không phải object: để serde báo lỗi như Mốc 1.
        return self::core::parse(value);
    };
    match tag.split_once('.') {
        None => self::core::parse(value),
        Some((prefix, name)) => route(prefix, name, tag, &value),
    }
}

/// Chuyển tin `<prefix>.<name>` cho parser của feature. Thêm feature thì thêm một nhánh ở đây.
fn route(
    prefix: &str,
    name: &str,
    tag: &str,
    value: &serde_json::Value,
) -> Result<Inbound, ProtocolError> {
    if prefix.is_empty() || name.is_empty() {
        return Err(ProtocolError::Invalid(format!(
            "malformed message type `{tag}`"
        )));
    }
    let parsed = match prefix {
        media::PREFIX => media::protocol::parse(name, value).map(FeatureIn::Media),
        system::PREFIX => system::protocol::parse(name, value).map(FeatureIn::System),
        clipboard::PREFIX => clipboard::protocol::parse(name, value).map(FeatureIn::Clipboard),
        calendar::PREFIX => calendar::protocol::parse(name, value).map(FeatureIn::Calendar),
        tray::PREFIX => tray::protocol::parse(name, value).map(FeatureIn::Tray),
        notifications::PREFIX => {
            notifications::protocol::parse(name, value).map(FeatureIn::Notifications)
        }
        #[cfg(debug_assertions)]
        crate::feature::demo::PREFIX => crate::feature::demo::protocol::parse(name, value),
        _ => Err(ProtocolError::Invalid(format!(
            "unknown feature `{prefix}` in message type `{tag}`"
        ))),
    };
    parsed.map(Inbound::Feature)
}

/// Mã hoá tin của feature thành đúng một dòng, như [`encode_line`].
pub fn encode_feature_line(msg: &FeatureOut) -> String {
    let mut line = serde_json::to_string(msg).expect("FeatureOut is always serializable");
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
    /// Tiền tố là feature đã biết, nhưng feature không có tin tên này.
    UnknownMessage {
        feature: String,
        name: String,
    },
}

impl ProtocolError {
    /// Lỗi cho parser của feature khi gặp tên tin lạ.
    pub fn unknown_message(feature: &str, name: &str) -> Self {
        Self::UnknownMessage {
            feature: feature.to_owned(),
            name: name.to_owned(),
        }
    }
}

pub(crate) fn semantic(msg: String) -> ProtocolError {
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
            Self::UnknownMessage { feature, name } => {
                write!(f, "feature `{feature}` has no message `{feature}.{name}`")
            }
        }
    }
}

impl std::error::Error for ProtocolError {}

#[cfg(test)]
mod routing_tests;
#[cfg(test)]
mod tests;
