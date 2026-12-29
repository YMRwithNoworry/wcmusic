//! 桌面端歌词：LRC 解析、各平台歌词抓取与平台译文合并，以及桌面歌词的外观设置。
//!
//! 本模块只保留纯逻辑，歌词的绘制与交互交给 Tauri 前端：
//!
//! * `LyricLine` 是解析与抓取的统一结果（时间戳、正文、逐行翻译）；
//! * 酷我 / 酷狗 / QQ / 网易云四个平台各有一套抓取实现，平台返回译文时按歌词时间戳合并；
//! * `LyricsStyle` 是桌面歌词的外观设置，由 `settings` 模块持久化；
//! * 另外保留一套纯粹的排版计算（行强调度、行距、淡出曲线、窗口保护范围），
//!   前端按同一套公式绘制即可得到与旧客户端一致的观感。

use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;

use base64::Engine as _;
use flate2::read::ZlibDecoder;
use regex::Regex;
use serde_json::Value;

use wcmusic_core::{OnlineSearchChannel, Track, TrackSource, search_online_with_proxy};

const LYRICS_MAX_RESPONSE_BYTES: u64 = 8 * 1024 * 1024;
const LYRIC_MATCH_CANDIDATES_PER_PLATFORM: usize = 3;

const PANEL_TOP: f32 = 42.0;
const PANEL_LEFT: f32 = 14.0;
const PANEL_HEIGHT: f32 = 208.0;
/// 歌词文字、工具条与设置面板共用的左右内边距。
///
/// 三处必须一致：之前歌词用 26px、工具条用 12px、面板用 14px，
/// 右侧看起来就是「歌词比工具条缩进去一截」，贴屏幕边缘时也留着一条空隙。
const CONTENT_INSET: f32 = 14.0;
/// 工具条占据的区域，从这里按下不会拖动窗口。
const TOOLBAR_TOP: f32 = 40.0;
const TOOLBAR_RESERVED_WIDTH: f32 = 344.0;
const ANIMATION_SECONDS: f32 = 0.42;
/// 位置外推的上限。
///
/// 音频线程每 150ms 采样一次播放位置，超出这个跨度说明回调断了（暂停、卡顿、窗口被挂起），
/// 此时不能再往前猜，否则歌词会跑飞。
const POSITION_EXTRAPOLATION_LIMIT_MS: u64 = 400;

/// 把「采样到的播放位置」外推到当前时刻。
///
/// 位置回调是 150ms 粒度，只按回调切行会让歌词稳定慢半拍：这一拍里音乐早就唱到
/// 下一句了。播放中用真实经过时间补齐，暂停或回调超时则保持原值。
pub(crate) fn extrapolate_position_ms(
    position_ms: u64,
    playing: bool,
    since_sample_ms: u64,
) -> u64 {
    if !playing {
        return position_ms;
    }
    position_ms.saturating_add(since_sample_ms.min(POSITION_EXTRAPOLATION_LIMIT_MS))
}

/// 计算卡拉 OK 显示使用的播放位置，让行切换和颜色填充保持同步。
pub(crate) fn karaoke_position_ms(position_ms: u64, enabled: bool) -> u64 {
    let _ = enabled;
    position_ms
}

pub(crate) fn lyric_line_progress(
    position_ms: u64,
    current_time_ms: u64,
    next_time_ms: u64,
) -> f32 {
    if next_time_ms <= current_time_ms {
        return 0.0;
    }

    (position_ms.saturating_sub(current_time_ms) as f64 / (next_time_ms - current_time_ms) as f64)
        .clamp(0.0, 1.0) as f32
}

/// 可选字体，与主界面设置共用。第一项是默认字体（微软雅黑）。
pub const FONT_FAMILIES: [&str; 7] = [
    "Microsoft YaHei",
    "MiSans",
    "Microsoft YaHei UI",
    "SimSun",
    "KaiTi",
    "DengXian",
    "Arial",
];

/// 未播放文本可选颜色。第一项是默认值：纯白（桌面歌词默认就是白字 + 无描边）。
pub const TEXT_COLORS: [u32; 8] = [
    0xFFFFFF, 0xF3F3F3, 0xE4E7EC, 0xD5D5DD, 0xFFE9B8, 0xFFD9D9, 0xC9F0FF, 0x1C1F1B,
];

/// 已播放（高亮）部分可选颜色。
pub const HIGHLIGHT_COLORS: [u32; 8] = [
    0x00C65B, 0x2ED47A, 0x4FC3F7, 0x5B8DEF, 0xF2A93B, 0xF27BA2, 0xE0533D, 0xF5D76E,
];

/// 描边颜色预设：深色描边配浅色文字，亮色描边配深色文字。
pub const STROKE_COLORS: [u32; 4] = [0x000000, 0x101014, 0xFFFFFF, 0xE7E7EC];

/// 描边粗细预设。
pub const STROKE_PRESETS: [(f32, &str); 4] = [(0.0, "无"), (1.0, "细"), (2.0, "中"), (3.2, "粗")];

/// 背景预设，取值是背景不透明度。
pub const BACKGROUND_PRESETS: [(f32, &str); 4] =
    [(0.0, "透明"), (0.35, "淡"), (0.68, "深"), (1.0, "实心")];

const STROKE_DIRECTIONS: [(f32, f32); 8] = [
    (1.0, 0.0),
    (-1.0, 0.0),
    (0.0, 1.0),
    (0.0, -1.0),
    (0.7071, 0.7071),
    (0.7071, -0.7071),
    (-0.7071, 0.7071),
    (-0.7071, -0.7071),
];

/// 将 `0xRRGGBB` 与透明度组合成 `0xRRGGBBAA`。
///
/// 这里只保留纯计算：把 32 位色值交给前端即可。
pub fn tint(rgb: u32, alpha: f32) -> u32 {
    let alpha = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    ((rgb & 0x00FF_FFFF) << 8) | alpha
}

fn hex_label(rgb: u32) -> String {
    format!("#{:06X}", rgb & 0x00FF_FFFF)
}

/// 将保护范围计算用的翻译字号量化到 0.5px 档位，避免窗口边界出现小数抖动。
fn quantize_font_size(size: f32) -> f32 {
    (size * 2.0).round() / 2.0
}

/// 缓入缓出的五次曲线（smootherstep），与专享模式歌词用同一条曲线：
/// 起步和收尾都很轻，避免原来三次曲线那种"一激灵"的硬起手。
pub(crate) fn ease_in_out(value: f32) -> f32 {
    let p = value.clamp(0.0, 1.0);
    p * p * p * (p * (p * 6.0 - 15.0) + 10.0)
}

/// 歌词淡出曲线的完整距离；距离更远时完全退到背景。
const LYRIC_FADE_LINES: f32 = 3.0;
/// 桌面歌词显示当前行上下各两行，共五行。
const DESKTOP_LYRIC_SIDE_LINES: usize = 2;
/// 逐行过渡时同时保留旧行与新行，最多会多出一行淡入行。
pub(crate) const DESKTOP_LYRIC_RENDER_ROWS: usize = DESKTOP_LYRIC_SIDE_LINES * 2 + 2;
/// 桌面歌词译文字号相对于主歌词的比例。
pub(crate) const DESKTOP_LYRIC_TRANSLATION_SCALE: f32 = 0.45;
/// 桌面歌词译文的最小字号，避免较小设置下难以辨认。
pub(crate) const DESKTOP_LYRIC_TRANSLATION_MIN_FONT_SIZE: f32 = 12.0;

/// 行与动画位置的距离 -> 强调度（0 表示完全退到背景）。
///
/// 与专享模式歌词一样用 smoothstep：距离线性衰减后再平滑一下，
/// 邻行的淡出更柔和，而不是「前一行 / 后一行」分档跳变。
fn lyric_fade(offset: f32) -> f32 {
    let linear = (1.0 - offset.abs() / LYRIC_FADE_LINES).clamp(0.0, 1.0);
    linear * linear * (3.0 - 2.0 * linear)
}

/// 计算桌面歌词在窗口当前高度下的行距，保证当前行上下各两行可以同时完整排入。
fn desktop_lyric_spacing(font_size: f32, height: f32, has_translation: bool) -> f32 {
    let natural = font_size * 1.86
        + if has_translation {
            font_size * 0.8
        } else {
            0.0
        };
    let sides = DESKTOP_LYRIC_SIDE_LINES as f32;
    let outer_height = font_size * 1.32;
    let available_spacing = ((height - outer_height).max(1.0) / (2.0 * sides)).max(1.0);
    natural.min(available_spacing)
}

/// 选取一个连续歌词范围。位置处于两句之间时，旧行和新行会同时保留，
/// 并在淡出区域内平滑进出绘制范围。
pub(crate) fn visible_lyric_range(position: f32, line_count: usize) -> Option<(usize, usize)> {
    if line_count == 0 {
        return None;
    }
    let max_index = line_count as isize - 1;
    let position = position.clamp(0.0, max_index as f32);
    let side_lines = DESKTOP_LYRIC_SIDE_LINES as isize;
    let first = (position.floor() as isize - side_lines).clamp(0, max_index);
    let last = (position.ceil() as isize + side_lines).clamp(0, max_index);
    Some((first as usize, last as usize))
}

/// 专享模式歌词：行号与动画位置之间的距离 -> 强调度（与桌面歌词同一套曲线）。
pub(crate) fn line_emphasis(index: usize, displayed_position: f32) -> f32 {
    lyric_fade(index as f32 - displayed_position)
}

