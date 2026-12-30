//! 播放控制：解析整曲地址 → 优先边下边播、失败退回整曲下载 → rodio 出声。
//!
//! rodio 的输出流**不是 `Send`**（cpal 的流持有裸指针），所以播放器独占一个线程：
//! 命令通过 channel 发过去，进度与状态放在 `Arc<Mutex<Shared>>` 里供前端轮询。
//! 前端不直接碰播放器，只调命令 + 轮询 [`Playback::snapshot`]。

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use wcmusic_core::{OnlineSearchChannel, Track, TrackSource};

use crate::audio::{
    AudioPlayer, download_artwork, download_audio_with_proxy, open_streaming_source,
};
use crate::source;

/// 音频线程的轮询间隔：既用来取命令，也用来刷新进度。
const TICK: Duration = Duration::from_millis(150);

/// 播放状态快照（前端每几百毫秒拉一次）。
#[derive(PartialEq)]
pub struct PlaybackSnapshot {
    pub request_id: u64,
    pub playing: bool,
    /// 当前播放位置（毫秒）。
    pub position_ms: u64,
    pub sampled_at: Option<Instant>,
    pub seek_revision: u64,
    /// 是否已经播完（前端据此切下一首）。
    pub finished: bool,
    /// 正在解析地址 / 下载音频。
    pub loading: bool,
    pub current: Option<Track>,
    pub volume: f32,
    pub spatial: bool,
    pub spatial_strength: u32,
    /// 最近一次失败的原因，成功后清空。
    pub error: Option<String>,
}

/// 播放线程与前端共享的状态。
struct Shared {
    mix: crate::audio::multitrack::Control,
    last_successful_script: Option<usize>,
    request_id: u64,
    current: Option<Track>,
    volume: f32,
    spatial: bool,
    spatial_strength: u32,
    playing: bool,
    position_ms: u64,
    sampled_at: Option<Instant>,
    seek_revision: u64,
    finished: bool,
    loading: bool,
    error: Option<String>,
}

/// 发给播放线程的命令。
enum Command {
    Play {
        request_id: u64,
        track: Track,
        quality_index: usize,
        use_proxy: bool,
        /// 解析整曲地址用的音源脚本快照。
        scripts: Arc<[String]>,
        aggregate_sources: bool,
        song_source_fallback: bool,
    },
    Pause,
    Resume,
    Stop,
    Seek(u64),
    SetVolume(f32),
    SetSpatial(bool, u32),
    Shutdown,
}

/// 播放器句柄：音频设备只由工作线程持有。
pub struct Playback {
    tx: Sender<Command>,
    shared: Arc<Mutex<Shared>>,
    request_id: u64,
}

impl Playback {
    pub fn new(volume: f32, spatial: bool, spatial_strength: u32) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            mix: Default::default(),
            last_successful_script: None,
            request_id: 0,
            current: None,
            volume: volume.clamp(0.0, 1.0),
            spatial,
            spatial_strength: spatial_strength.min(100),
            playing: false,
            position_ms: 0,
            sampled_at: None,
            seek_revision: 0,
            finished: false,
            loading: false,
            error: None,
        }));
        let (tx, rx) = mpsc::channel();
        let thread_shared = shared.clone();
        std::thread::Builder::new()
            .name("wcmusic-audio".to_owned())
            .spawn(move || player_thread(rx, thread_shared))
            .expect("启动音频线程失败");
        Self {
            tx,
            shared,
            request_id: 0,
        }
    }

    fn send(&self, command: Command) -> Result<(), String> {
        self.tx
            .send(command)
            .map_err(|_| "音频线程已退出".to_owned())
    }

    /// 播放一首在线歌曲：地址解析与下载都在音频线程里做，这里立刻返回。
    pub fn play(
        &mut self,
        track: Track,
        quality_index: usize,
        use_proxy: bool,
        scripts: Arc<[String]>,
        aggregate_sources: bool,
        song_source_fallback: bool,
    ) -> Result<u64, String> {
        if !song_source_fallback
            && !matches!(track.source, TrackSource::Local | TrackSource::WebDav)
            && source::source_key(track.source).is_none()
        {
            return Err("该歌曲暂不支持整曲解析".to_owned());
        }
        if !song_source_fallback
            && !matches!(track.source, TrackSource::Local | TrackSource::WebDav)
            && track.source_id.is_none()
            && legacy_kugou_song_id(&track).is_none()
        {
            return Err("搜索结果缺少平台歌曲 ID".to_owned());
        }
        let request_id = self.request_id.wrapping_add(1);
        {
            let mut state = self
                .shared
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            // 先发布最新请求，正在聚合解析的旧请求可以据此尽快退出。
            state.request_id = request_id;
            state.current = Some(track.clone());
            state.loading = true;
            state.playing = false;
            state.finished = false;
            state.position_ms = 0;
            state.sampled_at = None;
            state.error = None;
        }
        self.send(Command::Play {
            request_id,
            track,
            quality_index: quality_index.min(source::QUALITIES.len() - 1),
            use_proxy,
            scripts,
            aggregate_sources,
            song_source_fallback,
        })?;
        self.request_id = request_id;
        Ok(request_id)
    }

    pub fn pause(&self) -> Result<(), String> {
        self.send(Command::Pause)
    }

    pub fn resume(&self) -> Result<(), String> {
        self.send(Command::Resume)
    }

    /// 播放 / 暂停切换，返回切换后是否在播放。
    pub fn toggle(&self) -> Result<bool, String> {
        let playing = self.snapshot().playing;
        if playing {
            self.pause()?;
        } else {
            self.resume()?;
        }
        Ok(!playing)
    }

    pub fn stop(&self) {
        set(&self.shared, |state| {
            state.current = None;
            state.loading = false;
        });
        let _ = self.send(Command::Stop);
    }

    pub fn seek_ms(&self, position_ms: u64) -> Result<(), String> {
        self.send(Command::Seek(position_ms))
    }

    pub fn set_volume(&self, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        if let Ok(mut shared) = self.shared.lock() {
            shared.volume = volume;
        }
        let _ = self.send(Command::SetVolume(volume));
    }

    pub fn set_mix(&self, mix: crate::audio::multitrack::Mix) {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .mix
            .set(mix);
    }

    pub fn set_spatial(&self, enabled: bool, strength: u32) {
        let strength = strength.min(100);
        if let Ok(mut shared) = self.shared.lock() {
            shared.spatial = enabled;
            shared.spatial_strength = strength;
        }
        let _ = self.send(Command::SetSpatial(enabled, strength));
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        let shared = self
            .shared
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        PlaybackSnapshot {
            request_id: shared.request_id,
            playing: shared.playing,
            position_ms: shared.position_ms,
            sampled_at: shared.sampled_at,
            seek_revision: shared.seek_revision,
            finished: shared.finished,
            loading: shared.loading,
            current: shared.current.clone(),
            volume: shared.volume,
            spatial: shared.spatial,
            spatial_strength: shared.spatial_strength,
            error: shared.error.clone(),
        }
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.stop();
        let _ = self.tx.send(Command::Shutdown);
    }
}

