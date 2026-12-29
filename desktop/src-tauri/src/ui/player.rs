use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::*;
use wcmusic_core::Track;

use crate::lyrics::{self, LyricLine};
use crate::playback::{self, PlaybackSnapshot};
use crate::settings::PlaybackMode;
use crate::state::AppState;

/// 音频采样和 UI 收到快照是两个独立时刻。用前者外推进度，从后者开始
/// 平滑消化采样误差，调音量、加载封面等通知不影响时钟。
#[derive(Clone, Copy)]
struct LyricClock {
    sampled_at: Instant,
    received_at: Instant,
    correction_ms: i64,
}

impl LyricClock {
    fn position(self, position_ms: u64, now: Instant) -> u64 {
        let elapsed = now.saturating_duration_since(self.sampled_at).as_millis() as u64;
        let since_update = now.saturating_duration_since(self.received_at).as_millis() as u64;
        let remaining = 300_u64.saturating_sub(since_update) as i64;
        lyrics::extrapolate_position_ms(position_ms, true, elapsed)
            .saturating_add_signed(self.correction_ms * remaining / 300)
    }

    fn sample(
        previous: Option<Self>,
        old_ms: u64,
        new_ms: u64,
        sampled_at: Instant,
        received_at: Instant,
    ) -> Self {
        let mut clock = Self {
            sampled_at,
            received_at,
            correction_ms: 0,
        };
        if let Some(old) = previous {
            let expected = old.position(old_ms, received_at);
            let measured = clock.position(new_ms, received_at);
            if expected.abs_diff(measured) <= 90 {
                clock.correction_ms = (expected as i128 - measured as i128) as i64;
            }
        }
        clock
    }
}

pub(super) struct Player {
    lyric_clock: Option<LyricClock>,
    state: Arc<AppState>,
    queue: Arc<[Track]>,
    index: usize,
    request_id: u64,
    pub(super) lyrics_request_id: u64,
    completed: bool,
    last_volume: f32,
    pub(super) snapshot: PlaybackSnapshot,
    pub(super) lines: Vec<LyricLine>,
    pub(super) lyrics_error: Option<String>,
    pub(super) lyrics_loading: bool,
    pub(super) artwork: Option<Arc<PathBuf>>,
    artwork_task: Option<Task<()>>,
    lyrics_task: Option<Task<()>>,
    _poll: Task<()>,
}

