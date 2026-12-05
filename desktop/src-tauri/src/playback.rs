//! 播放控制：解析整曲地址 → 优先边下边播、失败退回整曲下载 → rodio 出声。
//!
//! rodio 的输出流**不是 `Send`**（cpal 的流持有裸指针），所以播放器独占一个线程：
//! 命令通过 channel 发过去，进度与状态放在 `Arc<Mutex<Shared>>` 里供前端轮询。
//! 前端不直接碰播放器，只调命令 + 轮询 [`Playback::snapshot`]。

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use wcmusic_core::{Track, TrackSource};

use crate::audio::{
    AudioPlayer, download_artwork, download_audio_with_proxy, open_streaming_source,
};
use crate::source;

/// 音频线程的轮询间隔：既用来取命令，也用来刷新进度。
const TICK: Duration = Duration::from_millis(100);

/// 播放状态快照（前端每几百毫秒拉一次）。
#[derive(PartialEq)]
pub struct PlaybackSnapshot {
    pub request_id: u64,
    pub playing: bool,
    /// 当前播放位置（毫秒）。
    pub position_ms: u64,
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
    request_id: u64,
    current: Option<Track>,
    volume: f32,
    spatial: bool,
    spatial_strength: u32,
    playing: bool,
    position_ms: u64,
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
            request_id: 0,
            current: None,
            volume: volume.clamp(0.0, 1.0),
            spatial,
            spatial_strength: spatial_strength.min(100),
            playing: false,
            position_ms: 0,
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
    ) -> Result<u64, String> {
        if track.source == TrackSource::Local {
            return Err("本地歌曲文件不可用".to_owned());
        }
        if source::source_key(track.source).is_none() {
            return Err("该歌曲暂不支持整曲解析".to_owned());
        }
        if track.source_id.is_none() {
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
            state.error = None;
        }
        self.send(Command::Play {
            request_id,
            track,
            quality_index: quality_index.min(source::QUALITIES.len() - 1),
            use_proxy,
            scripts,
            aggregate_sources,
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
        } => {
            if let Some(active) = player.as_mut() {
                active.stop();
            }
            set(shared, |state| {
                state.request_id = request_id;
                state.current = Some(track.clone());
            });
            start(
                track,
                quality_index,
                use_proxy,
                scripts,
                aggregate_sources,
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
                state.playing = false;
                state.position_ms = 0;
                state.current = None;
                state.finished = false;
            });
        }
        Command::Seek(position_ms) => {
            if let Some(player) = player.as_mut()
                && let Err(error) = player.seek(Duration::from_millis(position_ms))
            {
                set(shared, |state| state.error = Some(error));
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
    request_id: u64,
    player: &mut Option<AudioPlayer>,
    shared: &Arc<Mutex<Shared>>,
) {
    set(shared, |state| {
        state.loading = true;
        state.error = None;
        state.finished = false;
        state.position_ms = 0;
    });
    if !is_current_request(shared, request_id) {
        return;
    }
    let Some(source_key) = source::source_key(track.source) else {
        fail(shared, "该歌曲暂不支持整曲解析");
        return;
    };
    let Some(song_id) = track.source_id.clone() else {
        fail(shared, "搜索结果缺少平台歌曲 ID");
        return;
    };
    let url = if aggregate_sources {
        match resolve_aggregate_url(
            scripts,
            source_key,
            song_id,
            quality_index,
            use_proxy,
            shared,
            request_id,
        ) {
            Ok(url) => url,
            Err(ResolveFailure::Cancelled) => return,
            Err(ResolveFailure::Message(error)) => {
                fail(shared, &error);
                return;
            }
        }
    } else {
        let Some(script) = scripts.first() else {
            fail(shared, "没有可用的音源脚本");
            return;
        };
        match source::resolve_url(
            script,
            source_key,
            &song_id,
            source::QUALITIES[quality_index.min(source::QUALITIES.len() - 1)],
            use_proxy,
        ) {
            Ok(url) => url,
            Err(error) => {
                fail(shared, &error);
                return;
            }
        }
    };
    if !is_current_request(shared, request_id) {
        return;
    }
    // 播放器按需创建：没播过歌就不占用音频设备。
    if player.is_none() {
        match AudioPlayer::new() {
            Ok(created) => *player = Some(created),
            Err(error) => {
                fail(shared, &error);
                return;
            }
        }
    }
    let active = player.as_mut().expect("刚创建过");
    let (volume, spatial, strength) = read_volume_and_spatial(shared);
    active.set_volume(volume);
    active.set_spatial_strength(strength);
    active.set_spatial_audio_enabled(spatial);
    // 优先边下边播；连接或格式不支持时退回整曲下载，与旧端行为一致。
    let result = match open_streaming_source(&url, use_proxy) {
        Ok(stream) => active.play_stream(stream),
        Err(_) => match download_audio_with_proxy(&url, use_proxy) {
            Ok(bytes) => active.play(bytes),
            Err(error) => Err(error),
        },
    };
    if !is_current_request(shared, request_id) {
        active.stop();
        return;
    }
    match result {
        Ok(()) => {
            let (volume, spatial, strength) = read_volume_and_spatial(shared);
            active.set_volume(volume);
            active.set_spatial_strength(strength);
            active.set_spatial_audio_enabled(spatial);
            set(shared, |state| {
                state.current = Some(track);
                state.loading = false;
                state.playing = true;
                state.error = None;
            });
        }
        Err(error) => fail(shared, &error),
    }
}

#[derive(Debug)]
enum ResolveFailure {
    Cancelled,
    Message(String),
}

enum ResolveEvent {
    Success { quality_index: usize, url: String },
    Failed { quality_index: usize },
}

/// 并发询问所有音源，并在不牺牲最高可用音质的前提下尽快选出结果。
///
/// 每个音源独占一个解析线程。线程先尝试用户要求的最高音质，失败后再
/// 降级到下一档。协调器会立即接受同档音质中最先返回的结果，但只有在
/// 所有更高音质的尝试都结束后才会返回较低音质，避免低音质结果抢跑。
fn resolve_aggregate_url(
    scripts: Arc<[String]>,
    source_key: &'static str,
    song_id: String,
    quality_index: usize,
    use_proxy: bool,
    shared: &Arc<Mutex<Shared>>,
    request_id: u64,
) -> Result<String, ResolveFailure> {
    let max_quality = quality_index.min(source::QUALITIES.len() - 1);
    let (tx, rx) = mpsc::channel();
    let source_count = scripts.len();
    if source_count == 0 {
        return Err(ResolveFailure::Message("没有可用的音源脚本".to_owned()));
    }

    for script in scripts.iter().cloned() {
        let tx = tx.clone();
        let song_id = song_id.clone();
        let shared = Arc::clone(shared);
        std::thread::spawn(move || {
            for current_quality in (0..=max_quality).rev() {
                if !is_current_request(&shared, request_id) {
                    break;
                }
                let result = source::resolve_url(
                    &script,
                    source_key,
                    &song_id,
                    source::QUALITIES[current_quality],
                    use_proxy,
                );
                match result {
                    Ok(url) => {
                        let _ = tx.send(ResolveEvent::Success {
                            quality_index: current_quality,
                            url,
                        });
                        break;
                    }
                    Err(_) => {
                        if tx
                            .send(ResolveEvent::Failed {
                                quality_index: current_quality,
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        });
    }
    drop(tx);

    // pending[q] 表示当前仍在进行的 q 音质尝试数量。音源失败后会
    // 在发送失败事件后继续发起下一档，因此下一档在这里同步加一。
    let mut pending = [0usize; 3];
    pending[max_quality] = source_count;
    let mut best: Option<(usize, String)> = None;

    loop {
        if !is_current_request(shared, request_id) {
            return Err(ResolveFailure::Cancelled);
        }
        let event = match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(event) => event,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        match event {
            ResolveEvent::Success { quality_index, url } => {
                pending[quality_index] = pending[quality_index].saturating_sub(1);
                if best
                    .as_ref()
                    .is_none_or(|(best_quality, _)| quality_index > *best_quality)
                {
                    best = Some((quality_index, url));
                }
            }
            ResolveEvent::Failed { quality_index } => {
                pending[quality_index] = pending[quality_index].saturating_sub(1);
                if quality_index > 0 {
                    pending[quality_index - 1] += 1;
                }
            }
        }

        let Some((best_quality, _)) = best.as_ref() else {
            continue;
        };
        let higher_pending = pending
            .iter()
            .enumerate()
            .any(|(index, count)| index > *best_quality && *count > 0);
        if !higher_pending {
            return Ok(best.expect("best candidate exists").1);
        }
    }

    if !is_current_request(shared, request_id) {
        Err(ResolveFailure::Cancelled)
    } else if let Some((_, url)) = best {
        Ok(url)
    } else {
        Err(ResolveFailure::Message(
            "所有音源都无法解析这首歌".to_owned(),
        ))
    }
}

fn is_current_request(shared: &Arc<Mutex<Shared>>, request_id: u64) -> bool {
    shared
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .request_id
        == request_id
}

fn fail(shared: &Arc<Mutex<Shared>>, message: &str) {
    set(shared, |state| {
        state.loading = false;
        state.playing = false;
        state.finished = false;
        state.error = Some(message.to_owned());
    });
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
    let position = player.position().unwrap_or_default();
    let finished = player.has_finished();
    set(shared, |state| {
        if state.current.is_none() || (!state.playing && state.error.is_some()) {
            return;
        }
        state.position_ms = position.as_millis() as u64;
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