/// 播放线程主循环：取命令 + 每 `TICK` 刷新一次进度。
fn player_thread(rx: Receiver<Command>, shared: Arc<Mutex<Shared>>) {
    let mut player: Option<AudioPlayer> = None;
    loop {
        match rx.recv_timeout(TICK) {
            Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(command) => handle(command, &mut player, &shared),
            Err(RecvTimeoutError::Timeout) => {}
        }
        if let Some(active) = player.as_mut() {
            active.refresh_output();
        }
        refresh(&player, &shared);
    }
}

fn handle(command: Command, player: &mut Option<AudioPlayer>, shared: &Arc<Mutex<Shared>>) {
    match command {
        Command::Play {
            request_id,
            track,
            quality_index,
            use_proxy,
            scripts,
            aggregate_sources,
            song_source_fallback,
        } => {
            if !is_current_request(shared, request_id) {
                return;
            }
            if let Some(active) = player.as_mut() {
                active.stop();
            }
            start(
                track,
                quality_index,
                use_proxy,
                scripts,
                aggregate_sources,
                song_source_fallback,
                request_id,
                player,
                shared,
            );
        }
        Command::Pause => {
            if let Some(player) = player.as_ref() {
                let _ = player.pause();
            }
            set(shared, |state| state.playing = false);
        }
        Command::Resume => {
            // 已经播完的 sink 没有内容可 resume：保持暂停，由前端决定是否重播
            // （否则 `playing` 先被置 true，下一次 refresh 又因 finished 改回 false，看着像没反应）。
            match player.as_ref() {
                Some(active) if active.has_finished() => {}
                Some(active) => {
                    let _ = active.resume();
                    set(shared, |state| state.playing = true);
                }
                None => {}
            }
        }
        Command::Stop => {
            if let Some(player) = player.as_mut() {
                player.stop();
            }
            set(shared, |state| {
                if state.current.is_some() {
                    return;
                }
                state.playing = false;
                state.position_ms = 0;
                state.current = None;
                state.finished = false;
            });
        }
        Command::Seek(position_ms) => {
            if let Some(player) = player.as_mut() {
                match player.seek(Duration::from_millis(position_ms)) {
                    Ok(()) => set(shared, |state| {
                        state.sampled_at = None;
                        state.seek_revision = state.seek_revision.wrapping_add(1);
                    }),
                    Err(error) => set(shared, |state| state.error = Some(error)),
                }
            }
        }
        Command::SetVolume(volume) => {
            if let Some(player) = player.as_ref() {
                player.set_volume(volume);
            }
        }
        Command::SetSpatial(enabled, strength) => {
            if let Some(player) = player.as_ref() {
                player.set_spatial_strength(strength);
                player.set_spatial_audio_enabled(enabled);
            }
        }
        Command::Shutdown => {}
    }
}

