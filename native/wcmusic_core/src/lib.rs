pub mod dav;
mod database;
mod ffi;
mod library;
mod models;
pub mod multitrack;
#[cfg(any(target_os = "android", test))]
mod android_mix;
mod online_search;
mod playlist;
mod source;

pub use database::MusicDatabase;
pub use library::LibraryIndex;
pub use models::*;
pub use online_search::{
    OnlineSearchChannel, OnlineSearchError, PlatformPlaylist, PlatformRanking,
    fetch_kuwo_track_cover_with_proxy, load_channel_rankings_with_proxy,
    load_playlist_tracks_with_proxy, load_playlists_page_with_proxy, load_playlists_with_proxy,
    load_ranking_tracks_with_proxy, load_rankings_with_proxy, search_online,
    search_online_with_proxy,
};
pub use playlist::{LxMusicBackup, parse_lx_backup, parse_lx_music_backup, parse_m3u};
pub use source::{
    parse_script_metadata, resolve_source_url, resolve_source_url_with_proxy,
    validate_source_script,
};
