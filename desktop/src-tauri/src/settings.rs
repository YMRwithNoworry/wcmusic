//! 桌面端设置：`%APPDATA%\wcmusic\settings.json` 的读写与旧版本迁移。

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use wcmusic_core::{PlatformPlaylist, Playlist, Track};

use crate::hotkey::HotKeyAction;
use crate::lyrics::{LyricsAlignment, LyricsStyle};

/// 播放方式，与 Flutter 端 `PlaybackMode` 的四档语义保持一致。
///
/// 用字符串序列化，settings.json 里直接可读；旧设置文件没有这个字段时由
/// 外层 `#[serde(default)]` 落回顺序播放。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaybackMode {
    /// 顺序播放：一首接一首，到列表末尾后停下。
    #[default]
    Sequence,
    /// 列表循环：到末尾回到第一首。
    ListLoop,
    /// 随机循环：下一首随机取，且不与当前这首重复。
    Shuffle,
    /// 单曲循环：同一首反复播放。
    SingleLoop,
}

impl PlaybackMode {
    /// 点图标时的循环顺序：顺序 → 列表循环 → 随机循环 → 单曲循环。
    /// 与 Flutter 端 `PlaybackModeButton` 保持一致。
    pub const ALL: [Self; 4] = [
        Self::Sequence,
        Self::ListLoop,
        Self::Shuffle,
        Self::SingleLoop,
    ];

    /// 切换到下一档。
    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|mode| *mode == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    /// 界面提示里的中文名，与 Flutter 端一致。
    pub fn label(self) -> &'static str {
        match self {
            Self::Sequence => "顺序播放",
            Self::ListLoop => "列表循环",
            Self::Shuffle => "随机循环",
            Self::SingleLoop => "单曲循环",
        }
    }
}

/// 全局快捷键设置：是否启用，以及每个动作绑定的快捷键文本。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct HotKeySettings {
    pub enabled: bool,
    pub previous: String,
    pub next: String,
    pub toggle_play: String,
    pub volume_up: String,
    pub volume_down: String,
    pub mute: String,
    pub seek_forward: String,
    pub seek_backward: String,
    pub toggle_lyrics: String,
    pub toggle_window: String,
}

impl Default for HotKeySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            previous: HotKeyAction::Previous.default_binding().to_owned(),
            next: HotKeyAction::Next.default_binding().to_owned(),
            toggle_play: HotKeyAction::TogglePlay.default_binding().to_owned(),
            volume_up: HotKeyAction::VolumeUp.default_binding().to_owned(),
            volume_down: HotKeyAction::VolumeDown.default_binding().to_owned(),
            mute: HotKeyAction::Mute.default_binding().to_owned(),
            seek_forward: HotKeyAction::SeekForward.default_binding().to_owned(),
            seek_backward: HotKeyAction::SeekBackward.default_binding().to_owned(),
            toggle_lyrics: HotKeyAction::ToggleLyrics.default_binding().to_owned(),
            toggle_window: HotKeyAction::ToggleWindow.default_binding().to_owned(),
        }
    }
}

impl HotKeySettings {
    pub fn binding(&self, action: HotKeyAction) -> &str {
        match action {
            HotKeyAction::Previous => &self.previous,
            HotKeyAction::Next => &self.next,
            HotKeyAction::TogglePlay => &self.toggle_play,
            HotKeyAction::VolumeUp => &self.volume_up,
            HotKeyAction::VolumeDown => &self.volume_down,
            HotKeyAction::Mute => &self.mute,
            HotKeyAction::SeekForward => &self.seek_forward,
            HotKeyAction::SeekBackward => &self.seek_backward,
            HotKeyAction::ToggleLyrics => &self.toggle_lyrics,
            HotKeyAction::ToggleWindow => &self.toggle_window,
        }
    }

    pub fn set_binding(&mut self, action: HotKeyAction, binding: String) {
        match action {
            HotKeyAction::Previous => self.previous = binding,
            HotKeyAction::Next => self.next = binding,
            HotKeyAction::TogglePlay => self.toggle_play = binding,
            HotKeyAction::VolumeUp => self.volume_up = binding,
            HotKeyAction::VolumeDown => self.volume_down = binding,
            HotKeyAction::Mute => self.mute = binding,
            HotKeyAction::SeekForward => self.seek_forward = binding,
            HotKeyAction::SeekBackward => self.seek_backward = binding,
            HotKeyAction::ToggleLyrics => self.toggle_lyrics = binding,
            HotKeyAction::ToggleWindow => self.toggle_window = binding,
        }
    }

    /// 交给注册器的一组绑定，跳过空值。
    pub fn bindings(&self) -> Vec<(HotKeyAction, String)> {
        HotKeyAction::ALL
            .into_iter()
            .map(|action| (action, self.binding(action).to_owned()))
            .filter(|(_, binding)| !binding.trim().is_empty())
            .collect()
    }

    pub fn restore_defaults(&mut self) {
        for action in HotKeyAction::ALL {
            self.set_binding(action, action.default_binding().to_owned());
        }
    }

    /// 把「会抢占别的程序按键」的绑定换回默认值。
    ///
    /// 老版本的校验只拦住了「字母数字不带修饰键」，`space` 这类绑定能存下来，
    /// 一旦开启全局快捷键就会把空格键从所有程序手里抢走（别的软件连空格都打不出来）。
    /// 载入时自动修回来，用户不必手动重置。空字符串表示「不设置」，保持不动。
    pub fn repair_bindings(&mut self) {
        for action in HotKeyAction::ALL {
            let binding = self.binding(action).to_owned();
            if binding.trim().is_empty() {
                continue;
            }
            if crate::hotkey::binding_to_vk(&binding).is_err() {
                self.set_binding(action, action.default_binding().to_owned());
            }
        }
    }
}