/// 解析整曲地址并开始播放；失败时把原因写进共享状态，前端会显示出来。
fn start(
    track: Track,
    quality_index: usize,
    use_proxy: bool,
    scripts: Arc<[String]>,
    aggregate_sources: bool,
    song_source_fallback: bool,
    request_id: u64,
    player: &mut Option<AudioPlayer>,
    shared: &Arc<Mutex<Shared>>,
) {
    if !is_current_request(shared, request_id) {
        return;
    }

    if track.source == TrackSource::WebDav {
        let mut track = track;
        let result = crate::network::media(&track, "play")
            .and_then(|url| open_streaming_source(&url, false))
            .and_then(|stream| {
                if !is_current_request(shared, request_id) {
                    return Ok(());
                }
                if player.is_none() {
                    *player = Some(new_player(shared)?);
                }
                let active = player.as_mut().unwrap();
                let (volume, spatial, strength) = read_volume_and_spatial(shared);
                active.set_volume(volume);
                active.set_spatial_strength(strength);
                active.set_spatial_audio_enabled(spatial);
                if let Some(duration) = rodio::Source::total_duration(&stream) {
                    track.duration_ms = duration.as_millis() as u64;
                }
                active.play_stream(stream)
            });
        if is_current_request(shared, request_id) {
            if result.is_ok()
                && let Some(active) = player.as_ref()
            {
                finish_start(track, active, shared, request_id)
            } else {
                fail(
                    shared,
                    request_id,
                    "网络曲库播放失败，请检查连接、权限或音频格式",
                )
            }
        }
        return;
    }
    // 匹配到平台信息的本地曲目保留平台 source/source_id 以便加载歌词，
    // 但只要 uri 指向已存在的本地文件，播放仍然优先读取曲库副本。
    if track.source == TrackSource::Local || is_existing_local_file(&track.uri) {
        let path = local_track_path(&track.uri);
        let result = fs::metadata(&path)
            .map_err(|error| format!("读取本地音频失败：{error}"))
            .and_then(|metadata| {
                if !metadata.is_file() {
                    return Err("本地音频路径不是文件".to_owned());
                }
                if metadata.len() == 0 {
                    return Err("本地音频文件为空".to_owned());
                }
                fs::read(&path).map_err(|error| format!("读取本地音频失败：{error}"))
            })
            .and_then(|bytes| {
                if player.is_none() {
                    *player = Some(new_player(shared)?);
                }
                let active = player
                    .as_mut()
                    .ok_or_else(|| "音频播放器初始化失败".to_owned())?;
                let (volume, spatial, strength) = read_volume_and_spatial(shared);
                active.set_volume(volume);
                active.set_spatial_strength(strength);
                active.set_spatial_audio_enabled(spatial);
                active.play(bytes)
            });
        match result {
            Ok(()) => {
                if is_current_request(shared, request_id) {
                    if let Some(active) = player.as_ref() {
                        finish_start(track, active, shared, request_id);
                    } else {
                        fail(shared, request_id, "音频播放器初始化失败");
                    }
                } else if let Some(active) = player.as_mut() {
                    active.stop();
                }
            }
            Err(error) => {
                if let Some(active) = player.as_mut() {
                    active.stop();
                }
                fail(shared, request_id, &error);
            }
        }
        return;
    }

    let recovered_track = recover_legacy_kugou_track(track.clone(), use_proxy);
    if !is_current_request(shared, request_id) {
        return;
    }
    let track = match recovered_track {
        Ok(track) => track,
        Err(_) if song_source_fallback => track,
        Err(error) => {
            fail(shared, request_id, &error);
            return;
        }
    };
    let original = source::source_key(track.source)
        .zip(track.source_id.as_deref())
        .filter(|(_, id)| !id.trim().is_empty() && legacy_kugou_song_id(&track).is_none());
    let aggregate_original = aggregate_sources && original.is_some();
    let mut attempted_urls = Vec::new();
    let playback_error = if aggregate_original {
        "所有音源都无法解析这首歌".to_owned()
    } else if let Some((source_key, song_id)) = original {
        let Some(script) = scripts.first() else {
            fail(shared, request_id, "没有可用的音源脚本");
            return;
        };

        match source::resolve_url(
            script,
            source_key,
            song_id,
            source::QUALITIES[quality_index.min(source::QUALITIES.len() - 1)],
            use_proxy,
        ) {
            Ok(url) => {
                attempted_urls.push(url.clone());
                if !is_current_request(shared, request_id) {
                    return;
                }
                // 播放器按需创建：解析失败时无需占用设备。
                if player.is_none() {
                    match new_player(shared) {
                        Ok(created) => *player = Some(created),
                        Err(error) => {
                            fail(shared, request_id, &error);
                            return;
                        }
                    }
                }
                let Some(active) = player.as_mut() else {
                    fail(shared, request_id, "音频播放器初始化失败");
                    return;
                };
                let (volume, spatial, strength) = read_volume_and_spatial(shared);
                active.set_volume(volume);
                active.set_spatial_strength(strength);
                active.set_spatial_audio_enabled(spatial);
                match try_play_url(active, &url, use_proxy) {
                    Ok(()) => {
                        if !is_current_request(shared, request_id) {
                            active.stop();
                            return;
                        }
                        finish_start(track, active, shared, request_id);
                        return;
                    }
                    Err(error) => error,
                }
            }
            Err(error) => error,
        }
    } else {
        "原平台缺少可用的歌曲标识".to_owned()
    };
    if !is_current_request(shared, request_id) {
        return;
    }
    match resolve_with_fallback(
        &track,
        &scripts,
        quality_index,
        use_proxy,
        shared,
        request_id,
        player,
        attempted_urls,
        aggregate_original,
        song_source_fallback,
    ) {
        Ok(Some(recovered_track)) => {
            if !is_current_request(shared, request_id) {
                if let Some(active) = player.as_mut() {
                    active.stop();
                }
                return;
            }
            let Some(active) = player.as_ref() else {
                fail(shared, request_id, "音频播放器初始化失败");
                return;
            };
            finish_start(recovered_track, active, shared, request_id);
        }
        Ok(None) if song_source_fallback => fail(
            shared,
            request_id,
            &format!("{playback_error}；歌曲换源未找到可播放版本"),
        ),
        Ok(None) => fail(shared, request_id, &playback_error),
        Err(ResolveFailure::Cancelled) => {}
        Err(ResolveFailure::Message(error)) => fail(shared, request_id, &error),
    }
}

/// 旧版洛雪备份把酷狗 `songId` 保存成了播放 ID，而音源脚本需要酷狗 hash。
/// 旧设置在运行新版后仍会保留这个数字，因此播放时按准确曲名与歌手补查 hash。
fn recover_legacy_kugou_track(track: Track, use_proxy: bool) -> Result<Track, String> {
    if legacy_kugou_song_id(&track).is_none() {
        return Ok(track);
    }

    let query = format!("{} {}", track.title, track.artist);
    let candidates = crate::online::search(&query, OnlineSearchChannel::Kugou, 30, use_proxy)
        .map_err(|error| format!("无法修复旧版洛雪酷狗歌曲 ID：{error}"))?;
    let Some(candidate) = select_kugou_match(&track, &candidates) else {
        return Err(format!(
            "无法在酷狗中匹配“{} - {}”的播放标识，请重新导入洛雪备份后再试",
            track.artist, track.title
        ));
    };
    let Some(source_id) = candidate.source_id.clone() else {
        return Err("酷狗搜索结果缺少可播放的歌曲 hash".to_owned());
    };

    let mut recovered = track;
    recovered.id = candidate.id.clone();
    recovered.source_id = Some(source_id);
    Ok(recovered)
}

