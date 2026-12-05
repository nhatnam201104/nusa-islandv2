//! Máy trạng thái thuần cho feature `media` (Mốc 2, T4, Q1, Q2).
//!
//! `MediaState::apply(self, event, now_ms) -> (Self, Vec<MediaEffect>)` bất biến, không I/O,
//! không D-Bus, không GTK. Nhận `now_ms` từ ngoài để unit test xác định 100%.

use std::collections::HashMap;

use super::mpris::{
    CanControls, MprisPlayerPatch, MprisPlayerProps, MprisTrack, PlaybackStatus, truncate_chars,
    MAX_TEXT_CHARS,
};
use super::protocol::{ControlAction, MediaOut, MediaStateWire};

/// Chuỗi hiển thị khi không có player nào (Q7).
pub(super) const EMPTY_STATE_TITLE: &str = "Không có gì đang phát";
const MPRIS_BUS_PREFIX: &str = "org.mpris.MediaPlayer2.";
const PLAYERCTLD_NAME: &str = "org.mpris.MediaPlayer2.playerctld";
const PLAYERCTLD_PREFIX: &str = "org.mpris.MediaPlayer2.playerctld.";

/// Ảnh chụp trạng thái để tầng giao diện (`view/`) đọc trực tiếp.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PlayerSnapshot {
    pub has_player: bool,
    pub player_name: Option<String>,
    pub status: PlaybackStatus,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_path: Option<String>,
    pub length_ms: Option<u64>,
    pub position_ms: u64,
    pub at_ms: u64,
    pub rate: f64,
    pub can: CanControls,
    pub shuffle: bool,
}

impl Default for PlayerSnapshot {
    fn default() -> Self {
        Self {
            has_player: false,
            player_name: None,
            status: PlaybackStatus::Stopped,
            title: EMPTY_STATE_TITLE.to_owned(),
            artist: String::new(),
            album: String::new(),
            art_path: None,
            length_ms: None,
            position_ms: 0,
            at_ms: 0,
            rate: 1.0,
            can: CanControls::default(),
            shuffle: false,
        }
    }
}

#[allow(dead_code)] // Dùng bởi module view/ (T7–T9).
impl PlayerSnapshot {
    /// Ngoại suy vị trí phát tại thời điểm `now_ms` (Ghi chú T1, T4).
    pub(super) fn position_at(&self, now_ms: u64) -> u64 {
        extrapolate_position(
            self.status,
            self.position_ms,
            self.at_ms,
            self.rate,
            self.length_ms,
            now_ms,
        )
    }
}

/// Lệnh D-Bus gửi tới player chính.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PlayerCommand {
    Play,
    Pause,
    PlayPause,
    Next,
    Prev,
    SetPosition { track_id: String, position_us: i64 },
    Seek { offset_us: i64 },
    SetShuffle { on: bool },
}

/// Sự kiện đầu vào của [`MediaState::apply`].
#[derive(Debug, Clone, PartialEq)]
pub(super) enum MediaEvent {
    /// Quét `ListNames` ban đầu hoàn tất: nếu chưa phát bản tin nào thì phát `player: null`.
    InitialSyncComplete,
    PlayerAppeared {
        bus_name: String,
        props: MprisPlayerProps,
    },
    PlayerPatched {
        bus_name: String,
        patch: MprisPlayerPatch,
    },
    PlayerPosition {
        bus_name: String,
        position_ms: u64,
    },
    PlayerSeeked {
        bus_name: String,
        position_ms: u64,
    },
    PlayerVanished {
        bus_name: String,
    },
    ArtLoaded {
        id: u64,
        path: String,
    },
    ArtFailed {
        id: u64,
    },
    UserControl(ControlAction),
}

/// Hệ quả thuần do tầng điều phối (`service.rs` / `mod.rs`) thực thi.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum MediaEffect {
    SendState(MediaOut),
    SetActivity(bool),
    CallPlayer {
        bus_name: String,
        command: PlayerCommand,
    },
    RefreshPosition {
        bus_name: String,
    },
    FetchArt {
        id: u64,
        url: String,
    },
    CancelArt,
}

#[derive(Debug, Clone, PartialEq)]
struct PlayerEntry {
    props: MprisPlayerProps,
    reg_seq: u64,
    last_playing_seq: u64,
    position_at_ms: u64,
}

/// Dữ liệu quan sát được dùng để khử trùng lặp bản tin `media.state` (loại trừ `at_ms`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct ObservableState {
    player: String,
    status: PlaybackStatus,
    title: String,
    artist: String,
    album: String,
    art: Option<String>,
    length_ms: Option<u64>,
    position_ms: u64,
    rate_bits: u64,
    can: CanControls,
    shuffle: bool,
}