/// 歌词本身的保护范围（窗口本地坐标）：左、上、宽、高。
///
/// 「不允许移出屏幕」保护的是这块范围，而不是整扇窗口 —— 工具条与设置面板
/// 属于配置 UI，允许被推出屏幕；真正不能丢的是画面正中的歌词。
///
/// 保护的是「当前行」所在的那条横带：位置与歌词层一致（窗口垂直居中），
/// 高度按同一条行距公式算出，并上下各留半行余量，免得贴着屏幕边缘时被裁掉。
/// 水平方向保留整扇窗口的宽度：歌词是按窗口宽度居中排版的，只有整宽都在屏内，
/// 长句才不会被切断。
pub(crate) fn lyric_guard_rect(
    window_width: f32,
    window_height: f32,
    font_size: f32,
    show_translation: bool,
) -> (f32, f32, f32, f32) {
    // 与歌词层用同一条公式，保证保护的正是真正画出来的那一行。
    let translation_height = if show_translation {
        quantize_font_size(
            (font_size * DESKTOP_LYRIC_TRANSLATION_SCALE)
                .max(DESKTOP_LYRIC_TRANSLATION_MIN_FONT_SIZE),
        ) * 1.32
            + 2.0
    } else {
        0.0
    };
    let line_height = font_size * 1.32 + translation_height;
    let height = (line_height * 2.0).min(window_height).max(1.0);
    let top = ((window_height * 0.5) - height * 0.5).max(0.0);
    (0.0, top, window_width.max(1.0), height)
}