pub(crate) fn legacy_kugou_song_id(track: &Track) -> Option<&str> {
    if track.source != TrackSource::Kg {
        return None;
    }
    let id = track
        .source_id
        .as_deref()
        .filter(|id| !id.trim().is_empty())
        .or_else(|| track.id.strip_prefix("kg-"))?
        .trim();
    let id = id.strip_prefix("kg-").unwrap_or(id);
    (id.len() <= 12 && !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())).then_some(id)
}

pub(crate) fn recovered_playback_track<'a>(
    queued: &Track,
    playing: Option<&'a Track>,
) -> Option<&'a Track> {
    let playing = playing?;
    if (playing.source == queued.source && playing.id == queued.id)
        || playing
            .source_id
            .as_deref()
            .is_none_or(|id| id.trim().is_empty())
        || normalized_match_text(&queued.title) != normalized_match_text(&playing.title)
        || !artists_match(&queued.artist, &playing.artist)
    {
        return None;
    }
    Some(playing)
}

fn select_kugou_match<'a>(track: &Track, candidates: &'a [Track]) -> Option<&'a Track> {
    let title = normalized_match_text(&track.title);
    let artist = normalized_match_text(&track.artist);
    if title.is_empty() || artist.is_empty() {
        return None;
    }

    let matching: Vec<_> = candidates
        .iter()
        .filter(|candidate| {
            candidate.source == TrackSource::Kg
                && normalized_match_text(&candidate.title) == title
                && normalized_match_text(&candidate.artist) == artist
                && candidate.source_id.is_some()
        })
        .collect();
    if matching.len() == 1 {
        return matching.first().copied();
    }

    let album = normalized_match_text(&track.album);
    if album.is_empty() {
        return None;
    }
    let album_matches: Vec<_> = matching
        .into_iter()
        .filter(|candidate| normalized_match_text(&candidate.album) == album)
        .collect();
    (album_matches.len() == 1)
        .then(|| album_matches.first().copied())
        .flatten()
}

fn normalized_match_text(value: &str) -> String {
    value
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|character| character.is_alphanumeric())
        .collect()
}

fn start_search(track: &Track, race: &Resolution, tx: Sender<PlaybackResult>, aggregate: bool) {
    // 用主唱缩短多人合作曲的检索词，匹配时仍校验全部歌手。
    let artist = track.artist.split('、').next().unwrap_or_default();
    let query = format!("{} {}", track.title, artist);
    for channel in ordered_search_channels(track.source) {
        let tx = tx.clone();
        let race = race.clone();
        let track = track.clone();
        let query = query.clone();
        thread::spawn(move || {
            if !race.pending() {
                return;
            }
            let Ok(tracks) = crate::online::search(&query, channel, 30, race.use_proxy) else {
                return;
            };
            let Some(candidate) = select_recovery_match(&track, &tracks) else {
                return;
            };
            // 仅单音源模式还需要尝试原 ID 的其他音质。
            if aggregate
                && candidate.source == track.source
                && candidate.source_id == track.source_id
            {
                return;
            }
            if race.pending() {
                race.launch(candidate, tx, 3);
            }
        });
    }
}

fn ordered_search_channels(source: TrackSource) -> Vec<OnlineSearchChannel> {
    let preferred = match source {
        TrackSource::Kw => Some(OnlineSearchChannel::Kuwo),
        TrackSource::Kg => Some(OnlineSearchChannel::Kugou),
        TrackSource::Tx => Some(OnlineSearchChannel::QqMusic),
        TrackSource::Wy => Some(OnlineSearchChannel::Netease),
        _ => None,
    };
    let mut channels = Vec::with_capacity(OnlineSearchChannel::ALL.len());
    if let Some(preferred) = preferred {
        channels.push(preferred);
    }
    channels.extend(
        OnlineSearchChannel::ALL
            .into_iter()
            .filter(|channel| Some(*channel) != preferred),
    );
    channels
}

fn select_recovery_match<'a>(track: &Track, candidates: &'a [Track]) -> Option<&'a Track> {
    let title = normalized_match_text(&track.title);
    if title.is_empty() {
        return None;
    }
    let mut matching: Vec<_> = candidates
        .iter()
        .filter(|candidate| {
            candidate.source != TrackSource::Local
                && normalized_match_text(&candidate.title) == title
                && artists_match(&track.artist, &candidate.artist)
                && candidate
                    .source_id
                    .as_deref()
                    .is_some_and(|id| !id.trim().is_empty())
                && legacy_kugou_song_id(candidate).is_none()
        })
        .collect();
    if matching.len() == 1 {
        return matching.first().copied();
    }

    let album = normalized_match_text(&track.album);
    if !album.is_empty() {
        let album_matches: Vec<_> = matching
            .iter()
            .copied()
            .filter(|candidate| normalized_match_text(&candidate.album) == album)
            .collect();
        if album_matches.len() == 1 {
            return album_matches.first().copied();
        }
        if !album_matches.is_empty() {
            matching = album_matches;
        }
    }

    if track.duration_ms > 0 {
        let duration_matches: Vec<_> = matching
            .iter()
            .copied()
            .filter(|candidate| {
                candidate.duration_ms > 0
                    && candidate.duration_ms.abs_diff(track.duration_ms) <= 2_000
            })
            .collect();
        if duration_matches.len() == 1 {
            return duration_matches.first().copied();
        }
    }
    None
}

