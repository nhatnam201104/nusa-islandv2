//! Chuyển đổi dữ liệu MPRIS (`glib::Variant` từ D-Bus `a{sv}`) sang struct thuần (Mốc 2, T3).
//!
//! Xử lý tách biệt giữa `GetAll` đầy đủ ([`parse_player_props`]) và bản vá từng phần từ
//! `PropertiesChanged` ([`parse_player_patch`] + [`MprisPlayerProps::apply_patch`]) để bản tin
//! chỉ chứa `PlaybackStatus` không làm mất `Metadata`, `Can*`, `Rate` hay `Shuffle`.
//! Toàn bộ hàm ở đây thuần, không chạm session bus hay GTK.

use std::collections::HashMap;

use gtk::glib;
use serde::Serialize;

/// Tiêu đề mặc định khi cả `xesam:title` lẫn tên file trong `xesam:url` đều trống.
pub(super) const EMPTY_TITLE_FALLBACK: &str = "Không rõ tên bài";
/// Giới hạn độ dài chuỗi text trước khi đưa vào state và giao thức (Ghi chú T3).
pub(super) const MAX_TEXT_CHARS: usize = 512;
const NO_TRACK_PATH: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";

/// Trạng thái phát chuẩn hoá của player MPRIS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackStatus {
    Playing,
    Paused,
    #[default]
    Stopped,
}

/// Khả năng điều khiển mà player khai báo qua các thuộc tính `Can*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct CanControls {
    pub play: bool,
    pub pause: bool,
    pub next: bool,
    pub prev: bool,
    pub seek: bool,
    pub shuffle: bool,
}

/// Metadata bài đang phát đã làm sạch và cắt ngắn.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct MprisTrack {
    pub trackid: Option<String>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: Option<String>,
    pub length_ms: Option<u64>,
}

/// Tập thuộc tính đầy đủ của giao diện `org.mpris.MediaPlayer2.Player`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct MprisPlayerProps {
    pub status: PlaybackStatus,
    pub track: MprisTrack,
    pub position_ms: u64,
    pub rate: f64,
    pub can: CanControls,
    pub shuffle: bool,
}

impl Default for MprisPlayerProps {
    fn default() -> Self {
        Self {
            status: PlaybackStatus::Stopped,
            track: MprisTrack {
                title: EMPTY_TITLE_FALLBACK.to_owned(),
                ..MprisTrack::default()
            },
            position_ms: 0,
            rate: 1.0,
            can: CanControls::default(),
            shuffle: false,
        }
    }
}

/// Bản vá từng phần từ tín hiệu `PropertiesChanged` trên `org.mpris.MediaPlayer2.Player`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct MprisPlayerPatch {
    pub status: Option<PlaybackStatus>,
    pub unknown_status: Option<String>,
    pub track: Option<MprisTrack>,
    pub position_ms: Option<u64>,
    pub rate: Option<f64>,
    pub can_play: Option<bool>,
    pub can_pause: Option<bool>,
    pub can_next: Option<bool>,
    pub can_prev: Option<bool>,
    pub can_seek: Option<bool>,
    pub shuffle: Option<bool>,
}

impl MprisPlayerProps {
    /// Áp bản vá `PropertiesChanged` lên trạng thái hiện có, giữ nguyên các trường không xuất hiện
    /// trong bản vá và kẹp `position_ms <= length_ms` nếu biết độ dài bài.
    pub(super) fn apply_patch(&mut self, patch: MprisPlayerPatch) {
        if let Some(status) = patch.status {
            self.status = status;
        }
        if let Some(track) = patch.track {
            self.track = track;
        }
        if let Some(pos) = patch.position_ms {
            self.position_ms = pos;
        }
        if let Some(rate) = patch.rate {
            self.rate = rate;
        }
        if let Some(v) = patch.can_play {
            self.can.play = v;
        }
        if let Some(v) = patch.can_pause {
            self.can.pause = v;
        }
        if let Some(v) = patch.can_next {
            self.can.next = v;
        }
        if let Some(v) = patch.can_prev {
            self.can.prev = v;
        }
        if let Some(v) = patch.can_seek {
            self.can.seek = v;
        }
        if let Some(v) = patch.shuffle {
            self.shuffle = v;
            self.can.shuffle = true;
        }
        if let Some(len) = self.track.length_ms {
            self.position_ms = self.position_ms.min(len);
        }
    }
}