/// Trạng thái thuần của toàn bộ feature `media`.
#[derive(Debug, Clone, Default)]
pub(super) struct MediaState {
    players: HashMap<String, PlayerEntry>,
    primary: Option<String>,
    next_seq: u64,
    art_request_id: u64,
    art_in_flight: bool,
    active_art_url: Option<String>,
    art_path: Option<String>,
    loaded_art_url: Option<String>,
    loaded_art_path: Option<String>,
    last_emitted_activity: bool,
    /// `None` = chưa phát tin nào; `Some(None)` = đã phát `player: null`; `Some(Some(_))` = đã phát player.
    last_emitted: Option<Option<ObservableState>>,
}

/// Bỏ qua `playerctld` và các tên không phải MPRIS2 (Q1).
pub(super) fn is_ignored_bus_name(name: &str) -> bool {
    !name.starts_with(MPRIS_BUS_PREFIX)
        || name == PLAYERCTLD_NAME
        || name.starts_with(PLAYERCTLD_PREFIX)
}

impl MediaState {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// Trả ảnh chụp hiện tại của player chính cho tầng giao diện.
    pub(super) fn snapshot(&self) -> PlayerSnapshot {
        let Some(bus_name) = self.primary.as_deref() else {
            return PlayerSnapshot::default();
        };
        let Some(entry) = self.players.get(bus_name) else {
            return PlayerSnapshot::default();
        };
        PlayerSnapshot {
            has_player: true,
            player_name: Some(wire_player_name(bus_name)),
            status: entry.props.status,
            title: entry.props.track.title.clone(),
            artist: entry.props.track.artist.clone(),
            album: entry.props.track.album.clone(),
            art_path: self.art_path.clone(),
            length_ms: entry.props.track.length_ms,
            position_ms: entry.props.position_ms,
            at_ms: entry.position_at_ms,
            rate: entry.props.rate,
            can: entry.props.can,
            shuffle: entry.props.shuffle,
        }
    }

    /// Tên D-Bus đầy đủ của player chính hiện tại (nếu có).
    pub(super) fn primary_bus_name(&self) -> Option<&str> {
        self.primary.as_deref()
    }

    /// Player chính có đang `Playing` hay không.
    pub(super) fn is_playing(&self) -> bool {
        self.primary_entry()
            .is_some_and(|e| e.props.status == PlaybackStatus::Playing)
    }

    /// Ngoại suy vị trí phát của player chính tại `now_ms`.
    #[allow(dead_code)] // Dùng trong test và hỗ trợ position_at thuần.
    pub(super) fn position_at(&self, now_ms: u64) -> u64 {
        let Some(entry) = self.primary_entry() else {
            return 0;
        };
        extrapolate_position(
            entry.props.status,
            entry.props.position_ms,
            entry.position_at_ms,
            entry.props.rate,
            entry.props.track.length_ms,
            now_ms,
        )
    }