impl Player {
    pub(super) fn new(state: Arc<AppState>, cx: &mut Context<Self>) -> Self {
        let snapshot = state.with_playback(|player| player.snapshot());
        let last_volume = state.settings().volume_before_mute;
        let poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                if this.update(cx, |this, cx| this.poll(cx)).is_err() {
                    break;
                }
            }
        });
        Self {
            lyric_clock: None,
            state,
            snapshot,
            queue: Arc::from([]),
            index: 0,
            request_id: 0,
            lyrics_request_id: 0,
            completed: false,
            last_volume,
            lines: Vec::new(),
            lyrics_error: None,
            lyrics_loading: false,
            artwork: None,
            artwork_task: None,
            lyrics_task: None,
            _poll: poll,
        }
    }

    pub(super) fn track(&self) -> Option<&Track> {
        self.queue.get(self.index)
    }

    pub(super) fn play(&mut self, queue: Arc<[Track]>, index: usize, cx: &mut Context<Self>) {
        let Some(track) = queue.get(index) else {
            return;
        };
        let settings = self.state.settings();
        let (scripts, aggregate_sources) = self
            .state
            .with_sources(|sources| sources.playback_sources(settings.aggregate_sources));
        let request = self.state.with_playback(|player| {
            player.play(
                track.clone(),
                settings.quality_index,
                settings.use_network_proxy,
                scripts.into(),
                aggregate_sources,
                settings.song_source_fallback,
            )
        });
        crate::diagnostics::record(&format!(
            "播放请求：平台 {:?}，音质档位 {}，聚合音源 {}",
            track.source, settings.quality_index, aggregate_sources
        ));
        match request {
            Ok(request_id) => {
                let new_track = self
                    .track()
                    .is_none_or(|current| current.source != track.source || current.id != track.id);
                self.request_id = request_id;
                self.completed = false;
                self.snapshot.request_id = request_id;
                self.snapshot.current = Some(track.clone());
                self.snapshot.loading = true;
                self.snapshot.finished = false;
                self.snapshot.playing = false;
                self.snapshot.position_ms = 0;
                self.lyric_clock = None;
                self.snapshot.error = None;
                self.queue = queue;
                self.index = index;
                if new_track {
                    self.load_track_media(settings.use_network_proxy, cx);
                }
            }
            Err(error) => {
                crate::diagnostics::record("播放请求失败");
                self.snapshot.error = Some(error);
            }
        }
        cx.notify();
    }

    pub(super) fn lyric_position_ms(&self, now: Instant) -> u64 {
        let position = self.snapshot.position_ms;
        self.lyric_clock
            .map_or(position, |clock| clock.position(position, now))
    }

    fn poll(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.state.with_playback(|player| player.snapshot());
        if snapshot.request_id != self.request_id || snapshot == self.snapshot {
            return;
        }
        if snapshot.error.is_some() && snapshot.error != self.snapshot.error {
            crate::diagnostics::record("播放器错误");
        } else if snapshot.playing != self.snapshot.playing {
            crate::diagnostics::record(if snapshot.playing {
                "正在播放"
            } else {
                "播放停止或暂停"
            });
        }
        let recovered_track = self
            .track()
            .and_then(|queued| {
                playback::recovered_playback_track(queued, snapshot.current.as_ref())
            })
            .cloned();
        let finished = snapshot.finished && snapshot.error.is_none() && !self.completed;
        if !snapshot.playing {
            self.lyric_clock = None;
        } else if snapshot.sampled_at != self.snapshot.sampled_at || self.lyric_clock.is_none() {
            let previous = if self.snapshot.seek_revision == snapshot.seek_revision {
                self.lyric_clock
            } else {
                None
            };
            self.lyric_clock = snapshot.sampled_at.map(|at| {
                LyricClock::sample(
                    previous,
                    self.snapshot.position_ms,
                    snapshot.position_ms,
                    at,
                    Instant::now(),
                )
            });
        }
        self.snapshot = snapshot;
        if let Some(track) = recovered_track {
            let mut queue = self.queue.to_vec();
            queue[self.index] = track;
            self.queue = queue.into();
            self.load_track_media(self.state.settings().use_network_proxy, cx);
        }
        if finished {
            self.completed = true;
            self.advance(false, true, cx);
        }
        cx.notify();
    }

    pub(super) fn advance(&mut self, previous: bool, automatic: bool, cx: &mut Context<Self>) {
        let mode = self.state.settings().playback_mode;
        if let Some(index) = queue_index(self.queue.len(), self.index, mode, previous, automatic) {
            self.play(self.queue.clone(), index, cx);
        }
    }

    pub(super) fn play_next(&mut self, track: Track, cx: &mut Context<Self>) {
        if self.track().is_none() {
            self.play(Arc::from([track]), 0, cx);
            return;
        }

        let mut queue = self.queue.to_vec();
        let next_index = self.index + 1;
        queue.insert(next_index, track);
        let queue: Arc<[Track]> = queue.into();
        if self.snapshot.finished || self.snapshot.error.is_some() {
            self.play(queue, next_index, cx);
        } else {
            self.queue = queue;
            cx.notify();
        }
    }

    pub(super) fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.track().is_none() || self.snapshot.loading {
            return;
        }
        if self.snapshot.finished || self.snapshot.error.is_some() {
            self.play(self.queue.clone(), self.index, cx);
        } else if let Err(error) = self.state.with_playback(|player| player.toggle()) {
            self.snapshot.error = Some(error);
            cx.notify();
        }
    }

    pub(super) fn seek(&mut self, position: u64, cx: &mut Context<Self>) {
        if self.snapshot.loading {
            return;
        }
        if let Some(track) = self.track() {
            let position = if track.duration_ms == 0 {
                position
            } else {
                position.min(track.duration_ms)
            };
            if let Err(error) = self.state.with_playback(|player| player.seek_ms(position)) {
                self.snapshot.error = Some(error);
                cx.notify();
            }
        }
    }

    pub(super) fn set_volume(&mut self, volume: f32, cx: &mut Context<Self>) {
        let volume = volume.clamp(0., 1.);
        if volume == self.snapshot.volume {
            return;
        }
        if volume == 0. {
            self.last_volume = self.snapshot.volume;
        }
        self.state.with_playback(|player| player.set_volume(volume));
        self.snapshot.volume = volume;
        cx.notify();
    }

    pub(super) fn mute(&mut self, cx: &mut Context<Self>) {
        self.set_volume(
            if self.snapshot.volume > 0. {
                0.
            } else {
                self.last_volume
            },
            cx,
        );
    }

    pub(super) fn set_spatial(&self, enabled: bool, strength: u32) {
        self.state
            .with_playback(|player| player.set_spatial(enabled, strength));
    }

    pub(super) fn load_track_media(&mut self, proxy: bool, cx: &mut Context<Self>) {
        self.artwork = None;
        if let Some(mut track) = self.track().cloned() {
            self.artwork_task = Some(cx.spawn(async move |this, cx| {
                let path = cx
                    .background_spawn(async move {
                        if let Ok(Some(path)) = playback::artwork_path(&track, proxy) {
                            return Some(path);
                        }
                        if track.source == wcmusic_core::TrackSource::WebDav {
                            return None;
                        }
                        track.artwork_uri = crate::online::track_artwork_uri(&track, proxy)
                            .ok()
                            .flatten();
                        playback::artwork_path(&track, proxy).ok().flatten()
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.artwork = path.map(Arc::new);
                    cx.notify();
                });
            }));
        } else {
            self.artwork_task = None;
        }
        self.load_lyrics(proxy, cx);
    }

    pub(super) fn load_lyrics(&mut self, proxy: bool, cx: &mut Context<Self>) {
        self.lyrics_request_id = self.lyrics_request_id.wrapping_add(1);
        let lyrics_request_id = self.lyrics_request_id;
        self.lines.clear();
        self.lyrics_error = None;
        self.lyrics_loading = false;
        self.lyrics_task = self.track().cloned().map(|track| {
            self.lyrics_loading = true;
            cx.spawn(async move |this, cx| {
                let result = cx
                    .background_spawn(async move { lyrics::fetch_lyrics(&track, proxy) })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if this.lyrics_request_id != lyrics_request_id {
                        return;
                    }
                    this.lyrics_loading = false;
                    match result {
                        Ok(lines) => this.lines = lines,
                        Err(error) => {
                            this.lyrics_error = Some(error);
                            crate::diagnostics::record("歌词加载失败");
                        }
                    };
                    cx.notify();
                });
            })
        });
        cx.notify();
    }
}