/// 收藏的平台歌单：保存歌单摘要（平台 + id + 名称等），
/// 让重启后的「此刻」页仍能展示并再次打开收藏的歌单。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedPlaylist {
    pub playlist: PlatformPlaylist,
}

impl SavedPlaylist {
    pub fn new(playlist: PlatformPlaylist) -> Self {
        Self { playlist }
    }

    /// 同一个平台的歌单用 `channel + id` 唯一标识。
    pub fn matches(&self, playlist: &PlatformPlaylist) -> bool {
        self.playlist.channel == playlist.channel && self.playlist.id == playlist.id
    }
}

/// 收藏到文件夹的歌曲。
///
/// 和 [`SavedPlaylist`] 一样只保存平台返回的歌曲摘要，重启后「爱听的」页
/// 仍能按文件夹展示这些歌，并复用现有的播放流程再次点播。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedTrack {
    /// 收藏文件夹名称。
    pub folder: String,
    pub track: Track,
}

impl SavedTrack {
    pub fn new(folder: impl Into<String>, track: Track) -> Self {
        Self {
            folder: folder.into(),
            track,
        }
    }

    /// 同一个文件夹里，来源 + 歌曲 id 相同的歌曲视为同一首（去重依据）。
    ///
    /// 平台歌曲的 `id` 在渠道内唯一，配合 `source` 才能避免「酷我 123」
    /// 和「酷狗 123」被误判成同一首。
    pub fn matches(&self, folder: &str, track: &Track) -> bool {
        self.folder == folder && self.track.id == track.id && self.track.source == track.source
    }
}

/// User preferences persisted under the platform's per-user configuration directory.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub quality_index: usize,
    pub volume: f32,
    pub volume_before_mute: f32,
    /// 播放时并发尝试所有音源，选择最高音质的首个可用结果。
    pub aggregate_sources: bool,
    pub song_source_fallback: bool,
    pub flow_enabled: bool,
    pub lyric_motion: bool,
    pub lyric_blur: bool,
    pub flow_speed: f32,
    pub flow_quality: usize,
    pub dark_theme: bool,
    pub multitrack: crate::audio::multitrack::Mix,
    pub spatial_audio_enabled: bool,
    pub spatial_audio_strength: u32,
    pub lyrics_enabled: bool,
    /// 桌面歌词的外观与交互设置。
    pub lyrics: LyricsStyle,
    /// 全局快捷键。
    pub hotkeys: HotKeySettings,
    pub use_network_proxy: bool,
    /// 收藏的平台歌单（此刻页的「平台热门歌单」）。
    pub saved_playlists: Vec<SavedPlaylist>,
    /// Imported local playlists, including playlists restored from LX Music backups.
    #[serde(default)]
    pub imported_playlists: Vec<Playlist>,
    pub folders: Vec<String>,
    /// 收藏到「爱听的」各文件夹的歌曲。
    /// `#[serde(default)]`（叠加结构体上的同名属性）保证旧 settings.json
    /// 没有这个字段时仍能加载，加载后对应一个空列表。
    #[serde(default)]
    pub saved_tracks: Vec<SavedTrack>,
    /// 用户导入并复制到应用曲库目录的本地歌曲。
    #[serde(default)]
    pub local_tracks: Vec<Track>,
    /// 播放方式（顺序 / 列表循环 / 随机循环 / 单曲循环）。
    /// 旧设置文件没有这个字段时落回顺序播放。
    #[serde(default)]
    pub playback_mode: PlaybackMode,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            quality_index: 2,
            volume: 1.0,
            volume_before_mute: 1.0,
            aggregate_sources: false,
            song_source_fallback: true,
            flow_enabled: true,
            lyric_motion: true,
            lyric_blur: true,
            flow_speed: 1.,
            flow_quality: 0,
            dark_theme: false,
            multitrack: Default::default(),
            spatial_audio_enabled: false,
            spatial_audio_strength: 100,
            lyrics_enabled: false,
            lyrics: LyricsStyle::default(),
            hotkeys: HotKeySettings::default(),
            use_network_proxy: false,
            saved_playlists: Vec::new(),
            imported_playlists: Vec::new(),
            folders: vec![
                "试听列表".into(),
                "我的收藏".into(),
                "最近播放".into(),
                "通勤".into(),
            ],
            saved_tracks: Vec::new(),
            local_tracks: Vec::new(),
            playback_mode: PlaybackMode::default(),
        }
    }
}

impl AppSettings {
    pub fn import_playlist(&mut self, playlist: Playlist) {
        self.merge_folder(&playlist, false);
        match self
            .imported_playlists
            .iter_mut()
            .find(|item| item.id == playlist.id)
        {
            Some(current) => *current = playlist,
            None => self.imported_playlists.push(playlist),
        }
    }