    /// Áp một sự kiện lên trạng thái hiện tại, trả về trạng thái mới và danh sách effect cần chạy.
    pub(super) fn apply(mut self, event: MediaEvent, now_ms: u64) -> (Self, Vec<MediaEffect>) {
        let mut effects = Vec::new();
        match event {
            MediaEvent::InitialSyncComplete => {
                if self.last_emitted.is_none() {
                    self.emit_state_if_changed(&mut effects);
                }
            }
            MediaEvent::PlayerAppeared { bus_name, mut props } => {
                if is_ignored_bus_name(&bus_name) {
                    return (self, effects);
                }
                sanitize_props(&mut props);
                self.next_seq += 1;
                let seq = self.next_seq;
                let is_playing = props.status == PlaybackStatus::Playing;
                let entry = PlayerEntry {
                    props,
                    reg_seq: seq,
                    last_playing_seq: if is_playing { seq } else { 0 },
                    position_at_ms: now_ms,
                };
                self.players.insert(bus_name.clone(), entry);

                let switched_primary = if is_playing {
                    let prev = self.primary.as_deref();
                    let changed = prev != Some(bus_name.as_str());
                    self.primary = Some(bus_name.clone());
                    changed || is_playing
                } else if self.primary.is_none() {
                    self.primary = Some(bus_name.clone());
                    false
                } else {
                    false
                };

                if is_playing && switched_primary {
                    effects.push(MediaEffect::RefreshPosition { bus_name });
                }
                self.sync_outputs(&mut effects);
            }
            MediaEvent::PlayerPatched { bus_name, patch } => {
                if is_ignored_bus_name(&bus_name) {
                    return (self, effects);
                }
                let Some(entry) = self.players.get_mut(&bus_name) else {
                    return (self, effects);
                };

                let was_playing = entry.props.status == PlaybackStatus::Playing;
                let old_rate = entry.props.rate;
                let old_track_key = track_identity(&entry.props.track);
                let has_explicit_pos = patch.position_ms.is_some();
                let rate_changed = patch
                    .rate
                    .is_some_and(|r| r.is_finite() && r > 0.0 && (r - old_rate).abs() > f64::EPSILON);

                // Khi Rate thay đổi lúc đang phát mà không kèm Position mới, neo vị trí hiện tại
                // tại `now_ms` trước khi đổi tốc độ ngoại suy (Ghi chú T4).
                if rate_changed && was_playing && !has_explicit_pos {
                    entry.props.position_ms = extrapolate_position(
                        entry.props.status,
                        entry.props.position_ms,
                        entry.position_at_ms,
                        old_rate,
                        entry.props.track.length_ms,
                        now_ms,
                    );
                    entry.position_at_ms = now_ms;
                }

                entry.props.apply_patch(patch);
                sanitize_props(&mut entry.props);

                let now_playing = entry.props.status == PlaybackStatus::Playing;
                let became_playing = !was_playing && now_playing;
                let track_changed = track_identity(&entry.props.track) != old_track_key;

                if has_explicit_pos || became_playing || track_changed || rate_changed {
                    entry.position_at_ms = now_ms;
                }

                if became_playing {
                    self.next_seq += 1;
                    entry.last_playing_seq = self.next_seq;
                    self.primary = Some(bus_name.clone());
                    effects.push(MediaEffect::RefreshPosition { bus_name });
                }

                self.sync_outputs(&mut effects);
            }
            MediaEvent::PlayerPosition {
                bus_name,
                position_ms,
            }
            | MediaEvent::PlayerSeeked {
                bus_name,
                position_ms,
            } => {
                if let Some(entry) = self.players.get_mut(&bus_name) {
                    entry.props.position_ms = clamp_position(position_ms, entry.props.track.length_ms);
                    entry.position_at_ms = now_ms;
                    self.sync_outputs(&mut effects);
                }
            }
            MediaEvent::PlayerVanished { bus_name } => {
                if self.players.remove(&bus_name).is_none() {
                    return (self, effects);
                }
                if self.primary.as_deref() == Some(bus_name.as_str()) {
                    self.primary = self.pick_fallback_primary();
                    if let Some(new_primary) = self.primary.clone()
                        && self.players.get(&new_primary).is_some_and(|e| e.props.status == PlaybackStatus::Playing)
                    {
                        effects.push(MediaEffect::RefreshPosition {
                            bus_name: new_primary,
                        });
                    }
                }
                self.sync_outputs(&mut effects);
            }
            MediaEvent::ArtLoaded { id, path } => {
                if id == self.art_request_id {
                    self.art_in_flight = false;
                    self.art_path = Some(path.clone());
                    self.loaded_art_url = self.active_art_url.clone();
                    self.loaded_art_path = Some(path);
                    self.sync_outputs(&mut effects);
                }
            }
            MediaEvent::ArtFailed { id } => {
                if id == self.art_request_id {
                    self.art_in_flight = false;
                    self.art_path = None;
                    self.sync_outputs(&mut effects);
                }
            }
            MediaEvent::UserControl(action) => {
                if let Some(bus_name) = self.primary.clone()
                    && let Some(command) = self.build_command(&bus_name, action, now_ms)
                {
                    effects.push(MediaEffect::CallPlayer { bus_name, command });
                }
            }
        }
        (self, effects)
    }

    fn primary_entry(&self) -> Option<&PlayerEntry> {
        let name = self.primary.as_deref()?;
        self.players.get(name)
    }

    fn pick_fallback_primary(&self) -> Option<String> {
        let best_playing = self
            .players
            .iter()
            .filter(|(_, e)| e.props.status == PlaybackStatus::Playing)
            .max_by_key(|(_, e)| (e.last_playing_seq, e.reg_seq))
            .map(|(name, _)| name.clone());
        if best_playing.is_some() {
            return best_playing;
        }
        self.players
            .iter()
            .max_by_key(|(_, e)| (e.last_playing_seq, e.reg_seq))
            .map(|(name, _)| name.clone())
    }

    fn build_command(
        &self,
        bus_name: &str,
        action: ControlAction,
        now_ms: u64,
    ) -> Option<PlayerCommand> {
        let entry = self.players.get(bus_name)?;
        Some(match action {
            ControlAction::Play => PlayerCommand::Play,
            ControlAction::Pause => PlayerCommand::Pause,
            ControlAction::PlayPause => PlayerCommand::PlayPause,
            ControlAction::Next => PlayerCommand::Next,
            ControlAction::Prev => PlayerCommand::Prev,
            ControlAction::Shuffle { on } => PlayerCommand::SetShuffle { on },
            ControlAction::Seek { ms } => {
                let target_ms = clamp_position(ms, entry.props.track.length_ms);
                if let Some(track_id) = entry.props.track.trackid.clone() {
                    let position_us = i64::try_from(target_ms)
                        .unwrap_or(i64::MAX / 1000)
                        .saturating_mul(1000);
                    PlayerCommand::SetPosition {
                        track_id,
                        position_us,
                    }
                } else {
                    let curr_ms = self.position_at(now_ms);
                    let diff_ms = (target_ms as i128) - (curr_ms as i128);
                    let offset_us = (diff_ms * 1000)
                        .clamp(i64::MIN as i128, i64::MAX as i128) as i64;
                    PlayerCommand::Seek { offset_us }
                }
            }
        })
    }

