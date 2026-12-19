use std::io::Read;
use std::path::Path;

use encoding_rs::GBK;
use flate2::read::GzDecoder;
use serde_json::Value;
use uuid::Uuid;

use crate::{CoreError, ImportWarning, Playlist, PlaylistImport, Track, TrackSource};

const MAX_LX_BACKUP_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct LxMusicBackup {
    pub settings: serde_json::Map<String, Value>,
    pub playlists: Vec<Playlist>,
}

pub fn parse_m3u(bytes: &[u8], name: &str) -> Result<PlaylistImport, CoreError> {
    let text = decode_text(bytes)?;
    let mut tracks = Vec::new();
    let mut warnings = Vec::new();
    let mut pending_info: Option<(u64, String, String)> = None;

    for (index, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.eq_ignore_ascii_case("#EXTM3U") {
            continue;
        }
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            pending_info = Some(parse_extinf(info));
            continue;
        }
        if line.starts_with('#') {
            continue;
        }

        let (duration_ms, artist, title) = pending_info.take().unwrap_or_else(|| {
            let title = Path::new(line)
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or("未知曲目")
                .to_owned();
            (0, String::new(), title)
        });
        if line.contains('\0') {
            warnings.push(ImportWarning {
                line: index + 1,
                message: "忽略包含空字符的路径".into(),
            });
            continue;
        }
        let mut track = Track::local(Uuid::new_v4().to_string(), title, line);
        track.artist = artist;
        track.duration_ms = duration_ms;
        tracks.push(track);
    }

    if tracks.is_empty() {
        return Err(CoreError::InvalidPlaylist("没有找到可导入的曲目".into()));
    }

    Ok(PlaylistImport {
        playlists: vec![Playlist {
            id: Uuid::new_v4().to_string(),
            name: name.to_owned(),
            description: "从 M3U 导入".into(),
            tracks,
        }],
        warnings,
    })
}

pub fn parse_lx_backup(bytes: &[u8]) -> Result<PlaylistImport, CoreError> {
    let decoded = decode_lx_backup(bytes)?;
    let text = decode_text(&decoded)?;
    let root: Value = serde_json::from_str(&text)?;
    let mut playlists = Vec::new();
    collect_playlists(&root, "洛雪歌单", &mut playlists);
    if playlists.is_empty() {
        return Err(CoreError::InvalidPlaylist(
            "没有识别到洛雪歌单；请导入洛雪导出的 JSON 备份".into(),
        ));
    }
    Ok(PlaylistImport {
        playlists,
        warnings: Vec::new(),
    })
}

pub fn parse_lx_music_backup(bytes: &[u8]) -> Result<LxMusicBackup, CoreError> {
    let decoded = decode_lx_backup(bytes)?;
    let text = decode_text(&decoded)?;
    let root: Value = serde_json::from_str(&text)?;
    let settings = root
        .get("setting")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let playlists = root
        .get("playList")
        .and_then(Value::as_array)
        .map(|items| parse_lx_music_playlists(items))
        .unwrap_or_else(|| {
            let mut playlists = Vec::new();
            collect_playlists(&root, "洛雪歌单", &mut playlists);
            playlists
        });

    if settings.is_empty() && playlists.is_empty() {
        return Err(CoreError::InvalidPlaylist(
            "没有识别到洛雪设置或歌单".into(),
        ));
    }

    Ok(LxMusicBackup {
        settings,
        playlists,
    })
}

fn decode_lx_backup(bytes: &[u8]) -> Result<Vec<u8>, CoreError> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Ok(bytes.to_vec());
    }

    let mut decoded = Vec::new();
    GzDecoder::new(bytes)
        .take(MAX_LX_BACKUP_BYTES + 1)
        .read_to_end(&mut decoded)
        .map_err(|error| CoreError::InvalidPlaylist(format!("无法解压洛雪备份：{error}")))?;
    if decoded.len() as u64 > MAX_LX_BACKUP_BYTES {
        return Err(CoreError::InvalidPlaylist(
            "洛雪备份解压后超过 32 MB".into(),
        ));
    }
    Ok(decoded)
}