    fn merge_folder(&mut self, playlist: &Playlist, migrating: bool) {
        let folder = &playlist.name;
        if !self.folders.contains(folder) {
            self.folders.push(folder.clone());
        }
        let legacy = format!("lxmusic-folder:{}", playlist.id);
        let mut seen = std::collections::HashSet::new();
        let key = |track: &Track| (std::mem::discriminant(&track.source), track.id.clone());
        self.saved_tracks.retain_mut(|saved| {
            if saved.folder == legacy {
                saved.folder = folder.clone();
            }
            saved.folder != *folder || seen.insert(key(&saved.track))
        });
        // 上一版已经合并过的歌单保留用户的取消收藏操作。
        if migrating
            && playlist
                .tracks
                .iter()
                .any(|track| seen.contains(&key(track)))
        {
            return;
        }
        for track in &playlist.tracks {
            if seen.insert(key(track)) {
                self.saved_tracks
                    .push(SavedTrack::new(folder.clone(), track.clone()));
            }
        }
    }

    pub fn load() -> Self {
        Self::load_from(Self::path().as_deref()).unwrap_or_default()
    }

    pub fn load_from(path: Option<&Path>) -> Option<Self> {
        let path = path?;
        let data = fs::read_to_string(path).ok()?;
        let mut value: serde_json::Value = serde_json::from_str(&data).ok()?;
        migrate_legacy_lyrics(&mut value);
        let legacy_folders = value.get("folders").is_none();
        let mut settings: Self = serde_json::from_value(value).ok()?;
        if legacy_folders {
            for playlist in std::mem::take(&mut settings.imported_playlists) {
                settings.merge_folder(&playlist, true);
                settings.imported_playlists.push(playlist);
            }
            for saved in &settings.saved_tracks {
                if !settings.folders.contains(&saved.folder) {
                    settings.folders.push(saved.folder.clone());
                }
            }
        }
        // A corrupted or future file should never make selectors go out of
        // bounds or render unreadable lyrics.
        settings.quality_index = settings.quality_index.min(2);
        settings.volume = finite_setting(settings.volume, 0.0, 1.0, 1.0);
        settings.volume_before_mute = finite_setting(settings.volume_before_mute, 0.0, 1.0, 1.0);
        settings.multitrack.clamp();
        settings.lyrics.clamp();
        // 旧版默认字体是「Microsoft YaHei UI」，上一版改为 MiSans；
        // 只迁移仍停留在这两个默认值的配置，用户选择的其他字体保持不变。
        if PREVIOUS_DEFAULT_LYRICS_FONTS.contains(&settings.lyrics.font_family.trim()) {
            settings.lyrics.font_family = crate::lyrics::FONT_FAMILIES[0].to_owned();
        }
        // 旧版本默认歌词字号 36px 偏大（桌面歌词挡住桌面、可见行数太少），
        // 现在默认 28px；同样只在用户没主动调过字号时才迁移。
        if (settings.lyrics.font_size - LEGACY_DEFAULT_LYRICS_FONT_SIZE).abs() < 0.01 {
            settings.lyrics.font_size = crate::lyrics::LyricsStyle::default().font_size;
        }
        // 旧版本默认是「#F3F3F3 + 1px 细描边」，现在默认纯白、无描边（无背景不变）。
        if settings.lyrics.text_color == LEGACY_DEFAULT_LYRICS_TEXT_COLOR {
            settings.lyrics.text_color = crate::lyrics::LyricsStyle::default().text_color;
        }
        if (settings.lyrics.stroke_width - LEGACY_DEFAULT_LYRICS_STROKE_WIDTH).abs() < 0.01 {
            settings.lyrics.stroke_width = crate::lyrics::LyricsStyle::default().stroke_width;
        }
        // 会抢占别的程序按键的旧绑定（例如 `space`）在载入时修回默认值。
        settings.hotkeys.repair_bindings();
        Some(settings)
    }

    /// Merge the LX Music preferences that have matching controls in WCMusic.
    pub fn merge_lx_music_settings(&mut self, imported: &Map<String, Value>) -> usize {
        let mut imported_count = 0;

        if let Some(quality) = imported
            .get("player.playQuality")
            .and_then(Value::as_str)
            .and_then(lx_quality_index)
        {
            self.quality_index = quality;
            imported_count += 1;
        }
        if let Some(mode) = imported
            .get("player.togglePlayMethod")
            .and_then(Value::as_str)
            .and_then(lx_playback_mode)
        {
            self.playback_mode = mode;
            imported_count += 1;
        }
        if let Some(volume) = imported
            .get("player.volume")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite())
        {
            self.volume = (volume as f32).clamp(0.0, 1.0);
            if self.volume > 0.0 {
                self.volume_before_mute = self.volume;
            }
            imported_count += 1;
        }
        if let Some(muted) = imported.get("player.isMute").and_then(Value::as_bool) {
            if muted {
                if self.volume > 0.0 {
                    self.volume_before_mute = self.volume;
                }
                self.volume = 0.0;
            } else if self.volume == 0.0 {
                self.volume = self.volume_before_mute;
            }
            imported_count += 1;
        }
        if let Some(enabled) = imported
            .get("network.proxy.enable")
            .and_then(Value::as_bool)
        {
            self.use_network_proxy = enabled;
            imported_count += 1;
        }
        if let (Some(theme_id), Some(dark_theme_id)) = (
            imported.get("theme.id").and_then(Value::as_str),
            imported.get("theme.darkId").and_then(Value::as_str),
        ) {
            self.dark_theme = theme_id == dark_theme_id;
            imported_count += 1;
        }