    fn sync_outputs(&mut self, effects: &mut Vec<MediaEffect>) {
        self.sync_art(effects);

        let should_be_active = self.is_playing();
        if should_be_active != self.last_emitted_activity {
            self.last_emitted_activity = should_be_active;
            effects.push(MediaEffect::SetActivity(should_be_active));
        }

        self.emit_state_if_changed(effects);
    }

    fn sync_art(&mut self, effects: &mut Vec<MediaEffect>) {
        let desired_url = self
            .primary_entry()
            .and_then(|e| e.props.track.art_url.clone());

        if desired_url == self.active_art_url {
            return;
        }

        if let Some(ref url) = desired_url
            && self.loaded_art_url.as_ref() == Some(url)
            && self.loaded_art_path.is_some()
        {
            if self.art_in_flight {
                self.art_in_flight = false;
                effects.push(MediaEffect::CancelArt);
            }
            self.art_request_id += 1;
            self.active_art_url = Some(url.clone());
            self.art_path = self.loaded_art_path.clone();
            return;
        }

        if self.art_in_flight {
            self.art_in_flight = false;
            effects.push(MediaEffect::CancelArt);
        }
        self.art_request_id += 1;
        self.active_art_url = desired_url.clone();
        self.art_path = None;

        if let Some(url) = desired_url {
            self.art_in_flight = true;
            effects.push(MediaEffect::FetchArt {
                id: self.art_request_id,
                url,
            });
        }
    }

    fn emit_state_if_changed(&mut self, effects: &mut Vec<MediaEffect>) {
        let current = self.observable_state();
        if self.last_emitted.as_ref() == Some(&current) {
            return;
        }
        let wire = self.to_wire_state();
        self.last_emitted = Some(current);
        effects.push(MediaEffect::SendState(wire));
    }

    fn observable_state(&self) -> Option<ObservableState> {
        let bus_name = self.primary.as_deref()?;
        let entry = self.players.get(bus_name)?;
        Some(ObservableState {
            player: wire_player_name(bus_name),
            status: entry.props.status,
            title: entry.props.track.title.clone(),
            artist: entry.props.track.artist.clone(),
            album: entry.props.track.album.clone(),
            art: self.art_path.clone(),
            length_ms: entry.props.track.length_ms,
            position_ms: entry.props.position_ms,
            rate_bits: entry.props.rate.to_bits(),
            can: entry.props.can,
            shuffle: entry.props.shuffle,
        })
    }

    fn to_wire_state(&self) -> MediaOut {
        let Some(bus_name) = self.primary.as_deref() else {
            return MediaOut::empty();
        };
        let Some(entry) = self.players.get(bus_name) else {
            return MediaOut::empty();
        };
        MediaOut::State {
            player: Some(wire_player_name(bus_name)),
            info: Some(MediaStateWire {
                status: entry.props.status,
                title: entry.props.track.title.clone(),
                artist: entry.props.track.artist.clone(),
                album: entry.props.track.album.clone(),
                art: self.art_path.clone(),
                length_ms: entry.props.track.length_ms,
                position_ms: entry.props.position_ms,
                at_ms: entry.position_at_ms,
                rate: entry.props.rate,
                can: entry.props.can,
                shuffle: entry.props.shuffle,
            }),
        }
    }
}

fn wire_player_name(bus_name: &str) -> String {
    bus_name
        .strip_prefix(MPRIS_BUS_PREFIX)
        .unwrap_or(bus_name)
        .to_owned()
}

fn clamp_position(pos_ms: u64, length_ms: Option<u64>) -> u64 {
    match length_ms {
        Some(len) => pos_ms.min(len),
        None => pos_ms,
    }
}

fn extrapolate_position(
    status: PlaybackStatus,
    position_ms: u64,
    at_ms: u64,
    rate: f64,
    length_ms: Option<u64>,
    now_ms: u64,
) -> u64 {
    let raw = if status == PlaybackStatus::Playing {
        let elapsed_ms = now_ms.saturating_sub(at_ms) as f64;
        let safe_rate = if rate.is_finite() && rate > 0.0 {
            rate
        } else {
            1.0
        };
        let delta = (elapsed_ms * safe_rate).round();
        let delta_u64 = if delta.is_finite() && delta >= 0.0 {
            delta as u64
        } else {
            0
        };
        position_ms.saturating_add(delta_u64)
    } else {
        position_ms
    };
    clamp_position(raw, length_ms)
}