fn parse_lx_music_playlists(items: &[Value]) -> Vec<Playlist> {
    items
        .iter()
        .enumerate()
        .filter_map(|(index, value)| {
            let map = value.as_object()?;
            let source_id =
                string_field(map, &["id"]).unwrap_or_else(|| format!("imported-{}", index + 1));
            let name = string_field(map, &["name"])
                .map(|name| friendly_list_name(&name, "洛雪歌单"))
                .unwrap_or_else(|| format!("洛雪歌单 {}", index + 1));
            let tracks = map
                .get("list")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(track_from_lx)
                .collect();
            Some(Playlist {
                id: format!("lxmusic-{source_id}"),
                name,
                description: "从洛雪音乐备份导入".into(),
                tracks,
            })
        })
        .collect()
}

fn decode_text(bytes: &[u8]) -> Result<String, CoreError> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(text.to_owned());
    }
    let (decoded, _, had_errors) = GBK.decode(bytes);
    if had_errors {
        Err(CoreError::InvalidEncoding)
    } else {
        Ok(decoded.into_owned())
    }
}

fn parse_extinf(info: &str) -> (u64, String, String) {
    let (duration, label) = info.split_once(',').unwrap_or(("0", info));
    let duration_ms = duration.parse::<i64>().unwrap_or(0).max(0) as u64 * 1000;
    let (artist, title) = label
        .split_once(" - ")
        .map(|(artist, title)| (artist.trim().to_owned(), title.trim().to_owned()))
        .unwrap_or_else(|| (String::new(), label.trim().to_owned()));
    (duration_ms, artist, title)
}

