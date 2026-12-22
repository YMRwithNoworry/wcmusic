//! 本地音乐导入、备份和平台信息匹配。

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use wcmusic_core::{OnlineSearchChannel, Track, TrackSource};

use crate::{online, settings};

const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "wav", "m4a", "aac", "ogg", "opus", "ape"];

/// 导入文件或文件夹，先复制到应用曲库，再尝试从音乐平台补全信息。
pub fn import_paths(paths: &[PathBuf], use_proxy: bool) -> Result<Vec<Track>, String> {
    let files = collect_audio_files(paths)?;
    if files.is_empty() {
        return Err("没有找到支持的音频文件".to_owned());
    }

    let directory = settings::local_music_directory()?;
    fs::create_dir_all(&directory).map_err(|error| format!("创建本地曲库目录失败：{error}"))?;
    let mut imported = Vec::with_capacity(files.len());
    for source_path in files {
        let parsed = parse_file_name(&source_path);
        let destination = unique_destination(&directory, &source_path);
        fs::copy(&source_path, &destination)
            .map_err(|error| format!("复制 {} 失败：{error}", source_path.display()))?;

        let duration = duration_ms(&destination);
        let mut track = match_platform_track(&parsed, duration, use_proxy).unwrap_or_else(|| {
            Track::local(
                local_id(&source_path),
                parsed.title,
                destination.to_string_lossy(),
            )
        });
        track.uri = destination.to_string_lossy().into_owned();
        if let Some(ms) = duration {
            track.duration_ms = ms;
        }
        if track.source == TrackSource::Local {
            track.artist = parsed.artist;
            track.album = String::new();
        }
        imported.push(track);
    }
    Ok(imported)
}

struct ParsedName {
    title: String,
    artist: String,
}

fn collect_audio_files(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    for path in paths {
        if path.is_file() {
            if is_audio_file(path) {
                files.push(path.clone());
            }
            continue;
        }
        if path.is_dir() {
            collect_directory(path, &mut files)
                .map_err(|error| format!("读取 {} 失败：{error}", path.display()))?;
        }
    }
    files.sort();
    files.dedup();
    Ok(files)
}

fn collect_directory(directory: &Path, output: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_directory(&path, output)?;
        } else if path.is_file() && is_audio_file(&path) {
            output.push(path);
        }
    }
    Ok(())
}

fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            AUDIO_EXTENSIONS
                .iter()
                .any(|item| item.eq_ignore_ascii_case(extension))
        })
}

fn parse_file_name(path: &Path) -> ParsedName {
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("未命名歌曲")
        .replace('_', " ");
    for separator in [" - ", " – ", " — ", "－"] {
        if let Some((artist, title)) = stem.split_once(separator) {
            let artist = artist.trim();
            let title = title.trim();
            if !artist.is_empty() && !title.is_empty() {
                return ParsedName {
                    title: title.to_owned(),
                    artist: artist.to_owned(),
                };
            }
        }
    }
    ParsedName {
        title: stem.trim().to_owned(),
        artist: String::new(),
    }
}

fn duration_ms(path: &Path) -> Option<u64> {
    use rodio::Source;
    let decoder = rodio::Decoder::try_from(fs::File::open(path).ok()?).ok()?;
    Some(decoder.total_duration()?.as_millis() as u64).filter(|ms| *ms > 0)
}

// 视频标题常在最前面标作品名，最后一对括号标歌名，末尾附原名或罗马音。
fn video_titles(title: &str) -> Option<(&str, &str)> {
    let (prefix, rest) = title.rsplit_once('【')?;
    let (song, alternate) = rest.split_once('】')?;
    let song = song.trim();
    (prefix.contains('】') && !song.is_empty()).then_some((song, alternate.trim()))
}

fn match_platform_track(
    parsed: &ParsedName,
    duration: Option<u64>,
    use_proxy: bool,
) -> Option<Track> {
    let video = video_titles(&parsed.title);
    let (song, alternate) = video.unwrap_or((&parsed.title, ""));
    let mut best = None;
    for title in [song, alternate]
        .into_iter()
        .filter(|title| !title.is_empty())
    {
        let query = format!("{title} {}", parsed.artist);
        let results = std::thread::scope(|scope| {
            let requests = OnlineSearchChannel::ALL.map(|channel| {
                let query = query.trim();
                scope.spawn(move || {
                    online::search(query, channel, 12, use_proxy).unwrap_or_default()
                })
            });
            requests
                .into_iter()
                .filter_map(|task| task.join().ok())
                .collect::<Vec<_>>()
        });
        let candidate = best_match(title, &parsed.artist, duration, &results, video.is_some());
        if let Some((score, track)) = candidate {
            if best.as_ref().is_none_or(|(current, _)| score > *current) {
                best = Some((score, track.clone()));
            }
        }
    }
    best.map(|(_, track)| track)
}