/// Parse kết quả đầy đủ từ `Properties.GetAll("org.mpris.MediaPlayer2.Player")`.
/// Trả thêm chuỗi `PlaybackStatus` lạ (nếu có) để tầng service ghi log `debug`.
pub(super) fn parse_player_props(
    map: &HashMap<String, glib::Variant>,
) -> (MprisPlayerProps, Option<String>) {
    let mut props = MprisPlayerProps::default();
    let patch = parse_player_patch(map);
    let unknown_status = patch.unknown_status.clone();
    props.apply_patch(patch);
    (props, unknown_status)
}

/// Parse từ điển thuộc tính thay đổi trong tín hiệu `PropertiesChanged`.
pub(super) fn parse_player_patch(map: &HashMap<String, glib::Variant>) -> MprisPlayerPatch {
    let mut patch = MprisPlayerPatch::default();

    if let Some(v) = map.get("PlaybackStatus") {
        let (status, unknown) = parse_playback_status(v);
        patch.status = Some(status);
        patch.unknown_status = unknown;
    }

    if let Some(v) = map.get("Metadata") {
        let unwrapped = unwrap_variant(v);
        if let Some(meta) = unwrapped.get::<HashMap<String, glib::Variant>>() {
            patch.track = Some(parse_metadata(&meta));
        }
    }

    if let Some(v) = map.get("Position") {
        patch.position_ms = Some(parse_position_ms(v));
    }

    if let Some(v) = map.get("Rate") {
        patch.rate = Some(parse_rate(v));
    }

    if let Some(v) = map.get("CanPlay") {
        patch.can_play = unwrap_variant(v).get::<bool>();
    }
    if let Some(v) = map.get("CanPause") {
        patch.can_pause = unwrap_variant(v).get::<bool>();
    }
    if let Some(v) = map.get("CanGoNext") {
        patch.can_next = unwrap_variant(v).get::<bool>();
    }
    if let Some(v) = map.get("CanGoPrevious") {
        patch.can_prev = unwrap_variant(v).get::<bool>();
    }
    if let Some(v) = map.get("CanSeek") {
        patch.can_seek = unwrap_variant(v).get::<bool>();
    }
    if let Some(v) = map.get("Shuffle") {
        patch.shuffle = unwrap_variant(v).get::<bool>();
    }

    patch
}

/// Parse từ điển `Metadata` (`a{sv}`) thành [`MprisTrack`].
pub(super) fn parse_metadata(meta: &HashMap<String, glib::Variant>) -> MprisTrack {
    let trackid = meta.get("mpris:trackid").and_then(parse_trackid);
    let length_ms = meta.get("mpris:length").and_then(parse_length_ms);
    let art_url = meta.get("mpris:artUrl").and_then(parse_art_url);
    let artist = meta.get("xesam:artist").map(parse_artist).unwrap_or_default();
    let album = meta
        .get("xesam:album")
        .and_then(|v| unwrap_variant(v).get::<String>())
        .map(|s| truncate_chars(s.trim(), MAX_TEXT_CHARS))
        .unwrap_or_default();

    let raw_title = meta
        .get("xesam:title")
        .and_then(|v| unwrap_variant(v).get::<String>())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let title = match raw_title {
        Some(t) => truncate_chars(&t, MAX_TEXT_CHARS),
        None => meta
            .get("xesam:url")
            .and_then(|v| unwrap_variant(v).get::<String>())
            .and_then(|u| filename_from_url(&u))
            .map(|name| truncate_chars(&name, MAX_TEXT_CHARS))
            .unwrap_or_else(|| EMPTY_TITLE_FALLBACK.to_owned()),
    };

    MprisTrack {
        trackid,
        title,
        artist,
        album,
        art_url,
        length_ms,
    }
}