/// 把歌词窗口的原点限制在工作区内，使[保护范围](lyric_guard_rect)始终完整可见。
///
/// 只有这块范围受约束，工具条与设置面板因此可以被推出屏幕；窗口整体不再强制留在屏内。
/// 工作区比保护范围还小（或坐标不是有限值）时按贴边处理，避免 clamp 的上下界翻转。
pub(crate) fn clamp_lyric_position(
    x: f32,
    y: f32,
    guard_left: f32,
    guard_top: f32,
    guard_width: f32,
    guard_height: f32,
    area_left: f32,
    area_top: f32,
    area_width: f32,
    area_height: f32,
) -> (f32, f32) {
    if !(x.is_finite() && y.is_finite()) {
        return (x, y);
    }
    // 保护范围在屏幕上的位置是「窗口原点 + 本地偏移」，把它夹进工作区即可反解出原点范围。
    let min_x = area_left - guard_left;
    let max_x = (area_left + area_width - guard_width - guard_left).max(min_x);
    let min_y = area_top - guard_top;
    let max_y = (area_top + area_height - guard_height - guard_top).max(min_y);
    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

/// 颜色强调：只有当前行（或换行瞬间正在过渡的那一行）才染上高亮色。
///
/// `lyric_fade` 的取值范围是 ±3 行，直接拿它插值颜色会让好几行一起泛绿；
/// 字号与整体透明度继续用平滑的 `lyric_fade`，颜色则用这条陡得多的曲线。
pub(crate) fn color_emphasis(emphasis: f32) -> f32 {
    ((emphasis - 0.86) / 0.14).clamp(0.0, 1.0)
}

/// 在两个 RGB 颜色之间按强度线性插值，用于普通行 -> 当前行的连续过渡。
fn mix_rgb(from: u32, to: u32, amount: f32) -> u32 {
    let amount = amount.clamp(0.0, 1.0);
    let channel = |shift: u32| -> u32 {
        let from = ((from >> shift) & 0xFF) as f32;
        let to = ((to >> shift) & 0xFF) as f32;
        ((from + (to - from) * amount).round() as u32 & 0xFF) << shift
    };
    channel(16) | channel(8) | channel(0)
}

fn finite_or(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LyricWord {
    pub start: u64,
    pub end: u64,
    pub length: usize,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LyricLine {
    #[serde(default)]
    pub words: Vec<LyricWord>,
    pub time_ms: u64,
    pub text: String,
    /// 音乐平台提供的逐行译文。
    /// 是否显示由设置决定。
    pub translation: Option<String>,
}

/// Returns the continuously revealed width of a lyric line at karaoke progress.
pub(crate) fn karaoke_reveal_width(line_width: f32, progress: f32) -> f32 {
    if !line_width.is_finite() || line_width <= 0.0 {
        return 0.0;
    }

    let progress = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    line_width * progress
}

impl LyricLine {
    pub fn progress(&self, now: u64, next: u64) -> f32 {
        if self.words.is_empty() {
            return lyric_line_progress(now, self.time_ms, next);
        }
        let mut count = 0.;
        for w in &self.words {
            if w.start > now {
                break;
            }
            count += w.length as f32 * lyric_line_progress(now, w.start, w.end);
        }
        (count / self.text.chars().count().max(1) as f32).clamp(0., 1.)
    }
    fn timed(time: u64, raw: &str, translation: Option<String>) -> Self {
        static TAG: OnceLock<Regex> = OnceLock::new();
        let tag = TAG.get_or_init(|| {
            Regex::new(r"<(?:(\d{1,3}):(\d{2})[.:](\d{1,3})|(\d{1,9}),(\d{1,9}),\d+)>").unwrap()
        });
        let mut line = Self::new(time, tag.replace_all(raw, "").trim().into(), translation);
        let stamps = tag
            .captures_iter(raw)
            .map(|m| {
                let pos = m.get(0).unwrap();
                let num = |i| {
                    m.get(i)
                        .and_then(|v| v.as_str().parse::<u64>().ok())
                        .unwrap_or(0)
                };
                let start = if m.get(4).is_some() {
                    time.saturating_add(num(4))
                } else {
                    num(1) * 60000 + num(2) * 1000 + num(3) * 10u64.pow(3 - m[3].len() as u32)
                };
                (pos, start, num(5))
            })
            .collect::<Vec<_>>();
        for (i, (pos, start, duration)) in stamps.iter().enumerate() {
            let next = stamps.get(i + 1);
            let length = raw[pos.end()..next.map_or(raw.len(), |v| v.0.start())]
                .chars()
                .count();
            if length == 0 {
                continue;
            }
            let end = if *duration > 0 {
                start.saturating_add(*duration)
            } else {
                next.map_or(start.saturating_add(500), |v| v.1)
            };
            line.words.push(LyricWord {
                start: *start,
                end,
                length,
            });
        }
        line
    }

    fn new(time_ms: u64, text: String, translation: Option<String>) -> Self {
        Self {
            time_ms,
            text,
            translation,
            words: vec![],
        }
    }
}

const TRANSLATION_TOLERANCE_MS: u64 = 500;

/// 一行翻译是否值得展示：空串、纯符号占位（例如 QQ 翻译里的 `//`）都跳过。
fn usable_translation(text: &str) -> Option<&str> {
    let text = text.trim();
    if text.is_empty() || !text.chars().any(char::is_alphanumeric) {
        return None;
    }
    Some(text)
}

/// 解析歌词，并把逐行翻译合并到对应时间戳的歌词上。
///
/// 翻译未必与原文时间戳完全一致，所以：
/// 1. 先在同一行容差 [`TRANSLATION_TOLERANCE_MS`] 内按最近时间戳配对，差值小者优先
///    （完全相同的时间戳差值最小，因此一定优先），每个翻译行只会用一次；
/// 2. 若两边行数相同、仍有剩余行，则按行序一一配对，避免整段错位时全军覆没；
/// 3. 翻译与原文完全相同、空串或纯符号占位都会被忽略。
pub fn parse_lrc_with_translation(content: &str, translation: &str) -> Vec<LyricLine> {
    let mut lines = parse_lrc_lines(content);
    if lines.is_empty() || translation.trim().is_empty() {
        return lines;
    }
    let mut translated = parse_lrc_lines(translation);
    if translated.is_empty() {
        return lines;
    }
    translated.sort_by_key(|line| line.time_ms);

    let mut used = vec![false; translated.len()];
    let mut paired = vec![false; lines.len()];

    // 就近配对：把容差内所有候选按差值排序后贪心取用，差值最小的先落位。
    let mut candidates = Vec::new();
    for (line_index, line) in lines.iter().enumerate() {
        for (translation_index, candidate) in translated.iter().enumerate() {
            let diff = candidate.time_ms.abs_diff(line.time_ms);
            if diff <= TRANSLATION_TOLERANCE_MS {
                candidates.push((diff, line_index, translation_index));
            }
        }
    }
    candidates.sort_unstable();
    for (_, line_index, translation_index) in candidates {
        if used[translation_index] || paired[line_index] {
            continue;
        }
        used[translation_index] = true;
        paired[line_index] = true;
        if let Some(text) = usable_translation(&translated[translation_index].text) {
            if text != lines[line_index].text.trim() {
                lines[line_index].translation = Some(text.to_owned());
            }
        }
    }

    // 时间戳整体错位时（两边行数一致）退化为按行序配对。
    let leftover_lines: Vec<usize> = (0..lines.len()).filter(|index| !paired[*index]).collect();
    let leftover_translations: Vec<usize> = (0..translated.len())
        .filter(|index| !used[*index])
        .collect();
    if !leftover_lines.is_empty() && leftover_lines.len() == leftover_translations.len() {
        for (&line_index, &translation_index) in leftover_lines.iter().zip(&leftover_translations) {
            if let Some(text) = usable_translation(&translated[translation_index].text) {
                if text != lines[line_index].text.trim() {
                    lines[line_index].translation = Some(text.to_owned());
                }
            }
        }
    }

    lines.sort_by_key(|line| line.time_ms);
    lines
}

fn parse_lrc_lines(content: &str) -> Vec<LyricLine> {
    static TIMESTAMP: OnceLock<Regex> = OnceLock::new();
    let timestamp = TIMESTAMP.get_or_init(|| {
        Regex::new(r"\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\]").expect("valid LRC timestamp regex")
    });

    let mut lines = Vec::new();
    for raw_line in content.lines() {
        let matches: Vec<_> = timestamp.captures_iter(raw_line).collect();
        if matches.is_empty() {
            continue;
        }
        let text = timestamp.replace_all(raw_line, "").trim().to_owned();
        if text.is_empty() {
            continue;
        }
        for captures in matches {
            let minutes = captures
                .get(1)
                .and_then(|value| value.as_str().parse::<u64>().ok())
                .unwrap_or(0);
            let seconds = captures
                .get(2)
                .and_then(|value| value.as_str().parse::<u64>().ok())
                .unwrap_or(0);
            let fraction = captures.get(3).map(|value| value.as_str()).unwrap_or("");
            let milliseconds = match fraction.len() {
                0 => 0,
                1 => fraction.parse::<u64>().unwrap_or(0) * 100,
                2 => fraction.parse::<u64>().unwrap_or(0) * 10,
                _ => fraction
                    .get(..3)
                    .and_then(|value| value.parse::<u64>().ok())
                    .unwrap_or(0),
            };
            lines.push(LyricLine::timed(
                Duration::from_secs(minutes * 60 + seconds).as_millis() as u64 + milliseconds,
                &text,
                None,
            ));
        }
    }
    lines.sort_by_key(|line| line.time_ms);
    lines
}

pub fn fetch_lyrics(track: &Track, use_proxy: bool) -> Result<Vec<LyricLine>, String> {
    if track.source == TrackSource::WebDav {
        let content = crate::network::media(track, "lyrics")?;
        let lines = parse_lrc_lines(&content);
        if lines.is_empty() && content.contains(",") {
            return parse_kugou_krc_text(&content);
        }
        return Ok(lines);
    }
    if track.source == TrackSource::Local {
        return Ok(Vec::new());
    }
    if matches!(track.source, TrackSource::Mg | TrackSource::Custom) {
        return fetch_matching_platform_lyrics(track, use_proxy);
    }

    let mut lines = fetch_platform_lyrics(track, use_proxy)?;
    if !lines.is_empty() && lines.iter().all(|line| lyric_translation(line).is_some()) {
        return Ok(lines);
    }

    let candidate_lines = fetch_matching_platform_lyrics_for_source(track, use_proxy);
    if lines.is_empty() {
        return Ok(merge_matching_platform_lyrics(candidate_lines));
    }

    for candidate_lines in candidate_lines {
        merge_missing_platform_translations(&mut lines, &candidate_lines);
        if lines.iter().all(|line| lyric_translation(line).is_some()) {
            break;
        }
    }
    Ok(lines)
}

fn fetch_platform_lyrics(track: &Track, use_proxy: bool) -> Result<Vec<LyricLine>, String> {
    let source_id = track
        .source_id
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(&track.id);
    let source_id = source_id
        .trim()
        .trim_start_matches("kw-")
        .trim_start_matches("kg-")
        .trim_start_matches("tx-")
        .trim_start_matches("wy-")
        .trim_start_matches("MUSIC_");

    let lines = match track.source {
        TrackSource::Kw => load_kuwo(source_id, use_proxy)?,
        TrackSource::Kg => load_kugou(source_id, use_proxy)?,
        TrackSource::Tx => load_qq(source_id, use_proxy)?,
        TrackSource::Wy => load_netease(source_id, use_proxy)?,
        TrackSource::WebDav | TrackSource::Local | TrackSource::Mg | TrackSource::Custom => {
            Vec::new()
        }
    };
    let mut lines = lines;
    lines.retain(|line| !line.text.trim().is_empty());
    lines.sort_by_key(|line| line.time_ms);
    Ok(lines)
}

fn fetch_matching_platform_lyrics(
    track: &Track,
    use_proxy: bool,
) -> Result<Vec<LyricLine>, String> {
    Ok(merge_matching_platform_lyrics(
        fetch_matching_platform_lyrics_for_source(track, use_proxy),
    ))
}

fn merge_matching_platform_lyrics(mut results: Vec<Vec<LyricLine>>) -> Vec<LyricLine> {
    let Some(primary_index) = results
        .iter()
        .enumerate()
        .max_by_key(|(_, lines)| {
            (
                lines.len(),
                lines
                    .iter()
                    .filter(|line| lyric_translation(line).is_some())
                    .count(),
            )
        })
        .map(|(index, _)| index)
    else {
        return Vec::new();
    };

    let mut primary = results.swap_remove(primary_index);
    for candidate in results {
        merge_missing_platform_translations(&mut primary, &candidate);
    }
    primary
}

fn fetch_matching_platform_lyrics_for_source(
    track: &Track,
    use_proxy: bool,
) -> Vec<Vec<LyricLine>> {
    let title = normalize_lyric_match_text(&track.title);
    if title.is_empty() {
        return Vec::new();
    }
    let query = if track.artist.trim().is_empty() {
        track.title.clone()
    } else {
        format!("{} {}", track.title, track.artist)
    };
    let channels = OnlineSearchChannel::ALL;
    let mut candidates = std::thread::scope(|scope| {
        let query = query.as_str();
        let requests = channels.map(|channel| {
            scope.spawn(move || {
                let candidates = search_online_with_proxy(query, channel, 10, use_proxy).ok()?;
                Some(matching_lyric_candidates(track, candidates))
            })
        });
        requests
            .into_iter()
            .filter_map(|request| request.join().ok().flatten())
            .flatten()
            .collect::<Vec<_>>()
    });
    candidates.dedup_by(|left, right| left.source == right.source && left.id == right.id);
    candidates.retain(|candidate| candidate.source != track.source);
    let results = std::thread::scope(|scope| {
        let requests = candidates
            .iter()
            .cloned()
            .map(|candidate| scope.spawn(move || fetch_platform_lyrics(&candidate, use_proxy)));
        requests
            .filter_map(|request| request.join().ok()?.ok())
            .filter(|lines| !lines.is_empty())
            .collect::<Vec<_>>()
    });
    results
}

fn lyric_translation(line: &LyricLine) -> Option<&str> {
    usable_translation(line.translation.as_deref()?)
        .filter(|translation| *translation != line.text.trim())
}

fn merge_missing_platform_translations(lines: &mut [LyricLine], candidates: &[LyricLine]) -> usize {
    let mut pairs = Vec::new();
    for (line_index, line) in lines.iter().enumerate() {
        if lyric_translation(line).is_some() {
            continue;
        }
        let normalized_text = normalize_lyric_match_text(&line.text);
        for (candidate_index, candidate) in candidates.iter().enumerate() {
            if lyric_translation(candidate).is_none() {
                continue;
            }
            let same_text = !normalized_text.is_empty()
                && normalized_text == normalize_lyric_match_text(&candidate.text);
            if same_text {
                pairs.push((
                    line.time_ms.abs_diff(candidate.time_ms),
                    line_index,
                    candidate_index,
                ));
            }
        }
    }
    pairs.sort_unstable();

    let mut used_lines = vec![false; lines.len()];
    let mut used_candidates = vec![false; candidates.len()];
    let mut merged = 0;
    for (_, line_index, candidate_index) in pairs {
        if used_lines[line_index] || used_candidates[candidate_index] {
            continue;
        }
        let Some(translation) = lyric_translation(&candidates[candidate_index]) else {
            continue;
        };
        lines[line_index].translation = Some(translation.to_owned());
        used_lines[line_index] = true;
        used_candidates[candidate_index] = true;
        merged += 1;
    }

    merged
}

fn matches_lyric_track(original: &Track, candidate: &Track) -> bool {
    if original.duration_ms > 0
        && candidate.duration_ms > 0
        && original.duration_ms.abs_diff(candidate.duration_ms) > 16_000
    {
        return false;
    }
    let original_title = normalize_lyric_match_text(&original.title);
    let candidate_title = normalize_lyric_match_text(&candidate.title);
    if original_title != candidate_title {
        return false;
    }

    let original_artist = normalize_lyric_match_text(&original.artist);
    let candidate_artist = normalize_lyric_match_text(&candidate.artist);
    original_artist.is_empty()
        || candidate_artist.is_empty()
        || original_artist == candidate_artist
        || original_artist.contains(&candidate_artist)
        || candidate_artist.contains(&original_artist)
}

fn matching_lyric_candidates(original: &Track, candidates: Vec<Track>) -> Vec<Track> {
    candidates
        .into_iter()
        .filter(|candidate| matches_lyric_track(original, candidate))
        .take(LYRIC_MATCH_CANDIDATES_PER_PLATFORM)
        .collect()
}

fn normalize_lyric_match_text(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn load_kuwo(source_id: &str, use_proxy: bool) -> Result<Vec<LyricLine>, String> {
    let value = get_json(
        "https://www.kuwo.cn/openapi/v1/www/lyric/getlyric",
        &[("musicId", source_id)],
        "https://www.kuwo.cn/",
        use_proxy,
    )?;
    Ok(parse_kuwo_lyrics(&value))
}

fn parse_kuwo_lyrics(value: &Value) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    if let Some(values) = value.pointer("/data/lrclist").and_then(Value::as_array) {
        for value in values {
            let Some(time_ms) = value.get("time").and_then(number_as_millis) else {
                continue;
            };
            let Some(lyric_text) = text(value.get("lineLyric")) else {
                continue;
            };
            let translation = text(value.get("translateLyric"))
                .or_else(|| text(value.get("translation")))
                .filter(|translation| {
                    usable_translation(translation).is_some()
                        && translation.trim() != lyric_text.trim()
                });
            lines.push(LyricLine::new(time_ms, lyric_text, translation));
        }
    }
    lines
}

fn load_kugou(source_id: &str, use_proxy: bool) -> Result<Vec<LyricLine>, String> {
    let search = get_json(
        "https://lyrics.kugou.com/search",
        &[
            ("ver", "1"),
            ("man", "yes"),
            ("client", "pc"),
            ("hash", source_id),
        ],
        "https://www.kugou.com/",
        use_proxy,
    )?;
    let Some(candidate) = search
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|values| values.first())
    else {
        return Ok(Vec::new());
    };
    let Some(id) = candidate.get("id").and_then(|value| text(Some(value))) else {
        return Ok(Vec::new());
    };
    let Some(access_key) = text(candidate.get("accesskey")) else {
        return Ok(Vec::new());
    };
    let download = get_json(
        "https://lyrics.kugou.com/download",
        &[
            ("ver", "1"),
            ("client", "pc"),
            ("id", &id),
            ("accesskey", &access_key),
            // 酷狗的逐行翻译只随 KRC 返回，LRC 的 trans_content 在不少歌曲上为空。
            ("fmt", "krc"),
            ("charset", "utf8"),
        ],
        "https://www.kugou.com/",
        use_proxy,
    );

    match download.and_then(|value| parse_kugou_lyrics(&value)) {
        Ok(lines) if !lines.is_empty() => Ok(lines),
        Ok(_) | Err(_) => {
            // 旧歌曲或接口降级时仍尝试普通 LRC，兼容 trans_content 字段。
            let download = get_json(
                "https://lyrics.kugou.com/download",
                &[
                    ("ver", "1"),
                    ("client", "pc"),
                    ("id", &id),
                    ("accesskey", &access_key),
                    ("fmt", "lrc"),
                    ("charset", "utf8"),
                ],
                "https://www.kugou.com/",
                use_proxy,
            )?;
            parse_kugou_lyrics(&download)
        }
    }
}

fn parse_kugou_lyrics(download: &Value) -> Result<Vec<LyricLine>, String> {
    let Some(content) = text(download.get("content")) else {
        return Ok(Vec::new());
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(content)
        .map_err(|error| format!("酷狗歌词解码失败：{error}"))?;

    // KRC 以 `krc1`/`krc18` 开头，正文经过固定 XOR 后再用 zlib 压缩。
    // 翻译轨道位于解压文本的 `[language:<base64 JSON>]` 标签中。
    if bytes.starts_with(b"krc1") {
        return parse_kugou_krc(&bytes);
    }

    let lyrics = String::from_utf8_lossy(&bytes);
    let translation = text(download.get("trans_content"))
        .and_then(|content| {
            base64::engine::general_purpose::STANDARD
                .decode(content)
                .ok()
        })
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    Ok(parse_lrc_with_translation(&lyrics, &translation))
}

const KUGOU_KRC_KEY: [u8; 16] = [
    0x40, 0x47, 0x61, 0x77, 0x5E, 0x32, 0x74, 0x47, 0x51, 0x36, 0x31, 0x2D, 0xCE, 0xD2, 0x6E, 0x69,
];

fn parse_kugou_krc(bytes: &[u8]) -> Result<Vec<LyricLine>, String> {
    if bytes.len() <= 4 {
        return Err("酷狗 KRC 内容为空".to_owned());
    }

    let mut compressed = bytes[4..].to_vec();
    for (index, byte) in compressed.iter_mut().enumerate() {
        *byte ^= KUGOU_KRC_KEY[index % KUGOU_KRC_KEY.len()];
    }

    let mut decoder = ZlibDecoder::new(compressed.as_slice());
    let mut plain = Vec::new();
    decoder
        .read_to_end(&mut plain)
        .map_err(|error| format!("酷狗 KRC 解压失败：{error}"))?;
    let plain = String::from_utf8_lossy(&plain);

    parse_kugou_krc_text(&plain)
}

fn parse_kugou_krc_text(content: &str) -> Result<Vec<LyricLine>, String> {
    static WORD_TAG: OnceLock<Regex> = OnceLock::new();
    let word_tag = WORD_TAG.get_or_init(|| {
        Regex::new(r"(?:\[\d+,\d+\])?<\d+,\d+,\d+>").expect("valid Kugou KRC word tag regex")
    });

    let mut raw_lines = Vec::new();
    let mut language = None;
    for raw_line in content.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}').trim_start();
        if let Some(encoded) = line
            .strip_prefix("[language:")
            .and_then(|value| value.strip_suffix(']'))
        {
            language = Some(encoded.trim());
            continue;
        }

        let Some((timing, words)) = line.strip_prefix('[').and_then(|s| s.split_once(']')) else {
            continue;
        };
        let Some((start, duration)) = timing.split_once(',') else {
            continue;
        };
        let (Ok(start), Ok(_duration)) = (start.parse::<u64>(), duration.parse::<u64>()) else {
            continue;
        };
        let text = word_tag.replace_all(words, "").trim().to_owned();
        raw_lines.push((start, text, words));
    }

    let translations = language
        .and_then(parse_kugou_translation_track)
        .unwrap_or_default();

    let lines = raw_lines
        .into_iter()
        .enumerate()
        .filter_map(|(index, (time_ms, text, words))| {
            if text.is_empty() {
                return None;
            }
            let translation = translations
                .get(index)
                .and_then(|value| usable_translation(value))
                .filter(|value| *value != text.trim())
                .map(str::to_owned);
            Some(LyricLine::timed(time_ms, words, translation))
        })
        .collect();

    Ok(lines)
}

fn parse_kugou_translation_track(encoded: &str) -> Option<Vec<String>> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    let languages = value.get("content")?.as_array()?;

    let track = languages.iter().find(|language| {
        let is_line_translation = language
            .get("type")
            .and_then(|value| value.as_i64().or_else(|| value.as_str()?.parse().ok()))
            == Some(1);
        let language_name = language
            .get("language")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        is_line_translation
            || matches!(
                language_name.as_str(),
                "translation" | "translate" | "trans" | "zh" | "zh-cn" | "cn"
            )
    })?;

    track
        .get("lyricContent")?
        .as_array()?
        .iter()
        .map(|line| match line {
            Value::String(value) => Some(value.clone()),
            Value::Array(words) => words.first().and_then(Value::as_str).map(str::to_owned),
            _ => None,
        })
        .collect()
}