        imported_count += set_bool(imported, "desktopLyric.enable", &mut self.lyrics_enabled);
        imported_count += set_bool(imported, "desktopLyric.isLock", &mut self.lyrics.locked);
        imported_count += set_bool(
            imported,
            "desktopLyric.isAlwaysOnTop",
            &mut self.lyrics.always_on_top,
        );
        imported_count += set_bool(
            imported,
            "desktopLyric.pauseHide",
            &mut self.lyrics.hide_when_paused,
        );
        imported_count += set_bool(
            imported,
            "player.isShowLyricTranslation",
            &mut self.lyrics.show_translation,
        );
        imported_count += set_number(
            imported,
            "desktopLyric.width",
            &mut self.lyrics.window_width,
        );
        imported_count += set_number(
            imported,
            "desktopLyric.height",
            &mut self.lyrics.window_height,
        );
        imported_count +=
            set_optional_number(imported, "desktopLyric.x", &mut self.lyrics.window_x);
        imported_count +=
            set_optional_number(imported, "desktopLyric.y", &mut self.lyrics.window_y);
        imported_count += set_string(
            imported,
            "desktopLyric.style.font",
            &mut self.lyrics.font_family,
        );
        imported_count += set_number(
            imported,
            "desktopLyric.style.fontSize",
            &mut self.lyrics.font_size,
        );
        imported_count += set_number(
            imported,
            "desktopLyric.style.opacity",
            &mut self.lyrics.opacity,
        );
        imported_count += set_alignment(
            imported,
            "desktopLyric.style.align",
            &mut self.lyrics.alignment,
        );
        imported_count += set_color(
            imported,
            "desktopLyric.style.lyricUnplayColor",
            &mut self.lyrics.text_color,
            &mut self.lyrics.text_alpha,
        );
        imported_count += set_color(
            imported,
            "desktopLyric.style.lyricPlayedColor",
            &mut self.lyrics.highlight_color,
            &mut self.lyrics.highlight_alpha,
        );

        self.quality_index = self.quality_index.min(2);
        self.lyrics.clamp();
        imported_count
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or_else(|| "找不到本机设置目录".to_owned())?;
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("创建设置目录失败：{error}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|error| format!("序列化设置失败：{error}"))?;
        fs::write(path, json).map_err(|error| format!("写入设置失败：{error}"))
    }

    pub(crate) fn path() -> Option<PathBuf> {
        config_dir().map(|dir| dir.join("wcmusic").join("settings.json"))
    }
}

/// 本地音乐的独立存储目录。导入时会把源文件复制到这里，播放不依赖原文件。
pub(crate) fn local_music_directory() -> Result<PathBuf, String> {
    config_dir()
        .map(|dir| dir.join("wcmusic").join("music"))
        .ok_or_else(|| "找不到本机数据目录".to_owned())
}

fn lx_quality_index(value: &str) -> Option<usize> {
    match value.trim().to_ascii_lowercase().as_str() {
        "128k" | "low" | "standard" | "standard128k" => Some(0),
        "320k" | "high" | "hq" => Some(1),
        "flac" | "flac24bit" | "ape" | "lossless" => Some(2),
        _ => None,
    }
}

fn lx_playback_mode(value: &str) -> Option<PlaybackMode> {
    match value
        .trim()
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .as_str()
    {
        "order" | "sequence" | "listorder" => Some(PlaybackMode::Sequence),
        "loop" | "listloop" | "repeat" => Some(PlaybackMode::ListLoop),
        "random" | "shuffle" => Some(PlaybackMode::Shuffle),
        "single" | "singleloop" | "one" => Some(PlaybackMode::SingleLoop),
        _ => None,
    }
}

fn set_bool(values: &Map<String, Value>, key: &str, target: &mut bool) -> usize {
    let Some(value) = values.get(key).and_then(Value::as_bool) else {
        return 0;
    };
    *target = value;
    1
}

fn set_number(values: &Map<String, Value>, key: &str, target: &mut f32) -> usize {
    let Some(value) = values
        .get(key)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
    else {
        return 0;
    };
    *target = value as f32;
    1
}

fn set_optional_number(values: &Map<String, Value>, key: &str, target: &mut Option<f32>) -> usize {
    let Some(value) = values
        .get(key)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
    else {
        return 0;
    };
    *target = Some(value as f32);
    1
}

fn set_string(values: &Map<String, Value>, key: &str, target: &mut String) -> usize {
    let Some(value) = values
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
    else {
        return 0;
    };
    *target = value.to_owned();
    1
}

fn set_alignment(values: &Map<String, Value>, key: &str, target: &mut LyricsAlignment) -> usize {
    let Some(value) = values.get(key).and_then(Value::as_str) else {
        return 0;
    };
    let Some(alignment) = (match value.trim().to_ascii_lowercase().as_str() {
        "left" => Some(LyricsAlignment::Left),
        "right" => Some(LyricsAlignment::Right),
        "center" | "centre" => Some(LyricsAlignment::Center),
        _ => None,
    }) else {
        return 0;
    };
    *target = alignment;
    1
}

fn set_color(
    values: &Map<String, Value>,
    key: &str,
    target_color: &mut u32,
    target_alpha: &mut f32,
) -> usize {
    let Some(color) = values
        .get(key)
        .and_then(Value::as_str)
        .and_then(parse_lx_color)
    else {
        return 0;
    };
    *target_color = color.0;
    *target_alpha = color.1;
    1
}