/// Chuyển micro-giây từ thuộc tính hoặc tín hiệu `Position` / `Seeked` sang mili-giây (`>= 0`).
pub(super) fn parse_position_ms(v: &glib::Variant) -> u64 {
    let u = unwrap_variant(v);
    if let Some(us) = u.get::<i64>() {
        return if us <= 0 { 0 } else { (us as u64) / 1000 };
    }
    if let Some(us) = u.get::<u64>() {
        return us / 1000;
    }
    if let Some(us) = u.get::<i32>() {
        return if us <= 0 { 0 } else { (us as u64) / 1000 };
    }
    if let Some(us) = u.get::<u32>() {
        return u64::from(us) / 1000;
    }
    0
}

/// Cắt chuỗi tối đa `max_chars` Unicode scalar values (không bao giờ cắt giữa ký tự UTF-8).
pub(super) fn truncate_chars(s: &str, max_chars: usize) -> String {
    match s.char_indices().nth(max_chars) {
        Some((byte_idx, _)) => s[..byte_idx].to_owned(),
        None => s.to_owned(),
    }
}

fn unwrap_variant(v: &glib::Variant) -> glib::Variant {
    if v.type_() == glib::VariantTy::VARIANT {
        v.child_value(0)
    } else {
        v.clone()
    }
}

fn parse_playback_status(v: &glib::Variant) -> (PlaybackStatus, Option<String>) {
    let u = unwrap_variant(v);
    match u.get::<String>().as_deref() {
        Some("Playing") => (PlaybackStatus::Playing, None),
        Some("Paused") => (PlaybackStatus::Paused, None),
        Some("Stopped") => (PlaybackStatus::Stopped, None),
        Some(other) => (PlaybackStatus::Stopped, Some(other.to_owned())),
        None => (PlaybackStatus::Stopped, Some("<non-string>".to_owned())),
    }
}

fn parse_artist(v: &glib::Variant) -> String {
    let u = unwrap_variant(v);
    let joined = if let Some(list) = u.get::<Vec<String>>() {
        list.into_iter()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    } else if let Some(single) = u.get::<String>() {
        single.trim().to_owned()
    } else {
        String::new()
    };
    truncate_chars(&joined, MAX_TEXT_CHARS)
}

fn parse_length_ms(v: &glib::Variant) -> Option<u64> {
    let u = unwrap_variant(v);
    let ms = if let Some(us) = u.get::<i64>() {
        (us > 0).then_some((us as u64) / 1000)
    } else if let Some(us) = u.get::<u64>() {
        (us > 0).then_some(us / 1000)
    } else if let Some(us) = u.get::<i32>() {
        (us > 0).then_some((us as u64) / 1000)
    } else if let Some(us) = u.get::<u32>() {
        (us > 0).then_some(u64::from(us) / 1000)
    } else if let Some(us) = u.get::<f64>() {
        if us.is_finite() && us > 0.0 && us < (u64::MAX as f64) {
            Some((us / 1000.0).floor() as u64)
        } else {
            None
        }
    } else {
        None
    };
    ms.filter(|&m| m > 0)
}