fn load_qq(source_id: &str, use_proxy: bool) -> Result<Vec<LyricLine>, String> {
    // 旧接口 fcg_query_lyric_new.fcg 现在始终返回空的 trans，翻译只能从
    // musicu.fcg 拿：crypt=0 时它返回 base64 编码的明文 LRC（正文 + 翻译）。
    let request = serde_json::json!({
        "comm": { "ct": 24, "cv": 0 },
        "lyric": {
            "method": "GetPlayLyricInfo",
            "module": "music.musichallSong.PlayLyricInfo",
            "param": {
                "songMID": source_id,
                "format": "json",
                "nobase64": 1,
                "profit": 1,
                "crypt": 0,
                "qrc": 0,
                "trans": 1,
            },
        },
    });
    if let Ok(value) = post_json(
        "https://u.y.qq.com/cgi-bin/musicu.fcg",
        &request,
        "https://y.qq.com/",
        use_proxy,
    ) {
        let data = value.pointer("/lyric/data");
        let lyrics = data
            .and_then(|data| decode_qq_lyric(data.get("lyric")))
            .unwrap_or_default();
        if !lyrics.trim().is_empty() {
            let translation = data
                .and_then(|data| decode_qq_lyric(data.get("trans")))
                .unwrap_or_default();
            return Ok(parse_lrc_with_translation(&lyrics, &translation));
        }
    }
    load_qq_legacy(source_id, use_proxy)
}

/// 旧版 QQ 歌词接口：只有正文、没有 `trans`，作为 musicu 失败时的兜底。
fn load_qq_legacy(source_id: &str, use_proxy: bool) -> Result<Vec<LyricLine>, String> {
    let value = get_json(
        "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg",
        &[
            ("songmid", source_id),
            ("format", "json"),
            ("nobase64", "1"),
        ],
        "https://y.qq.com/",
        use_proxy,
    )?;
    let lyrics = text(value.get("lyric")).unwrap_or_default();
    let translation = text(value.get("trans")).unwrap_or_default();
    Ok(parse_lrc_with_translation(&lyrics, &translation))
}

/// QQ 的 musicu 接口返回 base64 编码的 LRC；若已经是明文则原样返回。
fn decode_qq_lyric(value: Option<&Value>) -> Option<String> {
    let raw = match value? {
        Value::String(value) => value.trim(),
        _ => return None,
    };
    if raw.is_empty() {
        return None;
    }
    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(raw) {
        if let Ok(decoded) = String::from_utf8(bytes) {
            if decoded.trim_start().starts_with('[') {
                return Some(decoded);
            }
        }
    }
    Some(raw.to_owned())
}

fn load_netease(source_id: &str, use_proxy: bool) -> Result<Vec<LyricLine>, String> {
    let value = get_json(
        "https://music.163.com/api/song/lyric",
        &[("id", source_id), ("lv", "-1"), ("kv", "-1"), ("tv", "-1")],
        "https://music.163.com/",
        use_proxy,
    )?;
    let lyrics = value
        .pointer("/lrc/lyric")
        .and_then(|value| text(Some(value)))
        .unwrap_or_default();
    let translation = value
        .pointer("/tlyric/lyric")
        .and_then(|value| text(Some(value)))
        .unwrap_or_default();
    Ok(parse_lrc_with_translation(&lyrics, &translation))
}

/// 平台歌词请求共用的 HTTP 客户端（含连接/读写超时与可选代理）。
fn http_agent(use_proxy: bool) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(8))
        .timeout_write(Duration::from_secs(8))
        .try_proxy_from_env(use_proxy)
        .build()
}

fn get_json(
    endpoint: &str,
    params: &[(&str, &str)],
    referer: &str,
    use_proxy: bool,
) -> Result<Value, String> {
    let request = |proxy| get_json_once(endpoint, params, referer, proxy);
    let body = match request(use_proxy) {
        Ok(body) => body,
        Err(proxy_error) if use_proxy => request(false).map_err(|direct_error| {
            format!("代理请求失败：{proxy_error}；直连失败：{direct_error}")
        })?,
        Err(error) => return Err(error),
    };
    serde_json::from_str(body.trim_start_matches('\u{feff}'))
        .map_err(|error| format!("歌词数据解析失败：{error}"))
}

fn get_json_once(
    endpoint: &str,
    params: &[(&str, &str)],
    referer: &str,
    use_proxy: bool,
) -> Result<String, String> {
    let agent = http_agent(use_proxy);
    let mut request = agent.get(endpoint);
    for (key, value) in params {
        request = request.query(key, value);
    }
    let response = request
        .set("Accept", "application/json")
        .set("User-Agent", "WCMusic/1.0")
        .set("Referer", referer)
        .call()
        .map_err(|error| format!("歌词请求失败：{error}"))?;
    read_lyrics_response(response)
}