fn sanitize_props(props: &mut MprisPlayerProps) {
    props.track.title = truncate_chars(&props.track.title, MAX_TEXT_CHARS);
    props.track.artist = truncate_chars(&props.track.artist, MAX_TEXT_CHARS);
    props.track.album = truncate_chars(&props.track.album, MAX_TEXT_CHARS);
    if !props.rate.is_finite() || props.rate <= 0.0 {
        props.rate = 1.0;
    }
    props.position_ms = clamp_position(props.position_ms, props.track.length_ms);
}

fn track_identity(
    track: &MprisTrack,
) -> (
    Option<String>,
    String,
    String,
    String,
    Option<u64>,
    Option<String>,
) {
    (
        track.trackid.clone(),
        track.title.clone(),
        track.artist.clone(),
        track.album.clone(),
        track.length_ms,
        track.art_url.clone(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player_props(title: &str, status: PlaybackStatus, art_url: Option<&str>) -> MprisPlayerProps {
        MprisPlayerProps {
            status,
            track: MprisTrack {
                trackid: Some(format!("/track/{title}")),
                title: title.to_owned(),
                artist: "Artist".to_owned(),
                album: "Album".to_owned(),
                art_url: art_url.map(str::to_owned),
                length_ms: Some(200_000),
            },
            position_ms: 10_000,
            rate: 1.0,
            can: CanControls {
                play: true,
                pause: true,
                next: true,
                prev: true,
                seek: true,
                shuffle: false,
            },
            shuffle: false,
        }
    }

    fn has_activity(effects: &[MediaEffect]) -> Option<bool> {
        effects.iter().rev().find_map(|e| match e {
            MediaEffect::SetActivity(on) => Some(*on),
            _ => None,
        })
    }

    fn sent_states(effects: &[MediaEffect]) -> Vec<&MediaOut> {
        effects
            .iter()
            .filter_map(|e| match e {
                MediaEffect::SendState(out) => Some(out),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn single_playing_player_sets_activity_and_emits_full_state() {
        let state = MediaState::new();
        let (state, fx) = state.apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.firefox.instance_1_23".into(),
                props: player_props("Song 1", PlaybackStatus::Playing, None),
            },
            1000,
        );
        assert_eq!(has_activity(&fx), Some(true));
        let states = sent_states(&fx);
        assert_eq!(states.len(), 1);
        match states[0] {
            MediaOut::State {
                player: Some(p),
                info: Some(info),
            } => {
                assert_eq!(p, "firefox.instance_1_23");
                assert_eq!(info.status, PlaybackStatus::Playing);
                assert_eq!(info.title, "Song 1");
                assert_eq!(info.at_ms, 1000);
            }
            other => panic!("unexpected state: {other:?}"),
        }
        assert!(state.is_playing());
    }

    #[test]
    fn primary_selection_follows_q1_across_two_players() {
        let s = MediaState::new();
        let (s, _) = s.apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.playerA".into(),
                props: player_props("A", PlaybackStatus::Playing, None),
            },
            100,
        );
        // B chuyển Playing sau A → B thành player chính.
        let (s, _) = s.apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.playerB".into(),
                props: player_props("B", PlaybackStatus::Playing, None),
            },
            200,
        );
        assert_eq!(s.primary_bus_name(), Some("org.mpris.MediaPlayer2.playerB"));

        // Cho A tạm dừng trước khi kiểm tra trường hợp B dừng không tự nhảy về A đang Paused.
        let (s, _) = s.apply(
            MediaEvent::PlayerPatched {
                bus_name: "org.mpris.MediaPlayer2.playerA".into(),
                patch: MprisPlayerPatch {
                    status: Some(PlaybackStatus::Paused),
                    ..Default::default()
                },
            },
            250,
        );

        // B Paused → vẫn giữ B là chính (không nhảy về A).
        let (s, fx) = s.apply(
            MediaEvent::PlayerPatched {
                bus_name: "org.mpris.MediaPlayer2.playerB".into(),
                patch: MprisPlayerPatch {
                    status: Some(PlaybackStatus::Paused),
                    ..Default::default()
                },
            },
            300,
        );
        assert_eq!(s.primary_bus_name(), Some("org.mpris.MediaPlayer2.playerB"));
        assert_eq!(has_activity(&fx), Some(false));

        // A Playing lại → A thành player chính.
        let (s, fx) = s.apply(
            MediaEvent::PlayerPatched {
                bus_name: "org.mpris.MediaPlayer2.playerA".into(),
                patch: MprisPlayerPatch {
                    status: Some(PlaybackStatus::Playing),
                    ..Default::default()
                },
            },
            400,
        );
        assert_eq!(s.primary_bus_name(), Some("org.mpris.MediaPlayer2.playerA"));
        assert_eq!(has_activity(&fx), Some(true));
    }

    #[test]
    fn vanishing_primary_hands_over_to_playing_player_without_toggling_activity() {
        let s = MediaState::new();
        let (s, _) = s.apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.a".into(),
                props: player_props("A", PlaybackStatus::Playing, None),
            },
            100,
        );
        let (s, _) = s.apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.b".into(),
                props: player_props("B", PlaybackStatus::Playing, None),
            },
            200,
        );
        // B biến mất trong khi A vẫn Playing → chuyển sang A, activity giữ nguyên true (không off rồi on).
        let (s, fx) = s.apply(
            MediaEvent::PlayerVanished {
                bus_name: "org.mpris.MediaPlayer2.b".into(),
            },
            300,
        );
        assert_eq!(s.primary_bus_name(), Some("org.mpris.MediaPlayer2.a"));
        assert_eq!(has_activity(&fx), None);
        assert_eq!(sent_states(&fx).len(), 1);
    }

    #[test]
    fn playerctld_is_always_ignored() {
        let s = MediaState::new();
        let (s, fx) = s.apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.playerctld".into(),
                props: player_props("Proxy", PlaybackStatus::Playing, None),
            },
            100,
        );
        assert_eq!(s.primary_bus_name(), None);
        assert!(fx.is_empty());

        let (s, fx2) = s.apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.playerctld.instance1".into(),
                props: player_props("Proxy2", PlaybackStatus::Playing, None),
            },
            150,
        );
        assert_eq!(s.primary_bus_name(), None);
        assert!(fx2.is_empty());
    }

    #[test]
    fn paused_stopped_and_empty_drop_activity_and_emit_null_player() {
        let s = MediaState::new();
        let (s, _) = s.apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.vlc".into(),
                props: player_props("Track", PlaybackStatus::Playing, None),
            },
            100,
        );
        let (s, fx_pause) = s.apply(
            MediaEvent::PlayerPatched {
                bus_name: "org.mpris.MediaPlayer2.vlc".into(),
                patch: MprisPlayerPatch {
                    status: Some(PlaybackStatus::Paused),
                    ..Default::default()
                },
            },
            200,
        );
        assert_eq!(has_activity(&fx_pause), Some(false));

        let (s, fx_stop) = s.apply(
            MediaEvent::PlayerPatched {
                bus_name: "org.mpris.MediaPlayer2.vlc".into(),
                patch: MprisPlayerPatch {
                    status: Some(PlaybackStatus::Stopped),
                    ..Default::default()
                },
            },
            300,
        );
        // Activity đã là false nên không bắn trùng SetActivity(false).
        assert_eq!(has_activity(&fx_stop), None);
        assert_eq!(sent_states(&fx_stop).len(), 1);

        let (s, fx_gone) = s.apply(
            MediaEvent::PlayerVanished {
                bus_name: "org.mpris.MediaPlayer2.vlc".into(),
            },
            400,
        );
        assert_eq!(s.primary_bus_name(), None);
        assert_eq!(sent_states(&fx_gone), vec![&MediaOut::empty()]);
    }

    #[test]
    fn seeked_and_rate_change_update_extrapolation_anchor() {
        let s = MediaState::new();
        let (s, _) = s.apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.vlc".into(),
                props: player_props("Track", PlaybackStatus::Playing, None),
            },
            1_000,
        );
        assert_eq!(s.position_at(4_000), 13_000);

        // Seeked cập nhật position_ms và at_ms.
        let (s, fx) = s.apply(
            MediaEvent::PlayerSeeked {
                bus_name: "org.mpris.MediaPlayer2.vlc".into(),
                position_ms: 50_000,
            },
            5_000,
        );
        assert_eq!(sent_states(&fx).len(), 1);
        assert_eq!(s.position_at(7_000), 52_000);

        // Đổi Rate sang 2.0 tại t=7_000 neo position ở 52_000 rồi ngoại suy 2x từ đó.
        let (s, fx_rate) = s.apply(
            MediaEvent::PlayerPatched {
                bus_name: "org.mpris.MediaPlayer2.vlc".into(),
                patch: MprisPlayerPatch {
                    rate: Some(2.0),
                    ..Default::default()
                },
            },
            7_000,
        );
        assert_eq!(sent_states(&fx_rate).len(), 1);
        assert_eq!(s.position_at(10_000), 58_000);

        // Kẹp ở length_ms (200_000).
        assert_eq!(s.position_at(500_000), 200_000);

        // Khi Paused thì đứng yên tại position_ms.
        let (s, _) = s.apply(
            MediaEvent::PlayerPatched {
                bus_name: "org.mpris.MediaPlayer2.vlc".into(),
                patch: MprisPlayerPatch {
                    status: Some(PlaybackStatus::Paused),
                    ..Default::default()
                },
            },
            10_000,
        );
        assert_eq!(s.position_at(99_000), 52_000);
    }

    #[test]
    fn art_fetch_cancels_on_track_change_and_ignores_stale_completion() {
        let s = MediaState::new();
        let (s, fx1) = s.apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.spotify".into(),
                props: player_props("T1", PlaybackStatus::Playing, Some("https://img/1.jpg")),
            },
            100,
        );
        let id1 = fx1
            .iter()
            .find_map(|e| match e {
                MediaEffect::FetchArt { id, url } if url == "https://img/1.jpg" => Some(*id),
                _ => None,
            })
            .expect("phải tải ảnh 1");

        // Đổi bài sang ảnh 2 trước khi ảnh 1 xong → CancelArt + FetchArt mới.
        let mut t2 = player_props("T2", PlaybackStatus::Playing, Some("https://img/2.jpg")).track;
        t2.trackid = Some("/track/T2".into());
        let (s, fx2) = s.apply(
            MediaEvent::PlayerPatched {
                bus_name: "org.mpris.MediaPlayer2.spotify".into(),
                patch: MprisPlayerPatch {
                    track: Some(t2),
                    ..Default::default()
                },
            },
            200,
        );
        assert!(fx2.contains(&MediaEffect::CancelArt));
        let id2 = fx2
            .iter()
            .find_map(|e| match e {
                MediaEffect::FetchArt { id, url } if url == "https://img/2.jpg" => Some(*id),
                _ => None,
            })
            .expect("phải tải ảnh 2");
        assert_ne!(id1, id2);

        // Ảnh 1 hoàn tất muộn → bị bỏ qua hoàn toàn.
        let (s, fx_stale) = s.apply(
            MediaEvent::ArtLoaded {
                id: id1,
                path: "/cache/old".into(),
            },
            250,
        );
        assert!(fx_stale.is_empty());
        assert_eq!(s.snapshot().art_path, None);

        // Ảnh 2 hoàn tất → cập nhật snapshot và phát media.state mới.
        let (s, fx_ok) = s.apply(
            MediaEvent::ArtLoaded {
                id: id2,
                path: "/cache/new".into(),
            },
            300,
        );
        assert_eq!(s.snapshot().art_path.as_deref(), Some("/cache/new"));
        assert_eq!(sent_states(&fx_ok).len(), 1);
    }

    #[test]
    fn same_art_url_on_next_track_reuses_cached_path_without_refetch() {
        let s = MediaState::new();
        let (s, fx1) = s.apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.spotify".into(),
                props: player_props("A1", PlaybackStatus::Playing, Some("https://img/album.jpg")),
            },
            100,
        );
        let id1 = fx1
            .iter()
            .find_map(|e| match e {
                MediaEffect::FetchArt { id, .. } => Some(*id),
                _ => None,
            })
            .unwrap();
        let (s, _) = s.apply(
            MediaEvent::ArtLoaded {
                id: id1,
                path: "/cache/album".into(),
            },
            150,
        );

        let mut track2 =
            player_props("A2", PlaybackStatus::Playing, Some("https://img/album.jpg")).track;
        track2.trackid = Some("/track/A2".into());
        let (s, fx2) = s.apply(
            MediaEvent::PlayerPatched {
                bus_name: "org.mpris.MediaPlayer2.spotify".into(),
                patch: MprisPlayerPatch {
                    track: Some(track2),
                    ..Default::default()
                },
            },
            200,
        );
        assert!(!fx2.iter().any(|e| matches!(e, MediaEffect::FetchArt { .. })));
        assert!(!fx2.contains(&MediaEffect::CancelArt));
        assert_eq!(s.snapshot().art_path.as_deref(), Some("/cache/album"));
        assert_eq!(has_activity(&fx2), None);
    }

    #[test]
    fn identical_properties_changed_emits_zero_messages_and_ignores_at_ms() {
        let s = MediaState::new();
        let (s, fx1) = s.apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.chrome".into(),
                props: player_props("Track", PlaybackStatus::Playing, None),
            },
            100,
        );
        assert_eq!(sent_states(&fx1).len(), 1);

        // Bản vá giống hệt ở thời điểm `now_ms = 9999` → 0 tin ra.
        let (s, fx2) = s.apply(
            MediaEvent::PlayerPatched {
                bus_name: "org.mpris.MediaPlayer2.chrome".into(),
                patch: MprisPlayerPatch {
                    status: Some(PlaybackStatus::Playing),
                    rate: Some(1.0),
                    can_next: Some(true),
                    ..Default::default()
                },
            },
            9_999,
        );
        assert!(sent_states(&fx2).is_empty());
        assert_eq!(s.snapshot().at_ms, 100);
    }

    #[test]
    fn seek_uses_set_position_with_trackid_and_relative_seek_without_trackid() {
        let s = MediaState::new();
        let (s, _) = s.apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.p1".into(),
                props: player_props("T", PlaybackStatus::Playing, None),
            },
            1_000,
        );
        let (s, fx) = s.apply(MediaEvent::UserControl(ControlAction::Seek { ms: 90_000 }), 2_000);
        assert_eq!(
            fx,
            vec![MediaEffect::CallPlayer {
                bus_name: "org.mpris.MediaPlayer2.p1".into(),
                command: PlayerCommand::SetPosition {
                    track_id: "/track/T".into(),
                    position_us: 90_000_000,
                },
            }]
        );

        // Không có trackid → Seek tương đối so với position_at(now_ms).
        let mut no_tid = player_props("NoTid", PlaybackStatus::Paused, None);
        no_tid.track.trackid = None;
        no_tid.position_ms = 20_000;
        let (s2, _) = MediaState::new().apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.p2".into(),
                props: no_tid,
            },
            1_000,
        );
        let (_, fx_rel) =
            s2.apply(MediaEvent::UserControl(ControlAction::Seek { ms: 50_000 }), 2_000);
        assert_eq!(
            fx_rel,
            vec![MediaEffect::CallPlayer {
                bus_name: "org.mpris.MediaPlayer2.p2".into(),
                command: PlayerCommand::Seek {
                    offset_us: 30_000_000,
                },
            }]
        );
        assert!(s.snapshot().has_player);
    }

    #[test]
    fn initial_sync_complete_emits_null_only_when_no_player_seen() {
        let (s, fx) = MediaState::new().apply(MediaEvent::InitialSyncComplete, 100);
        assert_eq!(sent_states(&fx), vec![&MediaOut::empty()]);
        // Gọi lại lần hai cũng không phát trùng.
        let (_, fx2) = s.apply(MediaEvent::InitialSyncComplete, 200);
        assert!(sent_states(&fx2).is_empty());
    }

    #[test]
    fn art_switch_back_to_cached_url_cancels_inflight_and_ignores_stale_failure() {
        let s = MediaState::new();
        let (s, fx1) = s.apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.spotify".into(),
                props: player_props("A1", PlaybackStatus::Playing, Some("https://img/a.jpg")),
            },
            100,
        );
        let id_a = fx1
            .iter()
            .find_map(|e| match e {
                MediaEffect::FetchArt { id, .. } => Some(*id),
                _ => None,
            })
            .unwrap();
        let (s, _) = s.apply(
            MediaEvent::ArtLoaded {
                id: id_a,
                path: "/cache/a".into(),
            },
            150,
        );

        // Chuyển sang bài có ảnh B đang tải dở.
        let mut tb = player_props("B", PlaybackStatus::Playing, Some("https://img/b.jpg")).track;
        tb.trackid = Some("/track/B".into());
        let (s, fx_b) = s.apply(
            MediaEvent::PlayerPatched {
                bus_name: "org.mpris.MediaPlayer2.spotify".into(),
                patch: MprisPlayerPatch {
                    track: Some(tb),
                    ..Default::default()
                },
            },
            200,
        );
        let id_b = fx_b
            .iter()
            .find_map(|e| match e {
                MediaEffect::FetchArt { id, .. } => Some(*id),
                _ => None,
            })
            .unwrap();

        // Quay lại ảnh A đã cache trước khi B tải xong → huỷ B, tái dùng /cache/a, không FetchArt.
        let mut ta2 = player_props("A2", PlaybackStatus::Playing, Some("https://img/a.jpg")).track;
        ta2.trackid = Some("/track/A2".into());
        let (s, fx_back) = s.apply(
            MediaEvent::PlayerPatched {
                bus_name: "org.mpris.MediaPlayer2.spotify".into(),
                patch: MprisPlayerPatch {
                    track: Some(ta2),
                    ..Default::default()
                },
            },
            250,
        );
        assert!(fx_back.contains(&MediaEffect::CancelArt));
        assert!(!fx_back.iter().any(|e| matches!(e, MediaEffect::FetchArt { .. })));
        assert_eq!(s.snapshot().art_path.as_deref(), Some("/cache/a"));

        // Kết quả lỗi/thành công trễ của B không làm mất ảnh A.
        let (s, fx_stale_fail) = s.apply(MediaEvent::ArtFailed { id: id_b }, 300);
        assert!(fx_stale_fail.is_empty());
        assert_eq!(s.snapshot().art_path.as_deref(), Some("/cache/a"));

        // playerctld.instance_* đến khi đã có player chính vẫn bị bỏ qua hoàn toàn.
        let (s, fx_proxy) = s.apply(
            MediaEvent::PlayerAppeared {
                bus_name: "org.mpris.MediaPlayer2.playerctld.instance_42".into(),
                props: player_props("Proxy", PlaybackStatus::Playing, None),
            },
            350,
        );
        assert!(fx_proxy.is_empty());
        assert_eq!(s.primary_bus_name(), Some("org.mpris.MediaPlayer2.spotify"));
    }
}
