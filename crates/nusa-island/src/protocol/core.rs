//! Tin của core: các tin Mốc 1, tên không có tiền tố (`hello`, `open`, `state`…).
//! Chuyển nguyên từ `protocol.rs` của Mốc 1 (nền chung T1). Bảng tin: `docs/protocol.md` mục "core".

use serde::{Deserialize, Serialize};

use super::{Inbound, ProtocolError, semantic};
use crate::feature::HomeSlot;

// ---------- Extension → Rust ----------

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Monitor {
    pub w: u32,
    pub h: u32,
    pub scale: f64,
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
    Hover,
    Edge,
    Panel,
    Key,
    /// Có activity (nhạc, OSD…), nền chung T4.
    Activity,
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
    HomeSlots {
        slots: Vec<String>,
    },
    StepTab {
        dir: crate::tabs::TabStep,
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
            WireInbound::HomeSlots { slots } => Inbound::HomeSlots {
                slots: parse_home_slots(&slots),
            },
            WireInbound::StepTab { dir } => Inbound::StepTab { dir },
        })
    }
}

fn parse_home_slots(names: &[String]) -> Vec<HomeSlot> {
    let mut out = Vec::new();
    for name in names {
        if let Some(slot) = HomeSlot::from_name(name)
            && !out.contains(&slot)
        {
            out.push(slot);
        }
    }
    out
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

/// Parse tin của core (không có tiền tố) từ object đã đọc. `parse_line` gọi sau khi định tuyến.
pub(super) fn parse(value: serde_json::Value) -> Result<Inbound, ProtocolError> {
    let wire: WireInbound =
        serde_json::from_value(value).map_err(|e| ProtocolError::Invalid(e.to_string()))?;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKindWire {
    Long,
    Short,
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
        #[serde(skip_serializing_if = "Option::is_none")]
        kind: Option<ActivityKindWire>,
    },
    /// Con trỏ vào/rời vùng nhận click của notch. Extension dùng để đếm giờ ẩn (quyết định 10d).
    Hover {
        on: bool,
    },
    /// Chỉ gửi khi panel đã đứng yên (ràng buộc S12). `None` ghi ra `null`.
    Glass {
        rect: Option<GlassRect>,
    },
    /// Cập nhật thứ tự / danh sách ô trên màn `Home` do người dùng kéo-thả hoặc ẩn/khôi phục.
    HomeSlots {
        slots: Vec<String>,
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