fn parse_trackid(v: &glib::Variant) -> Option<String> {
    let u = unwrap_variant(v);
    let raw = u
        .get::<glib::variant::ObjectPath>()
        .map(|p| p.as_str().to_owned())
        .or_else(|| u.get::<String>())?;
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == NO_TRACK_PATH {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn parse_art_url(v: &glib::Variant) -> Option<String> {
    let raw = unwrap_variant(v).get::<String>()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn parse_rate(v: &glib::Variant) -> f64 {
    let u = unwrap_variant(v);
    let raw = u.get::<f64>().unwrap_or(1.0);
    if raw.is_finite() && raw > 0.0 {
        raw
    } else {
        1.0
    }
}

/// Rút tên file từ `xesam:url`: bỏ `#fragment` và `?query`, lấy đoạn path cuối,
/// giải mã phần trăm `%XX` nếu kết quả là UTF-8 hợp lệ.
fn filename_from_url(url: &str) -> Option<String> {
    let without_frag = url.split('#').next().unwrap_or(url);
    let without_query = without_frag.split('?').next().unwrap_or(without_frag);
    let path = if let Some((_, rest)) = without_query.split_once("://") {
        // Với `file:///a/b`, `rest` bắt đầu bằng `/`; với `https://host` (không có `/`), không có tên file.
        if rest.starts_with('/') {
            rest
        } else {
            let (_, after_host) = rest.split_once('/')?;
            after_host
        }
    } else {
        without_query
    };
    let segment = path.rsplit('/').next()?;
    let decoded = percent_decode_utf8(segment);
    let trimmed = decoded.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use glib::prelude::*;

    use super::*;

    fn meta_variant(entries: Vec<(&str, glib::Variant)>) -> glib::Variant {
        let mut map: HashMap<String, glib::Variant> = HashMap::new();
        for (k, v) in entries {
            map.insert(k.to_owned(), v);
        }
        map.to_variant()
    }

    #[test]
    fn parses_artist_from_array_and_single_string() {
        let mut map = HashMap::new();
        map.insert(
            "Metadata".into(),
            meta_variant(vec![
                (
                    "xesam:artist",
                    vec!["  ", "Sơn Tùng", "", "Đen Vâu"].to_variant(),
                ),
                ("xesam:title", "Bài A".to_variant()),
            ]),
        );
        let (props, _) = parse_player_props(&map);
        assert_eq!(props.track.artist, "Sơn Tùng, Đen Vâu");

        // Một số trình duyệt / mpris-proxy gửi `xesam:artist` kiểu `s` thay vì `as`.
        let mut single_map = HashMap::new();
        single_map.insert(
            "Metadata".into(),
            meta_variant(vec![
                ("xesam:artist", "Nghệ sĩ đơn".to_variant()),
                ("xesam:title", "Bài B".to_variant()),
            ]),
        );
        let (single_props, _) = parse_player_props(&single_map);
        assert_eq!(single_props.track.artist, "Nghệ sĩ đơn");

        // Kiểu lạ không làm panic.
        let mut weird_map = HashMap::new();
        weird_map.insert(
            "Metadata".into(),
            meta_variant(vec![("xesam:artist", 42_i32.to_variant())]),
        );
        let (weird_props, _) = parse_player_props(&weird_map);
        assert_eq!(weird_props.track.artist, "");
    }

    #[test]
    fn parses_length_across_numeric_types_and_invalid_values() {
        let check = |len_var: Option<glib::Variant>, expected: Option<u64>| {
            let mut entries = vec![("xesam:title", "T".to_variant())];
            if let Some(v) = len_var {
                entries.push(("mpris:length", v));
            }
            let mut map = HashMap::new();
            map.insert("Metadata".into(), meta_variant(entries));
            let (props, _) = parse_player_props(&map);
            assert_eq!(props.track.length_ms, expected);
        };

        check(Some((215_000_000_i64).to_variant()), Some(215_000));
        check(Some((90_000_000_u64).to_variant()), Some(90_000));
        check(Some((30_000_000_i32).to_variant()), Some(30_000));
        check(Some((45_000_000_u32).to_variant()), Some(45_000));
        check(Some((12_500_000.0_f64).to_variant()), Some(12_500));
        check(Some((0_i64).to_variant()), None);
        check(Some((-1000_i64).to_variant()), None);
        check(Some((f64::NAN).to_variant()), None);
        check(Some((f64::INFINITY).to_variant()), None);
        check(Some(("not-a-number").to_variant()), None);
        check(None, None);
    }

    #[test]
    fn handles_missing_and_notrack_trackid() {
        let mut map = HashMap::new();
        let path = glib::variant::ObjectPath::try_from("/org/mpris/MediaPlayer2/Track/1").unwrap();
        map.insert(
            "Metadata".into(),
            meta_variant(vec![("mpris:trackid", path.to_variant())]),
        );
        let (props, _) = parse_player_props(&map);
        assert_eq!(
            props.track.trackid.as_deref(),
            Some("/org/mpris/MediaPlayer2/Track/1")
        );

        let no_track = glib::variant::ObjectPath::try_from(NO_TRACK_PATH).unwrap();
        map.insert(
            "Metadata".into(),
            meta_variant(vec![("mpris:trackid", no_track.to_variant())]),
        );
        let (props, _) = parse_player_props(&map);
        assert_eq!(props.track.trackid, None);

        map.insert(
            "Metadata".into(),
            meta_variant(vec![("mpris:trackid", "".to_variant())]),
        );
        let (props, _) = parse_player_props(&map);
        assert_eq!(props.track.trackid, None);
    }

    #[test]
    fn falls_back_title_from_url_and_default_vietnamese() {
        let mut map = HashMap::new();
        map.insert(
            "Metadata".into(),
            meta_variant(vec![
                ("xesam:title", "   ".to_variant()),
                (
                    "xesam:url",
                    "file:///home/user/Music/B%C3%A0i%20h%C3%A1t%2001.flac?x=1#frag".to_variant(),
                ),
            ]),
        );
        let (props, _) = parse_player_props(&map);
        assert_eq!(props.track.title, "Bài hát 01.flac");

        // URL chỉ có host hoặc đuôi `/` -> fallback "Không rõ tên bài".
        map.insert(
            "Metadata".into(),
            meta_variant(vec![("xesam:url", "https://example.com".to_variant())]),
        );
        let (props, _) = parse_player_props(&map);
        assert_eq!(props.track.title, EMPTY_TITLE_FALLBACK);

        // UTF-8 sai trong phần trăm decode -> giữ nguyên đoạn gốc.
        map.insert(
            "Metadata".into(),
            meta_variant(vec![("xesam:url", "file:///music/%FF%FE.mp3".to_variant())]),
        );
        let (props, _) = parse_player_props(&map);
        assert_eq!(props.track.title, "%FF%FE.mp3");
    }

    #[test]
    fn normalizes_rate_position_status_and_truncates_long_text() {
        let mut map = HashMap::new();
        map.insert("PlaybackStatus".into(), "WeirdState".to_variant());
        map.insert("Rate".into(), (0.0_f64).to_variant());
        map.insert("Position".into(), (300_000_000_i64).to_variant());
        let long_title = "a".repeat(10_000);
        let long_artist = "ế".repeat(600);
        let long_album = "b".repeat(700);
        map.insert(
            "Metadata".into(),
            meta_variant(vec![
                ("xesam:title", long_title.to_variant()),
                ("xesam:artist", long_artist.to_variant()),
                ("xesam:album", long_album.to_variant()),
                ("mpris:length", (100_000_000_i64).to_variant()),
                ("mpris:artUrl", "  ".to_variant()),
            ]),
        );

        let (props, unknown) = parse_player_props(&map);
        assert_eq!(props.status, PlaybackStatus::Stopped);
        assert_eq!(unknown.as_deref(), Some("WeirdState"));
        assert_eq!(props.rate, 1.0);
        // Position 300s bị kẹp về độ dài 100s.
        assert_eq!(props.position_ms, 100_000);
        assert_eq!(props.track.title.chars().count(), 512);
        assert_eq!(props.track.artist.chars().count(), 512);
        assert_eq!(props.track.album.chars().count(), 512);
        assert_eq!(props.track.art_url, None);

        // Rate âm hoặc NaN cũng về 1.0; Position âm về 0.
        let mut neg_map = HashMap::new();
        neg_map.insert("Rate".into(), (-2.0_f64).to_variant());
        neg_map.insert("Position".into(), (-5000_i64).to_variant());
        let (neg_props, _) = parse_player_props(&neg_map);
        assert_eq!(neg_props.rate, 1.0);
        assert_eq!(neg_props.position_ms, 0);
    }

    #[test]
    fn partial_properties_changed_patch_preserves_untouched_fields() {
        let mut full = HashMap::new();
        full.insert("PlaybackStatus".into(), "Playing".to_variant());
        full.insert("CanPlay".into(), true.to_variant());
        full.insert("CanPause".into(), true.to_variant());
        full.insert("CanGoNext".into(), true.to_variant());
        full.insert("CanGoPrevious".into(), false.to_variant());
        full.insert("CanSeek".into(), true.to_variant());
        full.insert("Shuffle".into(), true.to_variant());
        full.insert("Rate".into(), 1.25_f64.to_variant());
        full.insert("Position".into(), (40_000_000_i64).to_variant());
        full.insert(
            "Metadata".into(),
            meta_variant(vec![
                ("xesam:title", "Nhạc hay".to_variant()),
                ("xesam:artist", vec!["Ca sĩ"].to_variant()),
                ("xesam:album", "Đĩa 1".to_variant()),
                ("mpris:length", (180_000_000_i64).to_variant()),
                ("mpris:artUrl", "https://example.com/cover.jpg".to_variant()),
            ]),
        );

        let (mut props, unknown) = parse_player_props(&full);
        assert_eq!(unknown, None);
        assert!(props.can.shuffle);
        assert!(props.shuffle);

        // Bản vá chỉ đổi PlaybackStatus → mọi trường Metadata, Can*, Rate, Shuffle phải còn nguyên.
        let mut patch_map = HashMap::new();
        patch_map.insert("PlaybackStatus".into(), "Paused".to_variant());
        let patch = parse_player_patch(&patch_map);
        props.apply_patch(patch);

        assert_eq!(props.status, PlaybackStatus::Paused);
        assert_eq!(props.track.title, "Nhạc hay");
        assert_eq!(props.track.artist, "Ca sĩ");
        assert_eq!(props.track.album, "Đĩa 1");
        assert_eq!(
            props.track.art_url.as_deref(),
            Some("https://example.com/cover.jpg")
        );
        assert_eq!(props.track.length_ms, Some(180_000));
        assert_eq!(props.position_ms, 40_000);
        assert_eq!(props.rate, 1.25);
        assert!(props.can.next);
        assert!(!props.can.prev);
        assert!(props.shuffle);
    }

    #[test]
    fn handles_boxed_variant_values_and_all_playback_statuses() {
        let mut map = HashMap::new();
        map.insert("PlaybackStatus".into(), "Playing".to_variant().to_variant());
        map.insert("Position".into(), (12_000_000_u64).to_variant().to_variant());
        let (props, unknown) = parse_player_props(&map);
        assert_eq!(props.status, PlaybackStatus::Playing);
        assert_eq!(unknown, None);
        assert_eq!(props.position_ms, 12_000);

        let mut stopped = HashMap::new();
        stopped.insert("PlaybackStatus".into(), "Stopped".to_variant());
        let (s_props, s_unk) = parse_player_props(&stopped);
        assert_eq!(s_props.status, PlaybackStatus::Stopped);
        assert_eq!(s_unk, None);
    }

    #[test]
    fn adversarial_unicode_10kb_nan_rate_length_artist_and_partial_patch_boundaries() {
        // Chuỗi Unicode đa byte > 12 KB (emoji 4 byte + dấu tiếng Việt 3 byte): cắt đúng ranh giới 512 ký tự.
        let unicode_title = "🎵ế".repeat(3_000);
        assert!(unicode_title.len() > 10_000);
        let unicode_artist = vec!["   ".to_owned(), "🎤".repeat(300), "".to_owned(), "🎹".repeat(300)];
        let unicode_album = "Ả".repeat(3_500);
        let long_url_file = format!("file:///nhac/{}.flac", "🎼".repeat(700));

        let mut map = HashMap::new();
        map.insert("Rate".into(), f64::NAN.to_variant());
        map.insert(
            "Metadata".into(),
            meta_variant(vec![
                ("xesam:title", unicode_title.to_variant()),
                ("xesam:artist", unicode_artist.to_variant()),
                ("xesam:album", unicode_album.to_variant()),
            ]),
        );
        let (props, _) = parse_player_props(&map);
        assert_eq!(props.rate, 1.0);
        assert_eq!(props.track.title.chars().count(), 512);
        assert_eq!(props.track.artist.chars().count(), 512);
        assert_eq!(props.track.album.chars().count(), 512);
        assert!(std::str::from_utf8(props.track.title.as_bytes()).is_ok());

        // Fallback tên file từ xesam:url quá dài cũng cắt tối đa 512 ký tự, còn %20 thuần hoặc đuôi `/` về fallback.
        let mut url_long = HashMap::new();
        url_long.insert(
            "Metadata".into(),
            meta_variant(vec![("xesam:url", long_url_file.to_variant())]),
        );
        let (p_url_long, _) = parse_player_props(&url_long);
        assert_eq!(p_url_long.track.title.chars().count(), 512);

        for blank_url in [
            "file:///music/%20%20%20",
            "file:///music/album/",
        ] {
            let mut m = HashMap::new();
            m.insert(
                "Metadata".into(),
                meta_variant(vec![("xesam:url", blank_url.to_variant())]),
            );
            let (p, _) = parse_player_props(&m);
            assert_eq!(p.track.title, EMPTY_TITLE_FALLBACK);
        }

        // Chuỗi % sai dạng (%2, %ZZ) không làm panic và giữ nguyên.
        let mut bad_pct = HashMap::new();
        bad_pct.insert(
            "Metadata".into(),
            meta_variant(vec![("xesam:url", "file:///music/bai%2%ZZ.mp3".to_variant())]),
        );
        let (p_bad_pct, _) = parse_player_props(&bad_pct);
        assert_eq!(p_bad_pct.track.title, "bai%2%ZZ.mp3");

        // Rate vô cực âm/dương đều rơi về 1.0; artist toàn khoảng trắng về rỗng; trackid dạng `s` NoTrack về None.
        for bad_rate in [f64::INFINITY, f64::NEG_INFINITY] {
            let mut m = HashMap::new();
            m.insert("Rate".into(), bad_rate.to_variant());
            let (p, _) = parse_player_props(&m);
            assert_eq!(p.rate, 1.0);
        }
        let mut empty_artist = HashMap::new();
        empty_artist.insert(
            "Metadata".into(),
            meta_variant(vec![
                ("xesam:artist", vec!["", "   "].to_variant()),
                ("mpris:trackid", NO_TRACK_PATH.to_variant()),
            ]),
        );
        let (p_ea, _) = parse_player_props(&empty_artist);
        assert_eq!(p_ea.track.artist, "");
        assert_eq!(p_ea.track.trackid, None);

        // Các biên của mpris:length: f64 âm, f64 < 1000 us, -inf, u32=0, i32=-1, u64::MAX.
        let check_len = |v: glib::Variant, expected: Option<u64>| {
            let mut m = HashMap::new();
            m.insert("Metadata".into(), meta_variant(vec![("mpris:length", v)]));
            assert_eq!(parse_player_props(&m).0.track.length_ms, expected);
        };
        check_len((-5000.0_f64).to_variant(), None);
        check_len((500.0_f64).to_variant(), None);
        check_len(f64::NEG_INFINITY.to_variant(), None);
        check_len((0_u32).to_variant(), None);
        check_len((-1_i32).to_variant(), None);
        check_len(u64::MAX.to_variant(), Some(u64::MAX / 1000));

        // Bản vá PropertiesChanged từng phần: Position vượt độ dài hiện tại bị kẹp; Metadata ngắn hơn cũng kẹp Position cũ.
        let mut base_map = HashMap::new();
        base_map.insert("Position".into(), (50_000_000_i64).to_variant());
        base_map.insert(
            "Metadata".into(),
            meta_variant(vec![
                ("xesam:title", "Gốc".to_variant()),
                ("mpris:length", (100_000_000_i64).to_variant()),
            ]),
        );
        let (mut base, _) = parse_player_props(&base_map);
        let mut pos_patch = HashMap::new();
        pos_patch.insert("Position".into(), (250_000_000_i64).to_variant());
        base.apply_patch(parse_player_patch(&pos_patch));
        assert_eq!(base.position_ms, 100_000);
        assert_eq!(base.track.title, "Gốc");

        let mut short_meta_patch = HashMap::new();
        short_meta_patch.insert(
            "Metadata".into(),
            meta_variant(vec![
                ("xesam:title", "Ngắn hơn".to_variant()),
                ("mpris:length", (30_000_000_i64).to_variant()),
            ]),
        );
        base.apply_patch(parse_player_patch(&short_meta_patch));
        assert_eq!(base.position_ms, 30_000);
    }
}
