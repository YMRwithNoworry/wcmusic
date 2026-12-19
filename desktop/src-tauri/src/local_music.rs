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

        let mut track = match_platform_track(&parsed.title, &parsed.artist, use_proxy)
            .unwrap_or_else(|| {
                Track::local(
                    local_id(&source_path),
                    parsed.title,
                    destination.to_string_lossy(),
                )
            });
        track.uri = destination.to_string_lossy().into_owned();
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

fn match_platform_track(title: &str, artist: &str, use_proxy: bool) -> Option<Track> {
    let query = if artist.is_empty() {
        title.to_owned()
    } else {
        format!("{title} {artist}")
    };
    let mut best: Option<(i32, Track)> = None;
    for channel in OnlineSearchChannel::ALL {
        let Ok(results) = online::search(&query, channel, 8, use_proxy) else {
            continue;
        };
        for candidate in results {
            let score = match_score(title, artist, &candidate.title, &candidate.artist);
            if score < 35 {
                continue;
            }
            if best.as_ref().is_none_or(|(current, _)| score > *current) {
                best = Some((score, candidate));
            }
        }
    }
    best.map(|(_, track)| track)
}

fn match_score(title: &str, artist: &str, candidate_title: &str, candidate_artist: &str) -> i32 {
    let title = normalize(title);
    let candidate_title = normalize(candidate_title);
    let artist = normalize(artist);
    let candidate_artist = normalize(candidate_artist);
    let mut score = if title == candidate_title {
        70
    } else if candidate_title.contains(&title) || title.contains(&candidate_title) {
        45
    } else {
        0
    };
    if !artist.is_empty() {
        if artist == candidate_artist {
            score += 30;
        } else if candidate_artist.contains(&artist) || artist.contains(&candidate_artist) {
            score += 15;
        }
    }
    score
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
}