fn best_match<'a>(
    title: &str,
    artist: &str,
    duration: Option<u64>,
    results: &'a [Vec<Track>],
    video: bool,
) -> Option<(i32, &'a Track)> {
    let title = normalize(title);
    let artist = normalize(artist);
    if title.is_empty() {
        return None;
    }
    // 译名搜索可能只返回原文歌名。至少两个平台的首条结果一致才采信。
    let top_titles: Vec<_> = results
        .iter()
        .filter_map(|list| list.first())
        .map(|track| normalize(&track.title))
        .collect();
    let mut best = None;
    for list in results {
        for (rank, track) in list.iter().enumerate() {
            let name = normalize(&track.title);
            if name.is_empty() {
                continue;
            }
            let votes = top_titles.iter().filter(|top| **top == name).count();
            let mut score = if name == title {
                70
            } else if video && votes >= 2 && duration.is_some() && track.duration_ms > 0 {
                65
            } else if track
                .title
                .split(['(', '（', '['])
                .next()
                .is_some_and(|base| normalize(base) == title)
            {
                50
            } else {
                continue;
            };
            if let Some(ms) = duration.filter(|_| track.duration_ms > 0) {
                let delta = ms.abs_diff(track.duration_ms);
                if delta > (ms / 6).clamp(2000, 16000) {
                    continue;
                }
                score += 32 - (delta / 500) as i32;
            }
            let singer = normalize(&track.artist);
            if !artist.is_empty() && !singer.is_empty() {
                if singer != artist && !singer.contains(&artist) && !artist.contains(&singer) {
                    continue;
                }
                score += 25;
            }
            score += 6 * votes as i32 + i32::from(track.artwork_uri.is_some()) - rank as i32;
            if best.as_ref().is_none_or(|(current, _)| score > *current) {
                best = Some((score, track));
            }
        }
    }
    best
}

// 旧版可能把作品名匹配成节目。仅重查这类记录，并保留每个副本的路径。
pub fn repair_video_track(track: &Track, use_proxy: bool) -> Option<Track> {
    let path = Path::new(&track.uri);
    let mut parsed = parse_file_name(path);
    let (song, _) = video_titles(&parsed.title)?;
    let series = parsed.title.split_once('【')?.1.split_once('】')?.0;
    if normalize(series) != normalize(&track.title) || song == track.title {
        return None;
    }
    let ms = duration_ms(path)?;
    if ms.abs_diff(track.duration_ms) <= 16000 {
        return None;
    }
    if let Some((base, suffix)) = parsed.title.rsplit_once('-') {
        if suffix.parse::<u32>().is_ok() {
            parsed.title = base.to_owned();
        }
    }
    let mut replacement = match_platform_track(&parsed, Some(ms), use_proxy)?;
    replacement.uri = track.uri.clone();
    replacement.duration_ms = ms;
    Some(replacement)
}

fn normalize(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn local_id(path: &Path) -> String {
    let mut hasher = DefaultHasher::new();
    path.to_string_lossy().hash(&mut hasher);
    format!("local-{:016x}", hasher.finish())
}

fn unique_destination(directory: &Path, source: &Path) -> PathBuf {
    let extension = source
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("audio");
    let stem = sanitize_file_name(
        source
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("未命名歌曲"),
    );
    let base = if stem.is_empty() {
        "未命名歌曲"
    } else {
        &stem
    };
    let first = directory.join(format!("{base}.{extension}"));
    if !first.exists() {
        return first;
    }
    for index in 1.. {
        let path = directory.join(format!("{base}-{index}.{extension}"));
        if !path.exists() {
            return path;
        }
    }
    unreachable!()
}

fn sanitize_file_name(value: &str) -> String {
    value
        .chars()
        .map(|character| match character {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            character if character.is_control() => '_',
            character => character,
        })
        .collect::<String>()
        .trim()
        .trim_end_matches('.')
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_artist_and_title_from_common_file_name() {
        let parsed = parse_file_name(Path::new("周杰伦 - 晴天.mp3"));
        assert_eq!(parsed.artist, "周杰伦");
        assert_eq!(parsed.title, "晴天");
    }

    #[test]
    fn keeps_title_when_artist_is_missing() {
        let parsed = parse_file_name(Path::new("晴天.flac"));
        assert_eq!(parsed.artist, "");
        assert_eq!(parsed.title, "晴天");
    }

    fn candidate(title: &str, duration: u64) -> Track {
        let mut track = Track::local("test", title, "");
        track.duration_ms = duration;
        track
    }

    #[test]
    fn video_title_uses_corroborated_translation_and_short_version() {
        let name = "【进击的巨人】最终季结局【黄昏之鸟】Yūgure no Tori";
        let (song, alternate) = video_titles(name).unwrap();
        assert_eq!((song, alternate), ("黄昏之鸟", "Yūgure no Tori"));
        let results = vec![
            vec![candidate("进击的巨人", 2_173_000)],
            vec![
                candidate("夕暮れの鳥", 304_000),
                candidate("夕暮れの鳥", 92_000),
            ],
            vec![candidate("夕暮れの鳥", 304_266)],
        ];
        let (_, track) = best_match(song, "", Some(105_778), &results, true).unwrap();
        assert_eq!(track.duration_ms, 92_000);
        assert!(best_match(song, "", Some(105_778), &results[..2], true).is_none());
    }

    #[test]
    fn rejects_substrings_and_distant_durations() {
        let results = vec![vec![candidate("星", 180_000), candidate("星空", 900_000)]];
        assert!(best_match("星空", "", Some(180_000), &results, false).is_none());
        assert_eq!(
            best_match("星空", "", None, &results, false)
                .unwrap()
                .1
                .title,
            "星空"
        );
    }
}