fn artists_match(left: &str, right: &str) -> bool {
    let normalize = |value: &str| {
        value
            .split(|character: char| {
                matches!(
                    character,
                    '、' | ',' | '，' | '/' | '&' | '＆' | '|' | ';' | '；'
                )
            })
            .map(normalized_match_text)
            .filter(|artist| !artist.is_empty())
            .collect::<std::collections::BTreeSet<_>>()
    };
    let left_artists = normalize(left);
    let right_artists = normalize(right);
    !left_artists.is_empty() && left_artists == right_artists
}

/// 尝试一个聚合地址，并把可重试的错误记下来。
fn try_aggregate_candidate(
    url: &str,
    mut is_current: impl FnMut() -> bool,
    mut try_play: impl FnMut(&str) -> Result<(), String>,
    last_error: &mut Option<String>,
) -> Result<bool, ResolveFailure> {
    if !is_current() {
        return Err(ResolveFailure::Cancelled);
    }

    match try_play(url) {
        Ok(()) if is_current() => Ok(true),
        Ok(()) => Err(ResolveFailure::Cancelled),
        Err(_) if !is_current() => Err(ResolveFailure::Cancelled),
        Err(error) => {
            *last_error = Some(error);
            Ok(false)
        }
    }
}

/// 优先边下边播，流式解码失败时退回整曲下载。
fn try_play_url(active: &mut AudioPlayer, url: &str, use_proxy: bool) -> Result<(), String> {
    // rodio 的 FLAC 解码器需要在初始化时回读文件尾部获取流信息。
    // `AudioStream` 是单向增长的网络缓冲，这个 seek 会让流式初始化一直等待，
    // 导致酷狗返回 FLAC 时播放请求长时间卡在 loading。FLAC 直接整曲下载后再解码，
    // 仍保留 MP3 等格式的边下边播体验。
    let result = if is_flac_url(url) {
        download_audio_with_proxy(url, use_proxy).and_then(|bytes| {
            active
                .play(bytes)
                .map_err(|error| format!("整曲播放失败：{error}"))
        })
    } else {
        match open_streaming_source(url, use_proxy).and_then(|stream| active.play_stream(stream)) {
            Ok(()) => Ok(()),
            Err(stream_error) => match download_audio_with_proxy(url, use_proxy) {
                Ok(bytes) => active.play(bytes).map_err(|download_error| {
                    format!("流式播放失败：{stream_error}；整曲播放失败：{download_error}")
                }),
                Err(download_error) => Err(format!(
                    "流式播放失败：{stream_error}；整曲下载失败：{download_error}"
                )),
            },
        }
    };
    if result.is_err() {
        // 解码初始化失败后，流式下载线程不会再被 sink 所有权清理。
        active.stop();
    }
    result
}

fn is_flac_url(url: &str) -> bool {
    url.split(['?', '#'])
        .next()
        .is_some_and(|path| path.to_ascii_lowercase().ends_with(".flac"))
}

fn finish_start(track: Track, active: &AudioPlayer, shared: &Arc<Mutex<Shared>>, request_id: u64) {
    let (volume, spatial, strength) = read_volume_and_spatial(shared);
    active.set_volume(volume);
    active.set_spatial_strength(strength);
    active.set_spatial_audio_enabled(spatial);
    set(shared, |state| {
        if state.request_id != request_id || state.current.is_none() {
            return;
        }
        state.current = Some(track);
        state.loading = false;
        state.playing = true;
        state.error = None;
    });
}

/// 将本地歌曲的普通路径或 `file://` URI 统一转换为当前平台的路径。
/// 洛雪备份可能保存带空格、中文和百分号编码的 URI，直接交给文件系统会导致
/// 某些歌曲读取失败，播放器也可能在底层解码进程退出时一并关闭。
fn local_track_path(value: &str) -> PathBuf {
    let raw = value.strip_prefix("file://").unwrap_or(value);
    let raw = if cfg!(windows) {
        raw.strip_prefix('/').unwrap_or(raw).replace('/', "\\")
    } else {
        raw.to_owned()
    };
    PathBuf::from(percent_decode_path(&raw))
}

fn is_existing_local_file(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("data:")
    {
        return false;
    }
    fs::metadata(local_track_path(trimmed)).is_ok_and(|metadata| metadata.is_file())
}