fn read_lyrics_response(response: ureq::Response) -> Result<String, String> {
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(LYRICS_MAX_RESPONSE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("歌词读取失败：{error}"))?;
    if bytes.len() as u64 > LYRICS_MAX_RESPONSE_BYTES {
        return Err("歌词响应超过 8 MB 限制".to_owned());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn post_json(
    endpoint: &str,
    payload: &Value,
    referer: &str,
    use_proxy: bool,
) -> Result<Value, String> {
    let request = |proxy| post_json_once(endpoint, payload, referer, proxy);
    let body = match request(use_proxy) {
        Ok(body) => body,
        Err(proxy_error) if use_proxy => request(false).map_err(|direct_error| {
            format!("代理请求失败：{proxy_error}；直连失败：{direct_error}")
        })?,
        Err(error) => return Err(error),
    };
    serde_json::from_str(body.trim_start_matches('\u{feff}'))
        .map_err(|error| format!("歌词数据解析失败：{error}"))
}

fn post_json_once(
    endpoint: &str,
    payload: &Value,
    referer: &str,
    use_proxy: bool,
) -> Result<String, String> {
    let agent = http_agent(use_proxy);
    let payload =
        serde_json::to_string(payload).map_err(|error| format!("歌词请求编码失败：{error}"))?;
    let response = agent
        .post(endpoint)
        .set("Accept", "application/json")
        .set("Content-Type", "application/json")
        .set("User-Agent", "WCMusic/1.0")
        .set("Referer", referer)
        .send_string(&payload)
        .map_err(|error| format!("歌词请求失败：{error}"))?;
    read_lyrics_response(response)
}

fn text(value: Option<&Value>) -> Option<String> {
    let value = match value? {
        Value::String(value) => value.trim().to_owned(),
        Value::Number(value) => value.to_string(),
        _ => return None,
    };
    (!value.is_empty()).then_some(value)
}

fn number_as_millis(value: &Value) -> Option<u64> {
    let seconds = match value {
        Value::Number(value) => value.as_f64()?,
        Value::String(value) => value.parse::<f64>().ok()?,
        _ => return None,
    };
    Some((seconds * 1000.0).round().max(0.0) as u64)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LyricsAlignment {
    Left,
    Center,
    Right,
}

impl LyricsAlignment {
    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "左对齐",
            Self::Center => "居中",
            Self::Right => "右对齐",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Left => Self::Center,
            Self::Center => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LyricsAnimation {
    /// 直接切换。
    Off,
    /// 上下滚动，LX Music 的默认动画。
    /// 旧设置中的 scale 会迁移到上下滚动。
    #[serde(alias = "scale")]
    Slide,
}

impl LyricsAnimation {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "无动画",
            Self::Slide => "上下滚动",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Slide,
            Self::Slide => Self::Off,
        }
    }
}

/// 桌面歌词的外观与交互设置，全部持久化。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LyricsStyle {
    pub font_family: String,
    pub font_size: f32,
    pub font_weight: f32,
    /// 未播放文本颜色。
    pub text_color: u32,
    /// 未播放文本颜色的不透明度。
    pub text_alpha: f32,
    /// 已播放（从左向右平滑填充）颜色。
    pub highlight_color: u32,
    /// 已播放颜色的不透明度。
    pub highlight_alpha: f32,
    pub stroke_color: u32,
    /// 描边颜色的不透明度。
    pub stroke_alpha: f32,
    pub stroke_width: f32,
    /// 整体不透明度。
    pub opacity: f32,
    pub background_color: u32,
    /// 0 表示完全透明，也就是 LX Music 默认的无背景样式。
    pub background_opacity: f32,
    pub alignment: LyricsAlignment,
    /// 单行模式：只显示当前行。
    pub single_line: bool,
    pub show_translation: bool,
    pub karaoke: bool,
    pub animation: LyricsAnimation,
    pub always_on_top: bool,
    /// 锁定后歌词窗口鼠标穿透，点击会落到下层窗口。
    pub locked: bool,
    /// 是否允许把歌词窗口拖出屏幕。关闭时拖动会被限制在工作区内，避免拖丢。
    pub allow_offscreen: bool,
    pub hide_when_paused: bool,
    /// 歌词偏移，正数表示歌词提前。
    pub offset_ms: i64,
    pub window_x: Option<f32>,
    pub window_y: Option<f32>,
    pub window_width: f32,
    pub window_height: f32,
}

impl Default for LyricsStyle {
    fn default() -> Self {
        Self {
            font_family: FONT_FAMILIES[0].to_owned(),
            font_size: 28.0,
            font_weight: 700.0,
            text_color: TEXT_COLORS[0],
            text_alpha: 1.0,
            highlight_color: HIGHLIGHT_COLORS[0],
            highlight_alpha: 1.0,
            stroke_color: 0x000000,
            stroke_alpha: 1.0,
            // 默认不描边：白字直接压在桌面上，最接近 LX Music 的观感。
            stroke_width: 0.0,
            opacity: 1.0,
            background_color: 0x101014,
            background_opacity: 0.0,
            alignment: LyricsAlignment::Center,
            single_line: false,
            show_translation: true,
            karaoke: true,
            animation: LyricsAnimation::Slide,
            always_on_top: true,
            locked: true,
            // 默认不允许拖出屏幕：歌词窗口拖丢之后很难找回来。
            allow_offscreen: false,
            hide_when_paused: false,
            offset_ms: 0,
            window_x: None,
            window_y: None,
            window_width: 980.0,
            window_height: 420.0,
        }
    }
}

impl LyricsStyle {
    /// 修复磁盘上可能被改坏的数值，避免出现不可读或越界的歌词窗口。
    pub fn clamp(&mut self) {
        if self.font_family.trim().is_empty() {
            self.font_family = FONT_FAMILIES[0].to_owned();
        }
        self.font_size = finite_or(self.font_size, 16.0, 96.0, 36.0);
        self.font_weight = finite_or(self.font_weight, 100.0, 900.0, 700.0);
        self.text_alpha = finite_or(self.text_alpha, 0.0, 1.0, 1.0);
        self.highlight_alpha = finite_or(self.highlight_alpha, 0.0, 1.0, 1.0);
        self.stroke_alpha = finite_or(self.stroke_alpha, 0.0, 1.0, 1.0);
        self.stroke_width = finite_or(self.stroke_width, 0.0, 4.0, 1.0);
        self.opacity = finite_or(self.opacity, 0.25, 1.0, 1.0);
        self.background_opacity = finite_or(self.background_opacity, 0.0, 1.0, 0.0);
        self.offset_ms = self.offset_ms.clamp(-30_000, 30_000);
        self.window_width = finite_or(self.window_width, 360.0, 4000.0, 980.0);
        self.window_height = finite_or(self.window_height, 120.0, 720.0, 420.0);
        if self.window_x.is_some_and(|value| !value.is_finite()) {
            self.window_x = None;
        }
        if self.window_y.is_some_and(|value| !value.is_finite()) {
            self.window_y = None;
        }
    }

    pub fn stroke_label(&self) -> &'static str {
        STROKE_PRESETS
            .iter()
            .find(|(width, _)| (*width - self.stroke_width).abs() < 0.05)
            .map(|(_, label)| *label)
            .unwrap_or("自定义")
    }

    pub fn background_label(&self) -> &'static str {
        BACKGROUND_PRESETS
            .iter()
            .find(|(opacity, _)| (*opacity - self.background_opacity).abs() < 0.02)
            .map(|(_, label)| *label)
            .unwrap_or("自定义")
    }

    pub fn text_color_label(&self) -> String {
        hex_label(self.text_color)
    }

    pub fn highlight_color_label(&self) -> String {
        hex_label(self.highlight_color)
    }

    pub fn stroke_color_label(&self) -> String {
        hex_label(self.stroke_color)
    }

    /// 保留旧版「点击循环」入口，歌词工具条/托盘等旧调用点仍在用。
    #[allow(dead_code)]
    pub fn next_text_color(&mut self) {
        self.text_color = next_palette_color(&TEXT_COLORS, self.text_color);
    }

    /// 保留旧版「点击循环」入口，歌词工具条/托盘等旧调用点仍在用。
    #[allow(dead_code)]
    pub fn next_highlight_color(&mut self) {
        self.highlight_color = next_palette_color(&HIGHLIGHT_COLORS, self.highlight_color);
    }

    pub fn next_stroke_color(&mut self) {
        self.stroke_color = next_palette_color(&STROKE_COLORS, self.stroke_color);
    }

    pub fn next_stroke_width(&mut self) {
        let index = STROKE_PRESETS
            .iter()
            .position(|(width, _)| (*width - self.stroke_width).abs() < 0.05)
            .unwrap_or(0);
        self.stroke_width = STROKE_PRESETS[(index + 1) % STROKE_PRESETS.len()].0;
    }

    pub fn next_background(&mut self) {
        let index = BACKGROUND_PRESETS
            .iter()
            .position(|(opacity, _)| (*opacity - self.background_opacity).abs() < 0.02)
            .unwrap_or(0);
        self.background_opacity = BACKGROUND_PRESETS[(index + 1) % BACKGROUND_PRESETS.len()].0;
    }

    /// 保留旧版「点击循环」入口，主设置页已改用字体选择器。
    #[allow(dead_code)]
    pub fn next_font_family(&mut self) {
        let index = FONT_FAMILIES
            .iter()
            .position(|family| *family == self.font_family)
            .unwrap_or(0);
        self.font_family = FONT_FAMILIES[(index + 1) % FONT_FAMILIES.len()].to_owned();
    }
}