fn collect_playlists(value: &Value, fallback_name: &str, output: &mut Vec<Playlist>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                if let Some(items) = value.as_array() {
                    let contains_playlists = items.iter().any(|item| {
                        item.as_object().is_some_and(|item| {
                            ["list", "tracks", "songs", "musicList"]
                                .iter()
                                .any(|field| item.get(*field).is_some_and(Value::is_array))
                        })
                    });
                    if !contains_playlists {
                        let tracks: Vec<_> = items.iter().filter_map(track_from_lx).collect();
                        if !tracks.is_empty() {
                            output.push(Playlist {
                                id: Uuid::new_v4().to_string(),
                                name: friendly_list_name(key, fallback_name),
                                description: "从洛雪备份导入".into(),
                                tracks,
                            });
                            continue;
                        }
                    }
                }
                collect_playlists(value, key, output);
            }
        }
        Value::Array(items) => {
            for item in items {
                if let Value::Object(map) = item {
                    let name = string_field(map, &["name", "title"])
                        .unwrap_or_else(|| fallback_name.to_owned());
                    for field in ["list", "tracks", "songs", "musicList"] {
                        if let Some(values) = map.get(field).and_then(Value::as_array) {
                            let tracks: Vec<_> = values.iter().filter_map(track_from_lx).collect();
                            if !tracks.is_empty() {
                                output.push(Playlist {
                                    id: Uuid::new_v4().to_string(),
                                    name: name.clone(),
                                    description: "从洛雪备份导入".into(),
                                    tracks,
                                });
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

fn track_from_lx(value: &Value) -> Option<Track> {
    let map = value.as_object()?;
    let title = string_field(map, &["name", "title", "songName"])?;
    let source_key = string_field(map, &["source"]).unwrap_or_else(|| "custom".into());
    let metadata = map.get("meta").and_then(Value::as_object);
    let source = match source_key.as_str() {
        "local" => TrackSource::Local,
        "kw" => TrackSource::Kw,
        "kg" => TrackSource::Kg,
        "tx" => TrackSource::Tx,
        "wy" => TrackSource::Wy,
        "mg" => TrackSource::Mg,
        _ => TrackSource::Custom,
    };
    let source_id = lx_source_id(&source_key, map, metadata);
    let id = source_id
        .as_ref()
        .map(|id| format!("{source_key}-{id}"))
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let album = string_field(map, &["albumName", "album"])
        .or_else(|| metadata.and_then(|meta| string_field(meta, &["albumName", "album"])))
        .unwrap_or_default();
    let artwork_uri = string_field(map, &["img", "pic", "cover"])
        .or_else(|| metadata.and_then(|meta| string_field(meta, &["picUrl", "img", "pic"])))
        .filter(|uri| uri.starts_with("https://") || uri.starts_with("http://"));
    Some(Track {
        id,
        title,
        artist: string_field(map, &["singer", "artist", "author"]).unwrap_or_default(),
        album,
        duration_ms: parse_duration_ms(map),
        uri: string_field(map, &["url", "path"]).unwrap_or_default(),
        artwork_uri,
        source,
        source_id,
        quality: string_field(map, &["quality"]),
    })
}

fn lx_source_id(
    source_key: &str,
    map: &serde_json::Map<String, Value>,
    metadata: Option<&serde_json::Map<String, Value>>,
) -> Option<String> {
    let direct_id = if source_key == "kg" {
        string_field(map, &["hash", "FileHash", "fileHash"])
    } else {
        string_field(map, &["songmid", "mid", "sourceId"])
    };
    direct_id
        .or_else(|| metadata.and_then(|meta| lx_metadata_source_id(source_key, meta)))
        .or_else(|| {
            string_field(map, &["id"]).map(|id| {
                let normalized = id
                    .strip_prefix(&format!("{source_key}_"))
                    .or_else(|| id.strip_prefix(&format!("{source_key}-")))
                    .unwrap_or(&id);
                if source_key == "kg" {
                    normalized
                        .rsplit_once('_')
                        .map(|(_, hash)| hash)
                        .filter(|hash| !hash.is_empty())
                        .unwrap_or(normalized)
                        .to_owned()
                } else {
                    normalized.to_owned()
                }
            })
        })
}

fn lx_metadata_source_id(
    source_key: &str,
    metadata: &serde_json::Map<String, Value>,
) -> Option<String> {
    match source_key {
        // 洛雪把酷狗的数字 songId 和真正用于播放/歌词查询的 hash 都放在
        // meta 中。音源脚本使用 hash，不能把 songId 当作播放标识。
        "kg" => string_field(metadata, &["hash", "FileHash", "fileHash"]),
        // QQ 的 strMediaMid 是稳定的歌曲 mid，songId 是兼容字段。
        "tx" => string_field(metadata, &["strMediaMid", "songmid", "mid", "songId"]),
        _ => string_field(metadata, &["songId", "songmid", "mid"]),
    }
}

fn string_field(map: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        map.get(*key).and_then(|value| match value {
            Value::String(value) if !value.trim().is_empty() => Some(value.clone()),
            Value::Number(value) => Some(value.to_string()),
            _ => None,
        })
    })
}

fn parse_duration_ms(map: &serde_json::Map<String, Value>) -> u64 {
    if let Some(duration_ms) = map.get("durationMs").and_then(Value::as_u64) {
        return duration_ms;
    }
    let Some(duration) = string_field(map, &["interval", "duration"]) else {
        return 0;
    };
    let parts: Option<Vec<u64>> = duration
        .split(':')
        .map(|part| part.parse::<u64>().ok())
        .collect();
    let Some(parts) = parts else {
        return duration
            .parse::<u64>()
            .ok()
            .and_then(|seconds| seconds.checked_mul(1000))
            .unwrap_or_default();
    };
    if !(2..=3).contains(&parts.len()) {
        return 0;
    }
    parts
        .iter()
        .rev()
        .enumerate()
        .try_fold(0u64, |seconds, (index, part)| {
            part.checked_mul(60u64.checked_pow(index as u32)?)?
                .checked_add(seconds)
        })
        .and_then(|seconds| seconds.checked_mul(1000))
        .unwrap_or_default()
}

fn friendly_list_name(key: &str, fallback: &str) -> String {
    match key {
        "defaultList" | "list__name_default" => "默认列表".into(),
        "loveList" | "list__name_love" => "我的收藏".into(),
        _ if key.is_empty() => fallback.into(),
        _ => key.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use std::io::Write;

    #[test]
    fn parses_extended_m3u() {
        let content = b"#EXTM3U\n#EXTINF:182,North Field - Seedling\nD:/Music/seedling.flac\n";
        let imported = parse_m3u(content, "晨间").unwrap();
        let track = &imported.playlists[0].tracks[0];
        assert_eq!(track.artist, "North Field");
        assert_eq!(track.duration_ms, 182_000);
    }

    #[test]
    fn parses_common_lx_backup_shape() {
        let content = br#"{"loveList":[{"name":"Seedling","singer":"North Field","source":"kw","songmid":"42"}]}"#;
        let imported = parse_lx_backup(content).unwrap();
        assert_eq!(imported.playlists[0].name, "我的收藏");
        assert_eq!(
            imported.playlists[0].tracks[0].source_id.as_deref(),
            Some("42")
        );
    }

    #[test]
    fn parses_gzipped_lx_music_export_settings_and_playlists() {
        let content = br#"{"type":"allData_v2","setting":{"player.volume":0.58},"playList":[{"id":"userlist_1","name":"list__name_love","list":[{"id":"tx_003poTLc4Ckj9z","name":"Seedling","singer":"North Field","source":"tx","interval":"04:17","meta":{"songId":"003poTLc4Ckj9z","albumName":"Morning","picUrl":"https://example.com/cover.jpg"}}]}]}"#;
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(content).unwrap();
        let compressed = encoder.finish().unwrap();

        let backup = parse_lx_music_backup(&compressed).unwrap();
        assert_eq!(backup.settings["player.volume"], 0.58);
        assert_eq!(backup.playlists.len(), 1);
        assert_eq!(backup.playlists[0].id, "lxmusic-userlist_1");
        assert_eq!(backup.playlists[0].name, "我的收藏");
        let track = &backup.playlists[0].tracks[0];
        assert_eq!(track.id, "tx-003poTLc4Ckj9z");
        assert_eq!(track.source_id.as_deref(), Some("003poTLc4Ckj9z"));
        assert_eq!(track.duration_ms, 257_000);
        assert_eq!(track.album, "Morning");
        assert_eq!(
            track.artwork_uri.as_deref(),
            Some("https://example.com/cover.jpg")
        );

        let legacy_import = parse_lx_backup(&compressed).unwrap();
        assert_eq!(legacy_import.playlists.len(), 1);
        assert_eq!(legacy_import.playlists[0].tracks[0].duration_ms, 257_000);
    }

    #[test]
    fn parses_lx_kugou_tracks_with_the_hash_used_for_playback() {
        let content = r#"{"type":"allData_v2","playList":[{"id":"default","name":"list__name_default","list":[{"id":"89233869_A940743EE51CDB70F95A2AC00D0AE551","name":"示例歌曲","singer":"示例歌手","source":"kg","interval":"03:23","meta":{"songId":89233869,"hash":"A940743EE51CDB70F95A2AC00D0AE551"}}]}]}"#;

        let backup = parse_lx_music_backup(content.as_bytes()).unwrap();
        let track = &backup.playlists[0].tracks[0];
        assert_eq!(track.source, TrackSource::Kg);
        assert_eq!(
            track.source_id.as_deref(),
            Some("A940743EE51CDB70F95A2AC00D0AE551")
        );
        assert_eq!(track.id, "kg-A940743EE51CDB70F95A2AC00D0AE551");
    }
}