fn percent_decode_path(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = hex_digit(bytes[index + 1]);
            let low = hex_digit(bytes[index + 2]);
            if let (Some(high), Some(low)) = (high, low) {
                decoded.push(high * 16 + low);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn hex_digit(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

#[derive(Debug)]
enum ResolveFailure {
    Cancelled,
    Message(String),
}

type PlaybackResult = Result<(Track, crate::audio::adaptive::AdaptiveSource), String>;

#[derive(Clone)]
struct Resolution {
    scripts: Arc<[String]>,
    max_quality: usize,
    use_proxy: bool,
    shared: Arc<Mutex<Shared>>,
    request_id: u64,
    seen: Arc<Mutex<Vec<String>>>,
    winner: Arc<Mutex<Option<(String, Arc<crate::audio::adaptive::Upgrades>)>>>,
}

impl Resolution {
    fn pending(&self) -> bool {
        is_current_request(&self.shared, self.request_id)
            && self
                .winner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_none()
    }

    fn launch(&self, track: &Track, tx: Sender<PlaybackResult>, worker_limit: usize) {
        use crate::audio::adaptive::AdaptiveSource;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let Some(source_key) = source::source_key(track.source) else {
            return;
        };
        let Self {
            scripts,
            max_quality,
            use_proxy,
            shared,
            request_id,
            seen,
            winner,
        } = self.clone();
        let job = Arc::new(AtomicUsize::new(0));
        let levels = max_quality + 1;
        let total = scripts.len() * levels;
        let preferred = shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_successful_script
            .filter(|&i| i < scripts.len());
        let started = std::time::Instant::now();
        for _ in 0..total.min(worker_limit) {
            let scripts = scripts.clone();
            let shared = shared.clone();
            let track = track.clone();
            let Some(song_id) = track.source_id.clone() else {
                return;
            };
            let tx = tx.clone();
            let seen = seen.clone();
            let job = job.clone();
            let winner = winner.clone();
            thread::spawn(move || {
                let current = || is_current_request(&shared, request_id);
                while current() {
                    let index = job.fetch_add(1, Ordering::Relaxed);
                    if index >= total {
                        break;
                    }
                    // 优先覆盖不同音源，并让首批任务同时包含高低音质。
                    let script_index = (index + preferred.unwrap_or(0)) % scripts.len();
                    let quality = max_quality - (script_index + index / scripts.len()) % levels;
                    let useful = || {
                        let slot = winner.lock().unwrap_or_else(|e| e.into_inner());
                        slot.as_ref()
                            .is_none_or(|(id, updates)| *id == track.id && updates.wants(quality))
                    };
                    // 连续切歌时给上次成功的脚本短暂优先权，避免慢接口不断堆积。
                    if preferred.is_some_and(|i| i != script_index) {
                        while started.elapsed() < Duration::from_secs(2) && current() && useful() {
                            thread::sleep(TICK);
                        }
                    }
                    if !current() || !useful() {
                        continue;
                    }
                    let Ok(url) = source::resolve_url(
                        &scripts[script_index],
                        source_key,
                        &song_id,
                        source::QUALITIES[quality],
                        use_proxy,
                    ) else {
                        continue;
                    };
                    if !current() || !useful() {
                        continue;
                    }
                    {
                        let mut urls = seen.lock().unwrap_or_else(|e| e.into_inner());
                        if urls.contains(&url) {
                            continue;
                        }
                        urls.push(url.clone());
                    }
                    let mut error = None;
                    let result = try_aggregate_candidate(
                        &url,
                        current,
                        |url| {
                            let candidate = prepare_candidate(url, quality, use_proxy, || {
                                current() && useful()
                            })?;
                            if !current() {
                                return Ok(());
                            }
                            let mut slot = winner.lock().unwrap_or_else(|e| e.into_inner());
                            if let Some((id, updates)) = slot.clone() {
                                if id != track.id {
                                    return Ok(());
                                }
                                drop(slot);
                                updates.offer(candidate);
                            } else {
                                let source =
                                    AdaptiveSource::new(candidate).ok_or("音频首帧无效")?;
                                *slot = Some((track.id.clone(), source.updates()));
                                set(&shared, |state| {
                                    if state.request_id == request_id {
                                        state.last_successful_script = Some(script_index);
                                    }
                                });
                                let _ = tx.send(Ok((track.clone(), source)));
                            }
                            Ok(())
                        },
                        &mut error,
                    );
                    if result.is_err() {
                        break;
                    }
                    if let Some(message) = error {
                        let _ = tx.send(Err(message));
                    }
                }
            });
        }
    }
}

fn resolve_with_fallback(
    track: &Track,
    scripts: &Arc<[String]>,
    quality_index: usize,
    use_proxy: bool,
    shared: &Arc<Mutex<Shared>>,
    request_id: u64,
    player: &mut Option<AudioPlayer>,
    attempted_urls: Vec<String>,
    aggregate: bool,
    song_source_fallback: bool,
) -> Result<Option<Track>, ResolveFailure> {
    if scripts.is_empty() {
        return Err(ResolveFailure::Message("没有可用的音源脚本".to_owned()));
    }
    let race = Resolution {
        scripts: scripts.clone(),
        max_quality: quality_index.min(source::QUALITIES.len() - 1),
        use_proxy,
        shared: shared.clone(),
        request_id,
        seen: Arc::new(Mutex::new(attempted_urls)),
        winner: Arc::new(Mutex::new(None)),
    };
    let (tx, rx) = mpsc::channel();
    if aggregate {
        race.launch(track, tx.clone(), scripts.len().clamp(3, 12));
    }
    // 原平台先行。遇到慢脚本时让匹配曲目参与竞速，原平台仍可胜出。
    let start = std::time::Instant::now();
    let mut search_tx = song_source_fallback.then_some(tx);
    let mut last_error = None;
    loop {
        if !is_current_request(shared, request_id) {
            return Err(ResolveFailure::Cancelled);
        }
        if (!aggregate || start.elapsed() >= Duration::from_secs(2))
            && let Some(tx) = search_tx.take()
        {
            if race.pending() {
                start_search(track, &race, tx, aggregate);
            }
        }
        match rx.recv_timeout(TICK) {
            Ok(Ok((chosen, source))) => {
                if player.is_none() {
                    *player = Some(new_player(shared).map_err(ResolveFailure::Message)?);
                }
                let active = player
                    .as_mut()
                    .ok_or_else(|| ResolveFailure::Message("音频播放器初始化失败".into()))?;
                if !is_current_request(shared, request_id) {
                    return Err(ResolveFailure::Cancelled);
                }
                let (volume, spatial, strength) = read_volume_and_spatial(shared);
                active.set_volume(volume);
                active.set_spatial_strength(strength);
                active.set_spatial_audio_enabled(spatial);
                active.play_adaptive(source);
                return Ok(Some(chosen));
            }
            Ok(Err(error)) => last_error = Some(error),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    match last_error {
        Some(error) if song_source_fallback => Err(ResolveFailure::Message(format!(
            "原平台与备用平台均无法播放：{error}"
        ))),
        Some(error) => Err(ResolveFailure::Message(error)),
        None => Ok(None),
    }
}

fn prepare_candidate(
    url: &str,
    quality: usize,
    use_proxy: bool,
    wanted: impl Fn() -> bool,
) -> Result<crate::audio::adaptive::Candidate, String> {
    use crate::audio::adaptive::Candidate;
    if !is_flac_url(url)
        && let Ok(stream) = open_streaming_source(url, use_proxy)
    {
        let mut candidate = Candidate::streaming(stream, quality);
        candidate.validate()?;
        return Ok(candidate);
    }
    if !wanted() {
        return Err("已取消音频下载".into());
    }
    let bytes = crate::audio::download_while(url, use_proxy, wanted)?;
    let mut candidate = Candidate::memory(bytes, quality)?;
    candidate.validate()?;
    Ok(candidate)
}

fn is_current_request(shared: &Arc<Mutex<Shared>>, request_id: u64) -> bool {
    let state = shared.lock().unwrap_or_else(|error| error.into_inner());
    state.request_id == request_id && state.current.is_some()
}

fn fail(shared: &Arc<Mutex<Shared>>, request_id: u64, message: &str) {
    set(shared, |state| {
        if state.request_id != request_id || state.current.is_none() {
            return;
        }
        state.loading = false;
        state.playing = false;
        state.finished = false;
        state.error = Some(message.to_owned());
    });
}

fn new_player(shared: &Arc<Mutex<Shared>>) -> Result<AudioPlayer, String> {
    let mut player = AudioPlayer::new()?;
    player.set_mix(shared.lock().unwrap_or_else(|e| e.into_inner()).mix.clone());
    Ok(player)
}

fn read_volume_and_spatial(shared: &Arc<Mutex<Shared>>) -> (f32, bool, u32) {
    let state = shared.lock().unwrap_or_else(|error| error.into_inner());
    (state.volume, state.spatial, state.spatial_strength)
}

fn set(shared: &Arc<Mutex<Shared>>, update: impl FnOnce(&mut Shared)) {
    let mut state = shared.lock().unwrap_or_else(|error| error.into_inner());
    update(&mut state);
}

/// 每 `TICK` 把播放器的进度同步进共享状态。
fn refresh(player: &Option<AudioPlayer>, shared: &Arc<Mutex<Shared>>) {
    let Some(player) = player.as_ref() else {
        return;
    };
    let position_ms = player.position().unwrap_or_default().as_millis() as u64;
    let sampled_at = Instant::now();
    let finished = player.has_finished();
    let quality = player.aggregate_quality();
    set(shared, |state| {
        if state.loading || state.current.is_none() || (!state.playing && state.error.is_some()) {
            return;
        }
        if !state.playing || finished {
            state.sampled_at = None;
        } else if position_ms != state.position_ms || state.sampled_at.is_none() {
            state.sampled_at = Some(sampled_at);
        }
        state.position_ms = position_ms;
        if let (Some(index), Some(track)) = (quality, state.current.as_mut()) {
            let label = source::QUALITIES[index];
            if track.quality.as_deref() != Some(label) {
                track.quality = Some(label.to_owned());
            }
        }
        state.finished = finished;
        if finished {
            state.playing = false;
        }
    });
}

/// 下载并缓存封面；直接返回本地路径，避免为原生 UI 编码 data URL。
pub fn artwork_path(track: &Track, use_proxy: bool) -> Result<Option<std::path::PathBuf>, String> {
    let Some(uri) = track.artwork_uri.as_deref() else {
        return Ok(None);
    };
    if track.source == TrackSource::WebDav && std::path::Path::new(uri).is_file() {
        return Ok(Some(uri.into()));
    }
    let cache_id = format!("{:?}-{}", track.source, track.id);
    download_artwork(uri, &cache_id, use_proxy).map(|path| Some(path.into()))
}

/// 下载并缓存歌单、榜单等非曲目封面。
pub fn artwork_path_for_uri(
    uri: &str,
    cache_id: &str,
    use_proxy: bool,
) -> Result<std::path::PathBuf, String> {
    download_artwork(uri, cache_id, use_proxy).map(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kugou_track(id: &str, title: &str, artist: &str, album: &str) -> Track {
        let mut track = Track::local(id, title, "");
        track.artist = artist.to_owned();
        track.album = album.to_owned();
        track.source = TrackSource::Kg;
        track.source_id = Some(id.strip_prefix("kg-").unwrap_or(id).to_owned());
        track
    }

    fn recovery_track(
        source: TrackSource,
        source_id: &str,
        title: &str,
        artist: &str,
        album: &str,
        duration_ms: u64,
    ) -> Track {
        let mut track = Track::local("track-id", title, "");
        track.source = source;
        track.source_id = Some(source_id.to_owned());
        track.artist = artist.to_owned();
        track.album = album.to_owned();
        track.duration_ms = duration_ms;
        track
    }

    #[test]
    fn detects_legacy_numeric_kugou_ids_but_keeps_hashes() {
        let legacy = kugou_track("kg-184624900", "IVORY TOWER", "SennaRin", "龙族");
        let hash = kugou_track(
            "kg-73BFA06BB0D52FAC8F8FBCC40F10D854",
            "IVORY TOWER",
            "SennaRin",
            "龙族",
        );

        assert_eq!(legacy_kugou_song_id(&legacy), Some("184624900"));
        assert_eq!(legacy_kugou_song_id(&hash), None);
    }

    #[test]
    fn selects_legacy_kugou_recovery_by_title_artist_and_album() {
        let imported = kugou_track(
            "184624900",
            "IVORY TOWER (feat. SennaRin)",
            "澤野弘之、SennaRin",
            "龙族 动画OST",
        );
        let wrong_album = kugou_track(
            "wrong-album",
            "IVORY TOWER (feat. SennaRin)",
            "澤野弘之、SennaRin",
            "Single",
        );
        let correct = kugou_track(
            "73BFA06BB0D52FAC8F8FBCC40F10D854",
            "IVORY TOWER (feat. SennaRin)",
            "澤野弘之、SennaRin",
            "龙族 动画OST",
        );

        let candidates = [wrong_album, correct.clone()];
        let match_track = select_kugou_match(&imported, &candidates);

        assert_eq!(
            match_track.map(|track| track.id.as_str()),
            Some(correct.id.as_str())
        );
    }

    #[test]
    fn refuses_ambiguous_kugou_matches_without_an_album_match() {
        let imported = kugou_track("184624900", "示例歌", "示例歌手", "未知专辑");
        let candidates = [
            kugou_track("hash-1", "示例歌", "示例歌手", "专辑 A"),
            kugou_track("hash-2", "示例歌", "示例歌手", "专辑 B"),
        ];

        assert!(select_kugou_match(&imported, &candidates).is_none());
    }

    #[test]
    fn finds_cross_platform_match_with_reordered_artist_names() {
        let imported = recovery_track(
            TrackSource::Wy,
            "3454385502",
            "把回忆拼好给你",
            "苏也莉、霓虹兔",
            "把回忆拼好给你",
            231_000,
        );
        let candidate = recovery_track(
            TrackSource::Tx,
            "tx-mid-123",
            "把回忆拼好给你",
            "霓虹兔, 苏也莉",
            "把回忆拼好给你",
            231_000,
        );

        assert_eq!(
            select_recovery_match(&imported, std::slice::from_ref(&candidate))
                .map(|track| track.source_id.as_deref()),
            Some(Some("tx-mid-123"))
        );
    }

    #[test]
    fn cross_platform_match_uses_album_to_resolve_duplicate_titles() {
        let imported = recovery_track(
            TrackSource::Wy,
            "3454385502",
            "把回忆拼好给你",
            "苏也莉、霓虹兔",
            "把回忆拼好给你",
            231_000,
        );
        let wrong_album = recovery_track(
            TrackSource::Kw,
            "wrong",
            "把回忆拼好给你",
            "苏也莉、霓虹兔",
            "精选集",
            231_000,
        );
        let correct_album = recovery_track(
            TrackSource::Tx,
            "correct",
            "把回忆拼好给你",
            "苏也莉、霓虹兔",
            "把回忆拼好给你",
            231_000,
        );

        let candidates = [wrong_album, correct_album.clone()];
        assert_eq!(
            select_recovery_match(&imported, &candidates).map(|track| track.source_id.as_deref()),
            Some(Some("correct"))
        );
    }

    #[test]
    fn refuses_ambiguous_cross_platform_matches() {
        let imported = recovery_track(
            TrackSource::Wy,
            "3454385502",
            "把回忆拼好给你",
            "苏也莉、霓虹兔",
            "",
            0,
        );
        let candidates = [
            recovery_track(
                TrackSource::Kw,
                "candidate-1",
                "把回忆拼好给你",
                "苏也莉、霓虹兔",
                "专辑 A",
                0,
            ),
            recovery_track(
                TrackSource::Tx,
                "candidate-2",
                "把回忆拼好给你",
                "苏也莉、霓虹兔",
                "专辑 B",
                0,
            ),
        ];

        assert!(select_recovery_match(&imported, &candidates).is_none());
    }

    #[test]
    fn searches_original_platform_before_other_channels() {
        assert_eq!(
            ordered_search_channels(TrackSource::Wy),
            [
                OnlineSearchChannel::Netease,
                OnlineSearchChannel::Kuwo,
                OnlineSearchChannel::Kugou,
                OnlineSearchChannel::QqMusic,
            ]
        );
    }

    #[test]
    fn aggregate_playback_retries_other_urls_at_the_same_quality() {
        let urls = vec![
            "https://broken.example/audio".to_owned(),
            "https://working.example/audio".to_owned(),
        ];
        let mut attempts = Vec::new();
        let mut last_error = None;
        let mut played = false;
        for url in &urls {
            let result = try_aggregate_candidate(
                url,
                || true,
                |url| {
                    attempts.push(url.to_owned());
                    if url.contains("working") {
                        Ok(())
                    } else {
                        Err("解析地址不可播放".to_owned())
                    }
                },
                &mut last_error,
            );
            played = result.expect("播放请求仍有效");
            if played {
                break;
            }
        }

        assert!(played);
        assert_eq!(attempts, urls);
    }

    #[test]
    fn aggregate_playback_returns_the_last_candidate_error() {
        let urls = vec![
            "https://first.example/audio".to_owned(),
            "https://last.example/audio".to_owned(),
        ];
        let mut attempts = Vec::new();
        let mut last_error = None;

        for url in &urls {
            let played = try_aggregate_candidate(
                url,
                || true,
                |url| {
                    attempts.push(url.to_owned());
                    Err(format!("{url} 不可播放"))
                },
                &mut last_error,
            )
            .expect("播放请求仍有效");
            assert!(!played);
        }

        assert_eq!(
            last_error.as_deref(),
            Some("https://last.example/audio 不可播放")
        );
        assert_eq!(attempts, urls);
    }

    #[test]
    fn detects_flac_urls_for_non_streaming_decode() {
        assert!(is_flac_url("https://cdn.example/song.FLAC"));
        assert!(is_flac_url("https://cdn.example/song.flac?token=1"));
        assert!(!is_flac_url("https://cdn.example/song.mp3"));
    }
}