fn parse_lx_color(value: &str) -> Option<(u32, f32)> {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        if hex.len() == 6 {
            return Some((u32::from_str_radix(hex, 16).ok()?, 1.0));
        }
        return None;
    }

    let value = value.to_ascii_lowercase();
    let body = value
        .strip_prefix("rgba(")
        .or_else(|| value.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let channels = body.split(',').map(str::trim).collect::<Vec<_>>();
    if !(3..=4).contains(&channels.len()) {
        return None;
    }
    let red = channels[0].parse::<u8>().ok()?;
    let green = channels[1].parse::<u8>().ok()?;
    let blue = channels[2].parse::<u8>().ok()?;
    let alpha = channels
        .get(3)
        .and_then(|value| value.parse::<f32>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
    Some((
        (u32::from(red) << 16) | (u32::from(green) << 8) | u32::from(blue),
        alpha,
    ))
}

fn finite_setting(value: f32, min: f32, max: f32, default: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        default
    }
}

/// 之前两个版本的歌词默认字体，加载时迁移到当前默认字体。
const PREVIOUS_DEFAULT_LYRICS_FONTS: [&str; 2] = ["Microsoft YaHei UI", "MiSans"];
/// 旧版本歌词字号默认值（偏大），迁移到新的默认字号。
const LEGACY_DEFAULT_LYRICS_FONT_SIZE: f32 = 36.0;
/// 旧版本歌词文字色默认值（#F3F3F3），现在默认纯白。
const LEGACY_DEFAULT_LYRICS_TEXT_COLOR: u32 = 0xF3F3F3;
/// 旧版本默认带 1px 细描边，现在默认不描边。
const LEGACY_DEFAULT_LYRICS_STROKE_WIDTH: f32 = 1.0;

/// 旧版本把歌词设置平铺在设置文件的顶层，这里把它们搬进 `lyrics` 对象，
/// 让老用户的字号、字体与卡拉OK开关保持不变。
fn migrate_legacy_lyrics(value: &mut serde_json::Value) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    if object.contains_key("lyrics") {
        return;
    }
    let mut lyrics = LyricsStyle::default();
    if let Some(family) = object
        .get("lyrics_font_family")
        .and_then(|item| item.as_str())
    {
        if !family.trim().is_empty() {
            lyrics.font_family = family.to_owned();
        }
    }
    if let Some(size) = object
        .get("lyrics_font_size")
        .and_then(|item| item.as_f64())
    {
        lyrics.font_size = size as f32;
    }
    if let Some(karaoke) = object.get("lyrics_karaoke").and_then(|item| item.as_bool()) {
        lyrics.karaoke = karaoke;
    }
    if let Ok(serialized) = serde_json::to_value(lyrics) {
        object.insert("lyrics".to_owned(), serialized);
    }
}

#[cfg(target_os = "windows")]
fn config_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