fn next_palette_color(palette: &[u32], current: u32) -> u32 {
    let index = palette
        .iter()
        .position(|color| *color == current)
        .unwrap_or(usize::MAX);
    match index {
        usize::MAX => palette[0],
        index => palette[(index + 1) % palette.len()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn karaoke_reveal_width_tracks_fractional_progress() {
        assert_eq!(karaoke_reveal_width(200.0, 0.0), 0.0);
        assert!((karaoke_reveal_width(200.0, 0.253) - 50.6).abs() < 0.001);
        assert_eq!(karaoke_reveal_width(200.0, 1.0), 200.0);
        assert_eq!(karaoke_reveal_width(200.0, 1.5), 200.0);
        assert_eq!(karaoke_reveal_width(200.0, f32::NAN), 0.0);
    }

    /// 桌面歌词的位置外推：补齐 250ms 回调之间的空档，但不能无限往前猜。
    #[test]
    fn position_is_extrapolated_between_callbacks() {
        // 播放中：按经过时间补齐，歌词才追得上音乐。
        assert_eq!(extrapolate_position_ms(1_000, true, 120), 1_120);
        // 暂停时保持采样值，不继续往前跑。
        assert_eq!(extrapolate_position_ms(1_000, false, 120), 1_000);
        // 超过上限说明位置回调断了（卡顿 / 挂起），最多补到上限。
        assert_eq!(extrapolate_position_ms(1_000, true, 10_000), 1_400);
        // 边界值本身不被截断。
        assert_eq!(extrapolate_position_ms(0, true, 400), 400);
    }

    #[test]
    fn karaoke_position_stays_aligned_with_audio_position() {
        assert_eq!(karaoke_position_ms(1_000, true), 1_000);
        assert_eq!(karaoke_position_ms(1_000, false), 1_000);
        assert_eq!(karaoke_position_ms(u64::MAX - 10, true), u64::MAX - 10);
    }

    #[test]
    fn karaoke_progress_uses_the_same_advanced_line_position() {
        assert_eq!(lyric_line_progress(1_000, 500, 1_500), 0.5);
        let displayed_position = karaoke_position_ms(1_000, true);
        assert_eq!(lyric_line_progress(displayed_position, 500, 1_500), 0.5);
        let line_end_position = karaoke_position_ms(1_500, true);
        assert_eq!(lyric_line_progress(line_end_position, 500, 1_500), 1.0);
        assert_eq!(lyric_line_progress(1_000, 500, 500), 0.0);
    }

    #[test]
    fn parses_standard_lrc_timestamps() {
        let lines =
            parse_lrc_with_translation("[00:01.25]第一句\n[00:03.500]第二句\n[01:02]第三句", "");

        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].time_ms, 1_250);
        assert_eq!(lines[0].text, "第一句");
        assert_eq!(lines[1].time_ms, 3_500);
        assert_eq!(lines[2].time_ms, 62_000);
    }

    #[test]
    fn parses_multiple_timestamps_on_one_line() {
        let lines = parse_lrc_with_translation("[00:01.00][00:05.00]重复歌词", "");

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].time_ms, 1_000);
        assert_eq!(lines[1].time_ms, 5_000);
        assert_eq!(lines[0].text, "重复歌词");
    }

    #[test]
    fn merges_translation_by_timestamp() {
        let lines = parse_lrc_with_translation(
            "[00:01.00]第一句\n[00:03.00]第二句",
            "[00:01.00]First line\n[00:03.00]Second line",
        );

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].translation.as_deref(), Some("First line"));
        assert_eq!(lines[1].translation.as_deref(), Some("Second line"));
    }

    #[test]
    fn merges_missing_platform_translations_by_lyric_text() {
        let mut primary = parse_lrc_with_translation(
            "[00:01.00]夢ならば\n[00:03.00]どれほどよかったでしょう\n[00:05.00]未だにあなたのことを夢にみる",
            "",
        );
        let alternate = parse_lrc_with_translation(
            "[00:01.20]夢ならば\n[00:03.20]どれほどよかったでしょう\n[00:05.20]未だにあなたのことを夢にみる",
            "[00:01.20]如果只是一场梦\n[00:03.20]那该有多好",
        );

        let merged = merge_missing_platform_translations(&mut primary, &alternate);

        assert_eq!(merged, 2);
        assert_eq!(primary[0].translation.as_deref(), Some("如果只是一场梦"));
        assert_eq!(primary[1].translation.as_deref(), Some("那该有多好"));
        assert_eq!(primary[2].translation, None);
    }

    #[test]
    fn does_not_merge_platform_translations_by_timestamp_alone() {
        let mut primary = parse_lrc_with_translation("[00:01.00]第一句", "");
        let alternate = parse_lrc_with_translation(
            "[00:01.10]完全不同的歌词",
            "[00:01.10]A translation for another lyric",
        );

        assert_eq!(
            merge_missing_platform_translations(&mut primary, &alternate),
            0
        );
        assert_eq!(primary[0].translation, None);
    }

    #[test]
    fn combines_translations_from_matching_platform_sources() {
        let complete_lyrics = parse_lrc_with_translation(
            "[00:01.00]First line!\n[00:03.00]Second line.\n[00:05.00]Third line",
            "",
        );
        let first_translation = parse_lrc_with_translation(
            "[00:01.00]First line\n[00:03.00]Second line\n[00:05.00]Third line",
            "[00:01.00]第一句",
        );
        let second_translation = parse_lrc_with_translation(
            "[00:01.00]First line\n[00:03.00]Second line\n[00:05.00]Third line",
            "[00:03.00]第二句\n[00:05.00]第三句",
        );

        let merged = merge_matching_platform_lyrics(vec![
            first_translation,
            complete_lyrics,
            second_translation,
        ]);

        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].translation.as_deref(), Some("第一句"));
        assert_eq!(merged[1].translation.as_deref(), Some("第二句"));
        assert_eq!(merged[2].translation.as_deref(), Some("第三句"));
    }

    #[test]
    fn matches_platform_lyrics_to_imported_track_by_title_and_artist() {
        let original = Track {
            id: "custom-1".to_owned(),
            title: "Lemon".to_owned(),
            artist: "米津玄師".to_owned(),
            album: String::new(),
            duration_ms: 0,
            uri: String::new(),
            artwork_uri: None,
            source: TrackSource::Custom,
            source_id: None,
            quality: None,
        };
        let candidate = Track {
            id: "platform-1".to_owned(),
            title: "Lemon".to_owned(),
            artist: "米津玄師".to_owned(),
            album: String::new(),
            duration_ms: 0,
            uri: String::new(),
            artwork_uri: None,
            source: TrackSource::Tx,
            source_id: Some("platform-1".to_owned()),
            quality: None,
        };

        assert!(matches_lyric_track(&original, &candidate));
    }

    #[test]
    fn rejects_platform_lyric_candidates_with_a_different_artist() {
        let original = Track {
            id: "mg-1".to_owned(),
            title: "Lemon".to_owned(),
            artist: "米津玄師".to_owned(),
            album: String::new(),
            duration_ms: 0,
            uri: String::new(),
            artwork_uri: None,
            source: TrackSource::Mg,
            source_id: None,
            quality: None,
        };
        let candidate = Track {
            id: "platform-2".to_owned(),
            title: "Lemon".to_owned(),
            artist: "別の歌手".to_owned(),
            album: String::new(),
            duration_ms: 0,
            uri: String::new(),
            artwork_uri: None,
            source: TrackSource::Wy,
            source_id: Some("platform-2".to_owned()),
            quality: None,
        };

        assert!(!matches_lyric_track(&original, &candidate));
    }

    #[test]
    fn keeps_multiple_matching_platform_candidates_for_translation_fallback() {
        let original = Track {
            id: "kg-original".to_owned(),
            title: "IVORY TOWER (feat. SennaRin)".to_owned(),
            artist: "澤野弘之、SennaRin".to_owned(),
            album: String::new(),
            duration_ms: 0,
            uri: String::new(),
            artwork_uri: None,
            source: TrackSource::Kg,
            source_id: Some("original-hash".to_owned()),
            quality: None,
        };
        let mut candidates = Vec::new();
        for (id, artist) in [
            ("wrong-artist", "別の歌手"),
            ("first-match", "澤野弘之 / SennaRin"),
            ("second-match", "澤野弘之、SennaRin"),
            ("third-match", "澤野弘之、SennaRin"),
            ("fourth-match", "澤野弘之、SennaRin"),
        ] {
            let mut candidate = Track::local(id, original.title.clone(), "");
            candidate.source = TrackSource::Tx;
            candidate.source_id = Some(id.to_owned());
            candidate.artist = artist.to_owned();
            candidates.push(candidate);
        }

        let matches = matching_lyric_candidates(&original, candidates);

        assert_eq!(matches.len(), LYRIC_MATCH_CANDIDATES_PER_PLATFORM);
        assert_eq!(matches[0].id, "first-match");
        assert_eq!(matches[1].id, "second-match");
        assert_eq!(matches[2].id, "third-match");
    }

    #[test]
    fn parses_translations_returned_with_kuwo_lyrics() {
        let response = serde_json::json!({
            "data": {
                "lrclist": [
                    { "time": 1.0, "lineLyric": "First line", "translateLyric": "第一句" },
                    { "time": 2.0, "lineLyric": "Second line", "translation": "第二句" },
                ]
            }
        });

        let lines = parse_kuwo_lyrics(&response);

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].translation.as_deref(), Some("第一句"));
        assert_eq!(lines[1].translation.as_deref(), Some("第二句"));
    }

    #[test]
    fn parses_translations_returned_with_kugou_lyrics() {
        let lyrics = base64::engine::general_purpose::STANDARD
            .encode("[00:01.00]First line\n[00:03.00]Second line");
        let translation =
            base64::engine::general_purpose::STANDARD.encode("[00:01.10]第一句\n[00:03.10]第二句");
        let response = serde_json::json!({
            "content": lyrics,
            "trans_content": translation,
        });

        let lines = parse_kugou_lyrics(&response).unwrap();

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].translation.as_deref(), Some("第一句"));
        assert_eq!(lines[1].translation.as_deref(), Some("第二句"));
    }

    #[test]
    fn timed_words_match_enhanced_lrc_and_krc() {
        let a = parse_lrc_lines("[00:01]<00:01.00>甲<00:01.20>乙<00:02.00>");
        let b = parse_kugou_krc_text("[1000,1000]<0,200,0>甲<200,800,0>乙").unwrap();
        assert_eq!(a, b);
        assert_eq!(a[0].text, "甲乙");
        assert_eq!(a[0].progress(1200, 2000), 0.5);
        assert_eq!(a[0].progress(1600, 2000), 0.75);
    }
    #[test]
    fn kugou_krc_preserves_first_line_after_bom_and_skips_invalid_headers() {
        let lines = parse_kugou_krc_text(
            "\u{feff}[250,1000]<0,500,0>First\n错误]\n]\nx1,2]invalid\n[1250,500]第二句",
        )
        .unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].time_ms, 250);
        assert_eq!(lines[0].text, "First");
        assert_eq!(lines[1].text, "第二句");
    }

    #[test]
    fn parses_kugou_krc_language_translation() {
        use flate2::{Compression, write::ZlibEncoder};
        use std::io::Write;

        let language = serde_json::json!({
            "content": [
                {
                    "type": 1,
                    "lyricContent": [["第一句"], ["第二句"]]
                }
            ]
        });
        let language = base64::engine::general_purpose::STANDARD
            .encode(serde_json::to_vec(&language).unwrap());
        let plain = format!(
            "[0,1000]<0,500,0>First line\n[1000,1000]<0,500,0>Second line\n[language:{language}]"
        );

        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(plain.as_bytes()).unwrap();
        let mut compressed = encoder.finish().unwrap();
        for (index, byte) in compressed.iter_mut().enumerate() {
            *byte ^= KUGOU_KRC_KEY[index % KUGOU_KRC_KEY.len()];
        }
        let mut krc = b"krc1".to_vec();
        krc.extend(compressed);

        let response = serde_json::json!({
            "content": base64::engine::general_purpose::STANDARD.encode(krc),
        });
        let lines = parse_kugou_lyrics(&response).unwrap();

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].time_ms, 0);
        assert_eq!(lines[0].text, "First line");
        assert_eq!(lines[0].translation.as_deref(), Some("第一句"));
        assert_eq!(lines[1].translation.as_deref(), Some("第二句"));
    }

    #[test]
    fn parses_kugou_krc_without_translation() {
        use flate2::{Compression, write::ZlibEncoder};
        use std::io::Write;

        let plain = "[250,1000]<0,500,0>Only lyric";
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(plain.as_bytes()).unwrap();
        let mut compressed = encoder.finish().unwrap();
        for (index, byte) in compressed.iter_mut().enumerate() {
            *byte ^= KUGOU_KRC_KEY[index % KUGOU_KRC_KEY.len()];
        }
        let mut krc = b"krc1".to_vec();
        krc.extend(compressed);

        let response = serde_json::json!({
            "content": base64::engine::general_purpose::STANDARD.encode(krc),
        });
        let lines = parse_kugou_lyrics(&response).unwrap();

        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].time_ms, 250);
        assert_eq!(lines[0].translation, None);
    }

    #[test]
    fn skips_translation_that_repeats_the_lyric() {
        let lines = parse_lrc_with_translation("[00:01.00]Hello", "[00:01.00]Hello");

        assert_eq!(lines[0].translation, None);
    }

    #[test]
    fn merges_translation_with_slightly_shifted_timestamps() {
        // 翻译 LRC 常比原文早/晚几十毫秒，容差内应照常合上。
        let lines = parse_lrc_with_translation(
            "[00:01.00]第一句\n[00:03.00]第二句\n[00:05.00]第三句",
            "[00:01.12]First line\n[00:02.86]Second line\n[00:05.31]Third line",
        );

        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].translation.as_deref(), Some("First line"));
        assert_eq!(lines[1].translation.as_deref(), Some("Second line"));
        assert_eq!(lines[2].translation.as_deref(), Some("Third line"));
    }

    #[test]
    fn merges_only_translation_lines_that_exist() {
        // 只有部分行有翻译：其余行保持 None，不能顺延错配。
        let lines = parse_lrc_with_translation(
            "[00:01.00]第一句\n[00:03.00]第二句\n[00:05.00]第三句",
            "[00:03.05]Second line",
        );

        assert_eq!(lines[0].translation, None);
        assert_eq!(lines[1].translation.as_deref(), Some("Second line"));
        assert_eq!(lines[2].translation, None);
    }

    #[test]
    fn does_not_pair_translations_beyond_tolerance() {
        // 时间戳超出容差、两边行数又不一致：宁可不配对，也不能按序乱配。
        let lines = parse_lrc_with_translation(
            "[00:01.00]第一句\n[00:03.00]第二句",
            "[00:20.00]Unrelated\n[00:21.00]Also unrelated\n[00:22.00]Still unrelated",
        );

        assert!(lines.iter().all(|line| line.translation.is_none()));
    }

    #[test]
    fn pairs_by_line_order_when_timestamps_are_shifted() {
        // 整段翻译整体错位（行数一致）时退化为按行序配对。
        let lines = parse_lrc_with_translation(
            "[00:01.00]第一句\n[00:03.00]第二句\n[00:05.00]第三句",
            "[00:11.00]One\n[00:13.00]Two\n[00:15.00]Three",
        );

        assert_eq!(lines[0].translation.as_deref(), Some("One"));
        assert_eq!(lines[1].translation.as_deref(), Some("Two"));
        assert_eq!(lines[2].translation.as_deref(), Some("Three"));
    }

    #[test]
    fn skips_placeholder_translations() {
        // QQ 的翻译会用 `//` 标注没有翻译的行，不应把这些占位符当成翻译展示。
        let lines = parse_lrc_with_translation(
            "[00:01.00]Hello\n[00:03.00]World",
            "[00:01.00]Hello\n[00:03.00]//",
        );

        assert_eq!(lines[0].translation, None);
        assert_eq!(lines[1].translation, None);
    }

    #[test]
    fn style_clamps_corrupted_values() {
        let mut style = LyricsStyle {
            font_family: "   ".into(),
            font_size: f32::NAN,
            font_weight: 4_000.0,
            stroke_width: -3.0,
            opacity: 8.0,
            background_opacity: f32::INFINITY,
            offset_ms: 900_000,
            window_width: 1.0,
            window_height: 10_000.0,
            window_x: Some(f32::NAN),
            ..LyricsStyle::default()
        };

        style.clamp();

        assert_eq!(style.font_family, FONT_FAMILIES[0]);
        assert_eq!(style.font_size, 36.0);
        assert_eq!(style.font_weight, 900.0);
        assert_eq!(style.stroke_width, 0.0);
        assert_eq!(style.opacity, 1.0);
        assert_eq!(style.background_opacity, 0.0);
        assert_eq!(style.offset_ms, 30_000);
        assert_eq!(style.window_width, 360.0);
        assert_eq!(style.window_height, 720.0);
        assert_eq!(style.window_x, None);
    }

    #[test]
    fn cycles_through_presets_and_palettes() {
        // 从「无描边」开始循环：无 -> 细 -> 中（默认值是 0.0，所以显式从预设起点走）。
        let mut style = LyricsStyle::default();
        assert_eq!(style.stroke_label(), STROKE_PRESETS[0].1);
        style.next_stroke_width();
        assert_eq!(style.stroke_label(), STROKE_PRESETS[1].1);
        style.next_stroke_width();
        assert_eq!(style.stroke_label(), STROKE_PRESETS[2].1);
        style.next_background();
        assert_eq!(style.background_label(), "淡");

        style.highlight_color = HIGHLIGHT_COLORS[0];
        style.next_highlight_color();
        assert_eq!(style.highlight_color, HIGHLIGHT_COLORS[1]);

        // 不在调色板里的颜色会回到第一个预设，而不是停在原地。
        style.text_color = 0x123456;
        style.next_text_color();
        assert_eq!(style.text_color, TEXT_COLORS[0]);

        style.alignment = LyricsAlignment::Right;
        assert_eq!(style.alignment.next(), LyricsAlignment::Left);
        style.animation = LyricsAnimation::Off;
        assert_eq!(style.animation.next(), LyricsAnimation::Slide);
        assert_eq!(LyricsAnimation::Slide.next(), LyricsAnimation::Off);
    }

    #[test]
    fn legacy_scale_animation_settings_migrate_to_slide() {
        let animation: LyricsAnimation =
            serde_json::from_str(r#""scale""#).expect("旧动画设置应当继续可读取");

        assert_eq!(animation, LyricsAnimation::Slide);
        assert_eq!(serde_json::to_string(&animation).unwrap(), r#""slide""#);
    }

    #[test]
    fn eases_between_zero_and_one() {
        assert_eq!(ease_in_out(0.0), 0.0);
        assert_eq!(ease_in_out(1.0), 1.0);
        let middle = ease_in_out(0.5);
        assert!((middle - 0.5).abs() < 0.001);
        // 起步与收尾都要轻，保证切行不生硬。
        assert!(ease_in_out(0.1) < 0.05);
        assert!(ease_in_out(0.9) > 0.95);
    }

    #[test]
    fn desktop_lyric_range_keeps_buffer_rows_during_transition() {
        assert_eq!(visible_lyric_range(4.0, 12), Some((2, 6)));
        assert_eq!(visible_lyric_range(4.4, 12), Some((2, 7)));
        assert_eq!(visible_lyric_range(4.6, 12), Some((2, 7)));
        assert_eq!(visible_lyric_range(5.0, 12), Some((3, 7)));
    }

    #[test]
    fn desktop_lyric_range_stays_within_short_lists() {
        assert_eq!(visible_lyric_range(0.0, 0), None);
        assert_eq!(visible_lyric_range(0.0, 1), Some((0, 0)));
        assert_eq!(visible_lyric_range(1.0, 4), Some((0, 3)));
        assert_eq!(visible_lyric_range(9.0, 8), Some((5, 7)));
    }

    #[test]
    fn desktop_lyric_spacing_fits_five_lines_and_keeps_translation_clear() {
        let font_size = 28.0;
        let height = 260.0;
        let spacing = desktop_lyric_spacing(font_size, height, true);
        let outer_height = font_size * 1.32;
        assert!(spacing < font_size * 1.86 + font_size * 0.8);
        assert!(spacing * 4.0 + outer_height <= height + 1e-3);

        // 足够高的窗口不压缩自然行距。
        assert_eq!(
            desktop_lyric_spacing(font_size, 720.0, false),
            font_size * 1.86
        );
    }

    #[test]
    fn lyric_fade_follows_distance() {
        // 当前行强调拉满，越远越淡，超过淡出距离后完全退到背景。
        assert_eq!(lyric_fade(0.0), 1.0);
        assert!(lyric_fade(1.0) < 1.0 && lyric_fade(1.0) > lyric_fade(2.0));
        assert!(lyric_fade(2.0) > lyric_fade(3.0));
        assert_eq!(lyric_fade(3.0), 0.0);
        assert_eq!(lyric_fade(5.0), 0.0);
        // 对称：上一行和下一行淡出程度一致。
        assert_eq!(lyric_fade(-1.5), lyric_fade(1.5));
    }

    #[test]
    fn color_emphasis_keeps_only_the_current_line_coloured() {
        // 静止时：当前行满色，紧邻的上下行完全不上色（此前 ±3 行都会泛绿）。
        assert!((color_emphasis(lyric_fade(0.0)) - 1.0).abs() < 1e-5);
        assert_eq!(color_emphasis(lyric_fade(1.0)), 0.0);
        assert_eq!(color_emphasis(lyric_fade(2.0)), 0.0);
        assert_eq!(color_emphasis(lyric_fade(3.0)), 0.0);
        assert_eq!(color_emphasis(0.0), 0.0);
        // 换行过渡中，正在逼近当前位置的那一行仍会被染色。
        assert!(color_emphasis(lyric_fade(0.2)) > 0.0);
    }

    #[test]
    fn only_the_current_line_is_accented_at_rest() {
        // 直接按专享模式/桌面歌词的取色路径检查：静止在某一行时，
        // 只有那一行拿到高亮色，其余行（含紧邻的上下行）保持普通色。
        let displayed_position = 3.0_f32;
        for index in 0..8usize {
            let emphasis = line_emphasis(index, displayed_position);
            let highlight = color_emphasis(emphasis);
            if index == 3 {
                assert!(highlight > 0.99, "当前行应当完全染色，实际 {highlight}");
            } else {
                assert_eq!(highlight, 0.0, "第 {index} 行不应被染色");
            }
        }
    }

    /// 歌词文字、工具条与设置面板必须共用同一左右内边距：
    /// 三者不一致时右侧会出现「歌词缩进、工具条贴边」的错位，
    /// 也就无法把内容对齐到屏幕边缘。
    #[test]
    fn lyrics_ui_shares_one_horizontal_inset() {
        // 歌词行的左右内边距、工具条的右边距、面板的左边距都取同一常量，
        // 这里把它固定下来，避免以后又各自写死不同的数值。
        assert_eq!(CONTENT_INSET, 14.0);
        assert_eq!(
            PANEL_LEFT, CONTENT_INSET,
            "设置面板左边距要和歌词内边距一致"
        );
    }

    #[test]
    fn lyric_guard_rect_covers_the_centered_current_line() {
        // 28px 主字号、默认开翻译：保护范围应当正好罩住画面正中的当前行。
        let (left, top, width, height) = lyric_guard_rect(980.0, 260.0, 28.0, true);
        assert_eq!(left, 0.0, "水平方向要覆盖整宽，长句才不会被切");
        assert_eq!(width, 980.0);
        // 垂直居中：上下留白相等，且范围盖过窗口中线。
        assert!(top < 130.0 && top + height > 130.0);
        assert!((top - (260.0 - height) / 2.0).abs() < 1e-3);
        // 高度至少能容下主歌词 + 翻译行。
        let translation = (28.0_f32 * DESKTOP_LYRIC_TRANSLATION_SCALE)
            .max(DESKTOP_LYRIC_TRANSLATION_MIN_FONT_SIZE)
            * 1.32
            + 2.0;
        assert!(height >= 28.0 + translation - 1e-3);
    }

    #[test]
    fn lyric_guard_rect_shrinks_without_translation() {
        // 关掉翻译后保护范围变矮，但仍然是居中、整宽的一条横带。
        let (_, top_with, _, height_with) = lyric_guard_rect(980.0, 260.0, 28.0, true);
        let (left, top_without, width, height_without) =
            lyric_guard_rect(980.0, 260.0, 28.0, false);
        assert!(height_without < height_with);
        assert_eq!(left, 0.0);
        assert_eq!(width, 980.0);
        assert!((top_without - top_with).abs() > 1.0 || height_with != height_without);
    }

    #[test]
    fn lyric_guard_rect_never_exceeds_the_window() {
        // 超大字号时保护范围也不能高过窗口本身，否则 clamp 的上下界会翻转。
        let (_, top, _, height) = lyric_guard_rect(980.0, 120.0, 96.0, true);
        assert!(height <= 120.0);
        assert!(top >= 0.0);
        assert!(top + height <= 120.0 + 1e-3);
    }

    #[test]
    fn clamp_lyric_position_keeps_the_lyrics_inside() {
        // 保护范围取默认窗口中间那条横带（宽 980、高约 75）。
        let guard = lyric_guard_rect(980.0, 260.0, 28.0, true);
        let (gl, gt, gw, gh) = guard;
        let area = (0.0, 0.0, 1920.0, 1040.0);

        // 完整可见时原样保留。
        assert_eq!(
            clamp_lyric_position(100.0, 400.0, gl, gt, gw, gh, area.0, area.1, area.2, area.3),
            (100.0, 400.0)
        );

        // 往右下拖：歌词不能被推出右下角。窗口右边缘允许越过屏幕，
        // 但保护范围必须还在屏内。
        let (x, y) = clamp_lyric_position(
            5000.0, 5000.0, gl, gt, gw, gh, area.0, area.1, area.2, area.3,
        );
        assert!(x + gl + gw <= area.0 + area.2 + 1e-3, "歌词右缘不能出屏");
        assert!(y + gt + gh <= area.1 + area.3 + 1e-3, "歌词下缘不能出屏");
        // 因为保护范围在窗口正中，窗口底部允许超出屏幕。
        assert!(y + 260.0 > area.1 + area.3, "工具条应当允许被推出屏幕");

        // 往左上拖：歌词上缘不能出屏，但工具条（窗口顶部）可以。
        let (x2, y2) = clamp_lyric_position(
            -5000.0, -5000.0, gl, gt, gw, gh, area.0, area.1, area.2, area.3,
        );
        assert!(x2 + gl >= area.0 - 1e-3, "歌词左缘不能出屏");
        assert!(y2 + gt >= area.1 - 1e-3, "歌词上缘不能出屏");
        assert!(y2 < area.1, "工具条应当允许被推出屏幕上方");
    }

    #[test]
    fn clamp_lyric_position_handles_small_areas_and_nan() {
        let guard = lyric_guard_rect(980.0, 260.0, 28.0, true);
        let (gl, gt, gw, gh) = guard;
        // 工作区比保护范围还小：贴边处理，不 panic、不翻转上下界。
        let (x, y) = clamp_lyric_position(500.0, 500.0, gl, gt, gw, gh, 0.0, 0.0, 300.0, 100.0);
        assert!(x.is_finite() && y.is_finite());
        assert!(x <= 0.0 + 1e-3);
        // 非有限坐标原样返回。
        let (nan_x, nan_y) =
            clamp_lyric_position(f32::NAN, 10.0, gl, gt, gw, gh, 0.0, 0.0, 1920.0, 1040.0);
        assert!(nan_x.is_nan());
        assert_eq!(nan_y, 10.0);
        // 左侧显示器（负坐标工作区）。
        let (x3, _) =
            clamp_lyric_position(-3000.0, 10.0, gl, gt, gw, gh, -1920.0, 0.0, 1920.0, 1040.0);
        assert!(x3 + gl >= -1920.0 - 1e-3);
    }

    #[test]
    fn mix_rgb_interpolates_channels() {
        assert_eq!(mix_rgb(0x000000, 0xFFFFFF, 0.0), 0x000000);
        assert_eq!(mix_rgb(0x000000, 0xFFFFFF, 1.0), 0xFFFFFF);
        assert_eq!(mix_rgb(0x000000, 0xFFFFFF, 0.5), 0x808080);
        // 当前行的高亮色必须落在普通色与高亮色之间，避免跳变。
        let mixed = mix_rgb(0x808080, 0x00C65B, 0.5);
        assert!(mixed & 0x00FF00 > 0x80 - 1 && mixed != 0x00C65B);
    }

    /// 联网探针：用真实曲目验证整条抓取链路。
    /// 跑法：`cargo test --release -- --ignored --nocapture fetches_translation`
    #[test]
    #[ignore = "联网探针：需要真实音乐平台接口"]
    fn fetches_translation_from_real_platforms() {
        fn probe(source: TrackSource, source_id: &str, title: &str, artist: &str, label: &str) {
            let track = Track {
                id: source_id.to_owned(),
                title: title.to_owned(),
                artist: artist.to_owned(),
                album: String::new(),
                duration_ms: 0,
                uri: String::new(),
                artwork_uri: None,
                source,
                source_id: Some(source_id.to_owned()),
                quality: None,
            };
            match fetch_lyrics(&track, false) {
                Ok(lines) => {
                    let translated = lines
                        .iter()
                        .filter(|line| line.translation.is_some())
                        .count();
                    println!(
                        "{label}: 原文行数 {} / 带翻译行数 {}",
                        lines.len(),
                        translated
                    );
                    for line in lines.iter().take(8) {
                        println!(
                            "  {:>7}ms  {:?}  ->  {:?}",
                            line.time_ms, line.text, line.translation
                        );
                    }
                    assert!(!lines.is_empty(), "{label}: 没有拿到歌词");
                    assert!(translated > 0, "{label}: 没有合并到任何翻译");
                }
                Err(error) => panic!("{label}: 抓取失败：{error}"),
            }
        }
        probe(
            TrackSource::Kg,
            "73BFA06BB0D52FAC8F8FBCC40F10D854",
            "IVORY TOWER (feat. SennaRin)",
            "澤野弘之、SennaRin",
            "Kugou Dragon Raja IVORY TOWER",
        );
        probe(
            TrackSource::Tx,
            "000akynZ2Rbro5",
            "Lemon",
            "米津玄師",
            "QQ Lemon",
        );
        probe(
            TrackSource::Wy,
            "536622304",
            "Lemon",
            "米津玄師",
            "网易 Lemon",
        );
    }
}