fn queue_index(
    len: usize,
    index: usize,
    mode: PlaybackMode,
    previous: bool,
    automatic: bool,
) -> Option<usize> {
    if index >= len {
        return None;
    }
    match mode {
        PlaybackMode::SingleLoop if automatic => Some(index),
        PlaybackMode::Shuffle if len == 1 => Some(0),
        PlaybackMode::Shuffle => {
            let pick = fastrand::usize(..len - 1);
            Some(if pick >= index { pick + 1 } else { pick })
        }
        PlaybackMode::ListLoop if previous => Some(index.checked_sub(1).unwrap_or(len - 1)),
        PlaybackMode::ListLoop => Some((index + 1) % len),
        _ if previous => index.checked_sub(1),
        _ => (index + 1 < len).then_some(index + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::{LyricClock, queue_index};
    use crate::settings::PlaybackMode;
    use std::time::{Duration, Instant};
    use wcmusic_core::{Track, TrackSource};

    #[test]
    fn lyric_clock_stays_smooth_with_delayed_polling_and_jitter() {
        let origin = Instant::now();
        let at = |ms| origin + Duration::from_millis(ms);
        let mut ms = 1000;
        let mut clock = LyricClock::sample(None, 0, ms, origin, origin);
        let mut previous = ms;
        let mut samples = [
            (150, 238, 1140),
            (300, 311, 1310),
            (450, 570, 1445),
            (600, 655, 1600),
        ]
        .into_iter()
        .peekable();
        for frame in 1..=50 {
            let elapsed = frame * 16;
            if let Some((sampled, _, value)) =
                samples.next_if(|(_, received, _)| *received <= elapsed)
            {
                clock = LyricClock::sample(Some(clock), ms, value, at(sampled), at(elapsed));
                ms = value;
            }
            let current = clock.position(ms, at(elapsed));
            assert!(
                (12..=20).contains(&(current - previous)),
                "frame {frame}: {previous} -> {current}"
            );
            previous = current;
        }
        assert_eq!(clock.position(ms, at(5000)), ms + 400);
    }

    #[test]
    fn lyric_clock_resets_for_seeks_and_discontinuities() {
        let now = Instant::now();
        let first = LyricClock::sample(None, 0, 5000, now, now);
        let jump = LyricClock::sample(Some(first), 5000, 100, now, now);
        assert_eq!(jump.position(100, now), 100);
        let seek = LyricClock::sample(None, 100, 80, now, now);
        assert_eq!(seek.position(80, now), 80);
    }

    fn kugou_track(id: &str, source_id: &str, title: &str, artist: &str) -> Track {
        let mut track = Track::local(id, title, "");
        track.source = TrackSource::Kg;
        track.source_id = Some(source_id.to_owned());
        track.artist = artist.to_owned();
        track
    }

    #[test]
    fn queue_respects_completion_and_transport_boundaries() {
        assert_eq!(queue_index(3, 2, PlaybackMode::Sequence, false, true), None);
        assert_eq!(
            queue_index(3, 2, PlaybackMode::ListLoop, false, true),
            Some(0)
        );
        assert_eq!(
            queue_index(3, 0, PlaybackMode::ListLoop, true, false),
            Some(2)
        );
        assert_eq!(
            queue_index(3, 1, PlaybackMode::SingleLoop, false, true),
            Some(1)
        );
        assert_eq!(
            queue_index(3, 1, PlaybackMode::SingleLoop, false, false),
            Some(2)
        );
        assert_eq!(
            queue_index(2, 0, PlaybackMode::Shuffle, false, true),
            Some(1)
        );
    }

    #[test]
    fn reloads_lyrics_after_legacy_kugou_id_is_recovered() {
        let queued = kugou_track("kg-184624900", "184624900", "IVORY TOWER", "SennaRin");
        let playing = kugou_track(
            "kg-73BFA06BB0D52FAC8F8FBCC40F10D854",
            "73BFA06BB0D52FAC8F8FBCC40F10D854",
            "IVORY TOWER",
            "SennaRin",
        );

        assert_eq!(
            crate::playback::recovered_playback_track(&queued, Some(&playing))
                .map(|track| track.id.as_str()),
            Some(playing.id.as_str())
        );
    }

    #[test]
    fn ignores_playback_tracks_that_do_not_match_the_queued_song() {
        let queued = kugou_track("kg-184624900", "184624900", "IVORY TOWER", "SennaRin");
        let different_song = kugou_track(
            "kg-73BFA06BB0D52FAC8F8FBCC40F10D854",
            "73BFA06BB0D52FAC8F8FBCC40F10D854",
            "Different song",
            "SennaRin",
        );

        assert!(
            crate::playback::recovered_playback_track(&queued, Some(&different_song)).is_none()
        );
    }
}