#[cfg(not(target_os = "windows"))]
fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME") {
        return Some(PathBuf::from(dir));
    }
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "wcmusic-settings-{name}-{}.json",
            std::process::id()
        ))
    }

    fn sample_playlist() -> wcmusic_core::PlatformPlaylist {
        wcmusic_core::PlatformPlaylist {
            channel: wcmusic_core::OnlineSearchChannel::Kuwo,
            id: "playlist-1".to_owned(),
            name: "深夜电台".to_owned(),
            author: "某位用户".to_owned(),
            artwork_uri: Some("https://img.example/cover.jpg".to_owned()),
            track_count: Some(30),
            play_count: Some(123456),
            description: Some("适合睡前的歌".to_owned()),
            url: Some("https://www.kuwo.cn/playlist/1".to_owned()),
        }
    }

    #[test]
    fn round_trips_settings() {
        let path = temp_path("round-trip");
        let mut settings = AppSettings {
            quality_index: 1,
            volume: 0.58,
            volume_before_mute: 0.58,
            aggregate_sources: true,
            song_source_fallback: false,
            dark_theme: true,
            lyrics_enabled: true,
            use_network_proxy: true,
            ..AppSettings::default()
        };
        settings.lyrics.font_family = "KaiTi".to_owned();
        settings.lyrics.font_size = 30.0;
        settings.lyrics.karaoke = false;
        settings.lyrics.single_line = true;
        settings.lyrics.animation = crate::lyrics::LyricsAnimation::Slide;

        settings.save_to(&path).unwrap();
        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert_eq!(loaded, settings);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn multitrack_persisted_values_are_bounded() {
        let path = temp_path("multi");
        let mut s = AppSettings::default();
        s.multitrack.enabled = true;
        s.multitrack.levels = [30, 90, 230, 0];
        s.multitrack.pan = [-120, 100, 30, -10];
        s.multitrack.muted[1] = true;
        s.multitrack.solo = Some(9);
        s.save_to(&path).unwrap();
        let loaded = AppSettings::load_from(Some(&path)).unwrap().multitrack;
        assert!(loaded.enabled && loaded.muted[1]);
        assert_eq!(loaded.pan, [-100, 100, 30, -10]);
        assert_eq!(loaded.levels, [30, 90, 150, 0]);
        assert_eq!(loaded.solo, None);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn spatial_audio_setting_round_trips_in_both_states() {
        for enabled in [false, true] {
            let settings = AppSettings {
                spatial_audio_enabled: enabled,
                spatial_audio_strength: 35,
                ..AppSettings::default()
            };
            let path = temp_path("spatial-audio");
            settings.save_to(&path).unwrap();
            let loaded = AppSettings::load_from(Some(&path)).unwrap();
            assert_eq!(loaded.spatial_audio_enabled, enabled);
            assert_eq!(loaded.spatial_audio_strength, 35);
            let _ = fs::remove_file(path);
        }
    }

    #[test]
    fn old_settings_default_to_unprocessed_audio() {
        let settings: AppSettings = serde_json::from_str(r#"{"dark_theme":true}"#).unwrap();
        assert!(settings.dark_theme);
        assert!(!settings.aggregate_sources);
        assert!(settings.song_source_fallback);
        assert!(!settings.multitrack.enabled);
        assert!(!settings.spatial_audio_enabled);
        assert_eq!(settings.spatial_audio_strength, 100);
    }

    #[test]
    fn round_trips_saved_playlists() {
        let path = temp_path("saved-playlists");
        let mut settings = AppSettings::default();
        settings
            .saved_playlists
            .push(SavedPlaylist::new(sample_playlist()));

        settings.save_to(&path).unwrap();
        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert_eq!(loaded.saved_playlists, settings.saved_playlists);
        // 平台 + id 相同即视为同一个歌单，用于收藏/取消收藏的判定。
        assert!(loaded.saved_playlists[0].matches(&settings.saved_playlists[0].playlist));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn old_settings_without_saved_playlists_still_load() {
        // 旧版 settings.json 里没有 saved_playlists 字段，加载后应为空列表。
        let path = temp_path("no-saved-playlists");
        fs::write(&path, r#"{"dark_theme":true}"#).unwrap();

        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert!(loaded.dark_theme);
        assert!(loaded.saved_playlists.is_empty());
        assert!(loaded.imported_playlists.is_empty());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn imports_supported_lx_music_preferences() {
        let mut settings = AppSettings::default();
        let imported = serde_json::json!({
            "player.playQuality": "flac24bit",
            "player.togglePlayMethod": "random",
            "player.volume": 0.58,
            "player.isMute": false,
            "network.proxy.enable": true,
            "theme.id": "black",
            "theme.darkId": "black",
            "desktopLyric.enable": true,
            "desktopLyric.isLock": false,
            "desktopLyric.isAlwaysOnTop": true,
            "desktopLyric.pauseHide": true,
            "desktopLyric.width": 450,
            "desktopLyric.height": 300,
            "desktopLyric.x": 1470,
            "desktopLyric.y": 732,
            "desktopLyric.style.font": "MiSans",
            "desktopLyric.style.fontSize": 20,
            "desktopLyric.style.align": "right",
            "desktopLyric.style.opacity": 0.8,
            "desktopLyric.style.lyricUnplayColor": "rgba(255, 255, 255, 1)",
            "desktopLyric.style.lyricPlayedColor": "rgba(7, 197, 86, 1)"
        });

        let imported_count = settings.merge_lx_music_settings(imported.as_object().unwrap());

        assert_eq!(imported_count, 20);
        assert_eq!(settings.quality_index, 2);
        assert_eq!(settings.playback_mode, PlaybackMode::Shuffle);
        assert!((settings.volume - 0.58).abs() < 0.001);
        assert!((settings.volume_before_mute - 0.58).abs() < 0.001);
        assert!(settings.use_network_proxy);
        assert!(settings.dark_theme);
        assert!(settings.lyrics_enabled);
        assert!(!settings.lyrics.locked);
        assert!(settings.lyrics.always_on_top);
        assert!(settings.lyrics.hide_when_paused);
        assert_eq!(settings.lyrics.window_x, Some(1470.0));
        assert_eq!(settings.lyrics.window_y, Some(732.0));
        assert_eq!(settings.lyrics.window_width, 450.0);
        assert_eq!(settings.lyrics.window_height, 300.0);
        assert_eq!(settings.lyrics.font_family, "MiSans");
        assert_eq!(settings.lyrics.font_size, 20.0);
        assert_eq!(settings.lyrics.alignment, LyricsAlignment::Right);
        assert_eq!(settings.lyrics.text_color, 0xFFFFFF);
        assert_eq!(settings.lyrics.highlight_color, 0x07C556);
    }

    #[test]
    fn imports_lx_music_quality_and_playback_mode_variants() {
        for (value, expected) in [("128k", 0), ("320k", 1), ("flac", 2), ("flac24bit", 2)] {
            assert_eq!(lx_quality_index(value), Some(expected));
        }
        assert_eq!(lx_playback_mode("order"), Some(PlaybackMode::Sequence));
        assert_eq!(lx_playback_mode("listLoop"), Some(PlaybackMode::ListLoop));
        assert_eq!(lx_playback_mode("random"), Some(PlaybackMode::Shuffle));
        assert_eq!(
            lx_playback_mode("singleLoop"),
            Some(PlaybackMode::SingleLoop)
        );
    }

    #[test]
    fn round_trips_imported_playlists_in_settings() {
        let path = temp_path("imported-playlists");
        let mut settings = AppSettings::default();
        settings.imported_playlists.push(wcmusic_core::Playlist {
            id: "lxmusic-test".to_owned(),
            name: "洛雪歌单".to_owned(),
            description: "从洛雪音乐备份导入".to_owned(),
            tracks: vec![sample_track()],
        });
        settings.save_to(&path).unwrap();

        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert_eq!(loaded.imported_playlists, settings.imported_playlists);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn legacy_folders_survive_restart_and_respect_removals() {
        let path = temp_path("legacy-folders");
        let mut settings = AppSettings::default();
        let playlist = wcmusic_core::Playlist {
            id: "lxmusic-test".into(),
            name: "导入的歌单".into(),
            description: String::new(),
            tracks: vec![sample_track()],
        };
        settings.imported_playlists.push(playlist.clone());
        let mut legacy = serde_json::to_value(settings).unwrap();
        legacy.as_object_mut().unwrap().remove("folders");
        fs::write(&path, legacy.to_string()).unwrap();
        let mut loaded = AppSettings::load_from(Some(&path)).unwrap();
        assert!(loaded.folders.contains(&playlist.name));
        assert!(loaded.saved_tracks[0].matches(&playlist.name, &sample_track()));
        loaded.saved_tracks.clear();
        loaded.save_to(&path).unwrap();
        let mut restored = AppSettings::load_from(Some(&path)).unwrap();
        assert!(restored.saved_tracks.is_empty());
        assert!(restored.folders.contains(&playlist.name));

        let mut existing = sample_track();
        existing.id = "other".into();
        restored
            .saved_tracks
            .push(SavedTrack::new(playlist.name.clone(), existing.clone()));
        restored.import_playlist(playlist.clone());
        restored.import_playlist(playlist.clone());
        assert_eq!(restored.saved_tracks.len(), 2);
        assert!(restored.saved_tracks[0].matches(&playlist.name, &existing));
        assert_eq!(restored.folders, loaded.folders);
        let _ = fs::remove_file(path);
    }

    fn sample_track() -> wcmusic_core::Track {
        let mut track = wcmusic_core::Track::local("t-1", "夜航", "file:///night.mp3");
        track.artist = "苏打绿".to_owned();
        track.album = "秋：故事".to_owned();
        track.source = wcmusic_core::TrackSource::Kw;
        track.source_id = Some("12345".to_owned());
        track
    }

    #[test]
    fn round_trips_saved_tracks() {
        let path = temp_path("saved-tracks");
        let mut settings = AppSettings::default();
        settings
            .saved_tracks
            .push(SavedTrack::new("我的收藏", sample_track()));
        settings
            .saved_tracks
            .push(SavedTrack::new("通勤", sample_track()));

        settings.save_to(&path).unwrap();
        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert_eq!(loaded.saved_tracks, settings.saved_tracks);
        // 同一个文件夹 + 同来源同 id 视为已有；换一个文件夹则不算重复。
        assert!(loaded.saved_tracks[0].matches("我的收藏", &sample_track()));
        assert!(!loaded.saved_tracks[0].matches("通勤", &sample_track()));
        // 不同来源的同 id 歌曲不能互相去重。
        let mut other_source = sample_track();
        other_source.source = wcmusic_core::TrackSource::Kg;
        assert!(!loaded.saved_tracks[0].matches("我的收藏", &other_source));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn old_settings_without_saved_tracks_still_load() {
        // 旧版 settings.json 里没有 saved_tracks 字段，加载后应为空列表。
        let path = temp_path("no-saved-tracks");
        fs::write(&path, r#"{"dark_theme":true}"#).unwrap();

        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert!(loaded.dark_theme);
        assert!(loaded.saved_tracks.is_empty());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn round_trips_local_tracks() {
        let path = temp_path("local-tracks");
        let mut settings = AppSettings::default();
        settings.local_tracks.push(sample_track());

        settings.save_to(&path).unwrap();
        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert_eq!(loaded.local_tracks, settings.local_tracks);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn old_settings_without_playback_mode_default_to_sequence() {
        // 旧版 settings.json 没有 playback_mode 字段，加载后必须是顺序播放。
        let path = temp_path("no-playback-mode");
        fs::write(&path, r#"{"dark_theme":true}"#).unwrap();

        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert_eq!(loaded.playback_mode, PlaybackMode::Sequence);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn playback_mode_round_trips() {
        // 四档都要能写盘再读回，避免 serde 改名后静默落到默认值。
        for mode in PlaybackMode::ALL {
            let path = temp_path("playback-mode");
            let mut settings = AppSettings::default();
            settings.playback_mode = mode;
            settings.save_to(&path).unwrap();

            let loaded = AppSettings::load_from(Some(&path)).unwrap();
            assert_eq!(
                loaded.playback_mode,
                mode,
                "{} 未能round-trip",
                mode.label()
            );
            let _ = fs::remove_file(&path);
        }
    }

    #[test]
    fn migrates_previous_default_lyrics_fonts_to_microsoft_yahei() {
        for previous_font in PREVIOUS_DEFAULT_LYRICS_FONTS {
            let path = temp_path("previous-default-font");
            let mut settings = AppSettings::default();
            settings.lyrics.font_family = previous_font.to_owned();
            settings.save_to(&path).unwrap();

            let loaded = AppSettings::load_from(Some(&path)).unwrap();

            assert_eq!(loaded.lyrics.font_family, crate::lyrics::FONT_FAMILIES[0]);
            assert_eq!(loaded.lyrics.font_family, "Microsoft YaHei");
            let _ = fs::remove_file(path);
        }
    }

    #[test]
    fn keeps_user_chosen_lyrics_font() {
        let path = temp_path("custom-font");
        let mut settings = AppSettings::default();
        settings.lyrics.font_family = "KaiTi".to_owned();
        settings.save_to(&path).unwrap();

        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert_eq!(loaded.lyrics.font_family, "KaiTi");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn shrinks_the_legacy_default_lyrics_size() {
        // 旧的默认 36px 太大，加载时迁移到新的默认字号。
        let path = temp_path("legacy-size");
        let mut settings = AppSettings::default();
        settings.lyrics.font_size = LEGACY_DEFAULT_LYRICS_FONT_SIZE;
        settings.save_to(&path).unwrap();

        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert_eq!(
            loaded.lyrics.font_size,
            crate::lyrics::LyricsStyle::default().font_size
        );
        assert!(loaded.lyrics.font_size < LEGACY_DEFAULT_LYRICS_FONT_SIZE);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn migrates_the_legacy_default_lyrics_look() {
        // 旧默认「#F3F3F3 + 细描边」迁移到新的默认「纯白 + 无描边 + 无背景」。
        let path = temp_path("legacy-look");
        let mut settings = AppSettings::default();
        settings.lyrics.text_color = LEGACY_DEFAULT_LYRICS_TEXT_COLOR;
        settings.lyrics.stroke_width = LEGACY_DEFAULT_LYRICS_STROKE_WIDTH;
        settings.lyrics.background_opacity = 0.0;
        settings.save_to(&path).unwrap();

        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert_eq!(loaded.lyrics.text_color, 0xFFFFFF);
        assert_eq!(loaded.lyrics.stroke_width, 0.0);
        assert_eq!(loaded.lyrics.background_opacity, 0.0);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn keeps_user_chosen_lyrics_look() {
        // 用户自己挑过的颜色 / 描边不能被迁移覆盖。
        let path = temp_path("custom-look");
        let mut settings = AppSettings::default();
        settings.lyrics.text_color = 0x00C65B;
        settings.lyrics.stroke_width = 2.0;
        settings.save_to(&path).unwrap();

        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert_eq!(loaded.lyrics.text_color, 0x00C65B);
        assert_eq!(loaded.lyrics.stroke_width, 2.0);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn keeps_user_chosen_lyrics_size() {
        let path = temp_path("custom-size");
        let mut settings = AppSettings::default();
        settings.lyrics.font_size = 44.0;
        settings.save_to(&path).unwrap();

        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert_eq!(loaded.lyrics.font_size, 44.0);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn fills_missing_fields_from_defaults() {
        let path = temp_path("partial");
        fs::write(&path, r#"{"dark_theme":true}"#).unwrap();

        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert!(loaded.dark_theme);
        assert_eq!(loaded.quality_index, AppSettings::default().quality_index);
        assert_eq!(
            loaded.lyrics.font_family,
            AppSettings::default().lyrics.font_family
        );
        assert!(loaded.lyrics.karaoke);
        assert!(loaded.lyrics.locked);
        let _ = fs::remove_file(path);
    }

    /// 老版本能把 `space` 这种「不带修饰键」的绑定存下来，一旦开启全局快捷键
    /// 就会把空格键从所有程序手里抢走；载入时必须自动修回默认值。
    #[test]
    fn repairs_hotkey_bindings_that_would_steal_keys() {
        let path = temp_path("hotkeys-repair");
        fs::write(
            &path,
            r#"{"hotkeys":{"enabled":true,"toggle_play":"space","mute":""}}"#,
        )
        .expect("写设置");

        let settings = AppSettings::load_from(Some(&path)).expect("读设置");

        assert_eq!(
            settings.hotkeys.binding(HotKeyAction::TogglePlay),
            HotKeyAction::TogglePlay.default_binding()
        );
        // 空字符串表示「不设置快捷键」，保持原样。
        assert_eq!(settings.hotkeys.binding(HotKeyAction::Mute), "");
        assert!(settings.hotkeys.enabled);
    }

    #[test]
    fn hotkeys_round_trip_and_restore_defaults() {
        let path = temp_path("hotkeys");
        let mut settings = AppSettings::default();
        settings.hotkeys.enabled = true;
        settings
            .hotkeys
            .set_binding(HotKeyAction::TogglePlay, "ctrl-shift-p".to_owned());
        settings
            .hotkeys
            .set_binding(HotKeyAction::Mute, String::new());

        settings.save_to(&path).unwrap();
        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert!(loaded.hotkeys.enabled);
        assert_eq!(
            loaded.hotkeys.binding(HotKeyAction::TogglePlay),
            "ctrl-shift-p"
        );
        assert_eq!(loaded.hotkeys.binding(HotKeyAction::Mute), "");
        // 空绑定不会交给注册器。
        assert!(
            loaded
                .hotkeys
                .bindings()
                .iter()
                .all(|(action, _)| *action != HotKeyAction::Mute)
        );

        let mut restored = loaded.hotkeys.clone();
        restored.restore_defaults();
        assert_eq!(
            restored.binding(HotKeyAction::Mute),
            HotKeyAction::Mute.default_binding()
        );
        assert_eq!(restored.bindings().len(), HotKeyAction::ALL.len());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn clamps_loaded_lyrics_font_size_and_repairs_empty_family() {
        let path = temp_path("lyrics-clamp");
        fs::write(
            &path,
            r#"{"lyrics":{"font_family":"  ","font_size":999.0}}"#,
        )
        .unwrap();

        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert_eq!(
            loaded.lyrics.font_family,
            AppSettings::default().lyrics.font_family
        );
        assert_eq!(loaded.lyrics.font_size, 96.0);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn migrates_legacy_flat_lyrics_fields() {
        let path = temp_path("legacy-lyrics");
        fs::write(
            &path,
            r#"{"lyrics_font_family":"SimSun","lyrics_font_size":28.0,"lyrics_karaoke":false}"#,
        )
        .unwrap();

        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert_eq!(loaded.lyrics.font_family, "SimSun");
        assert_eq!(loaded.lyrics.font_size, 28.0);
        assert!(!loaded.lyrics.karaoke);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn clamps_loaded_quality_index() {
        let path = temp_path("quality");
        fs::write(&path, r#"{"quality_index":99}"#).unwrap();

        let loaded = AppSettings::load_from(Some(&path)).unwrap();

        assert_eq!(loaded.quality_index, 2);
        let _ = fs::remove_file(path);
    }
}
