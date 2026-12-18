mod lyrics_overlay;
mod lyrics_settings;
mod player_bar;
mod theme;
mod tracks;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use cpui::{App, AppControl, Appearance, FileDialog, FontSpec, Options, Theme, Ui, Waker, Window};
use cpui_desktop::{Tray, TrayEvent, TrayItem, TrayMenu};
use wcmusic_core::{OnlineSearchChannel, PlatformPlaylist, PlatformRanking, Track};

use crate::hotkey::{HotKeyAction, HotKeyService};
use crate::lyrics::LyricLine;
use crate::playback::PlaybackSnapshot;
use crate::settings::{AppSettings, PlaybackMode, SavedPlaylist, SavedTrack};
use crate::source;
use crate::state::AppState;

const APP_ID: &str = "com.wcmusic.desktop";
const SEARCH_LIMIT: usize = 50;
const PLAYER_POLL_INTERVAL: Duration = Duration::from_millis(40);
const DETAIL_LYRIC_ROW_HEIGHT: f32 = 78.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Search,
    Rankings,
    Favorites,
    Sources,
    NowPlaying,
    Settings,
}

impl Page {
    const NAV: [(Self, &'static str, &'static str); 6] = [
        (Self::Search, "⌕", "搜索音乐"),
        (Self::Home, "♫", "发现音乐"),
        (Self::Rankings, "↗", "排行榜"),
        (Self::Favorites, "♡", "我的收藏"),
        (Self::Sources, "◈", "音源管理"),
        (Self::Settings, "⚙", "设置"),
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Home => "发现音乐",
            Self::Search => "搜索音乐",
            Self::Rankings => "排行榜",
            Self::Favorites => "我的收藏",
            Self::Sources => "音源管理",
            Self::NowPlaying => "歌曲详情",
            Self::Settings => "设置",
        }
    }
}

enum AppEvent {
    Search {
        revision: u64,
        result: Result<Vec<Track>, String>,
    },
    Lyrics {
        revision: u64,
        result: Result<Vec<LyricLine>, String>,
    },
    Artwork {
        revision: u64,
        bitmap: Option<cpui::Bitmap>,
    },
    RemoteArtwork {
        key: String,
        bitmap: Option<cpui::Bitmap>,
    },
    Rankings {
        revision: u64,
        result: Result<Vec<PlatformRanking>, String>,
    },
    RankingTracks {
        revision: u64,
        result: Result<Vec<Track>, String>,
    },
    Playlists {
        revision: u64,
        result: Result<Vec<PlatformPlaylist>, String>,
    },
    PlaylistTracks {
        revision: u64,
        result: Result<Vec<Track>, String>,
    },
    Playback(PlaybackSnapshot),
    Hotkey(HotKeyAction),
    UpdateCheck(crate::update::UpdateCheck),
}

struct Desktop {
    state: Arc<AppState>,
    settings: AppSettings,
    page: Page,
    search_query: String,
    search_channel: OnlineSearchChannel,
    search_results: Vec<Track>,
    search_status: Option<String>,
    search_revision: u64,
    busy: bool,
    queue: Arc<[Track]>,
    queue_index: usize,
    snapshot: PlaybackSnapshot,
    volume: f32,
    lyrics: Vec<LyricLine>,
    lyrics_status: Option<String>,
    lyrics_revision: u64,
    lyrics_sampled_at: Instant,
    lyrics_following: bool,
    lyrics_scroll_idle_at: Option<Instant>,
    active_lyric_index: Option<usize>,
    lyric_line_transition: Option<(usize, usize, Instant)>,
    lyric_overlay_revision: u64,
    lyric_overlay_frame: Option<lyrics_overlay::FrameState>,
    lyrics_last_window_position: Option<(f32, f32)>,
    lyrics_position_saved_at: Instant,
    lyrics_position_dirty: bool,
    artwork: Option<cpui::Bitmap>,
    artwork_key: Option<String>,
    artwork_revision: u64,
    artwork_cache: HashMap<String, cpui::Bitmap>,
    artwork_pending: HashSet<String>,
    content_revision: u64,
    rankings: Vec<PlatformRanking>,
    selected_ranking: Option<PlatformRanking>,
    ranking_tracks: Vec<Track>,
    playlists: Vec<PlatformPlaylist>,
    playlist_page: usize,
    home_loaded: bool,
    selected_playlist: Option<PlatformPlaylist>,
    selected_imported_playlist: Option<wcmusic_core::Playlist>,
    playlist_tracks: Vec<Track>,
    previous_page: Page,
    favorite_folder: String,
    hotkey_draft: crate::settings::HotKeySettings,
    update_checking: bool,
    update_result: Option<crate::update::UpdateCheck>,
    sender: Sender<AppEvent>,
    receiver: Receiver<AppEvent>,
    waker: Option<Waker>,
    tray: Option<Tray>,
    tray_initialized: bool,
    hotkeys_initialized: bool,
    hide_requested: bool,
    status: Option<String>,
}

pub(super) fn run(state: Arc<AppState>) {
    let settings = state.settings();
    let options = window_options(settings.dark_theme);
    let app = Desktop::new(state, settings);
    if let Err(error) = cpui::run(options, app) {
        eprintln!("CPUI 窗口启动失败：{error}");
    }
}

fn window_options(dark: bool) -> Options {
    Options::new("WCMusic")
        .size(1180, 760)
        .min_size(880, 560)
        .centered()
        .decorations(false)
        .app_id(APP_ID)
        .appearance(if dark {
            Appearance::Dark
        } else {
            Appearance::Light
        })
        .themes(theme::theme(false), theme::theme(true))
        .font(FontSpec::Bytes(include_bytes!(
            "../../../../assets/fonts/MiSans-Regular.ttf"
        )))
        .font(FontSpec::Bytes(include_bytes!(
            "../../../../assets/fonts/MiSans-Medium.ttf"
        )))
        .font(FontSpec::Bytes(include_bytes!(
            "../../../../assets/fonts/MiSans-Semibold.ttf"
        )))
        .font(FontSpec::Bytes(include_bytes!(
            "../../../../assets/fonts/MiSans-Bold.ttf"
        )))
        .icon(app_icon())
}

impl Desktop {
    fn new(state: Arc<AppState>, settings: AppSettings) -> Self {
        let snapshot = state.with_playback(|player| player.snapshot());
        let hotkey_draft = settings.hotkeys.clone();
        let (sender, receiver) = mpsc::channel();
        Self {
            state,
            volume: snapshot.volume,
            snapshot,
            settings,
            page: Page::Home,
            search_query: String::new(),
            search_channel: OnlineSearchChannel::Kuwo,
            search_results: Vec::new(),
            search_status: None,
            search_revision: 0,
            busy: false,
            queue: Arc::from([]),
            queue_index: 0,
            lyrics: Vec::new(),
            lyrics_status: None,
            lyrics_revision: 0,
            lyrics_sampled_at: Instant::now(),
            lyrics_following: true,
            lyrics_scroll_idle_at: None,
            active_lyric_index: None,
            lyric_line_transition: None,
            lyric_overlay_revision: 0,
            lyric_overlay_frame: None,
            lyrics_last_window_position: None,
            lyrics_position_saved_at: Instant::now(),
            lyrics_position_dirty: false,
            artwork: None,
            artwork_key: None,
            artwork_revision: 0,
            artwork_cache: HashMap::new(),
            artwork_pending: HashSet::new(),
            content_revision: 0,
            rankings: Vec::new(),
            selected_ranking: None,
            ranking_tracks: Vec::new(),
            playlists: Vec::new(),
            playlist_page: 1,
            home_loaded: false,
            selected_playlist: None,
            selected_imported_playlist: None,
            playlist_tracks: Vec::new(),
            previous_page: Page::Home,
            favorite_folder: "我的收藏".to_owned(),
            hotkey_draft,
            update_checking: false,
            update_result: None,
            sender,
            receiver,
            waker: None,
            tray: None,
            tray_initialized: false,
            hotkeys_initialized: false,
            hide_requested: false,
            status: None,
        }
    }

    fn render_title_bar(&mut self, ui: &mut Ui<'_>, theme: Theme) {
        ui.row()
            .w_fill()
            .h(44)
            .items_center()
            .bg(theme.background)
            .children(|ui| {
                ui.container(
                    cpui::Style::row()
                        .w(72)
                        .h_fill()
                        .bg(sidebar_color(self.settings.dark_theme)),
                )
                .drag_window()
                .children(|ui| {
                    ui.text(" ");
                });

                let submitted = ui
                    .text_input(&mut self.search_query)
                    .w(380)
                    .placeholder("搜索歌曲、歌手或专辑")
                    .submitted();
                if ui
                    .button(if self.busy { "搜索中…" } else { "搜索" })
                    .small()
                    .disabled(self.busy || self.search_query.trim().is_empty())
                    .clicked()
                    || submitted
                {
                    self.search();
                }

                ui.container(cpui::Style::row().w_fill().h_fill())
                    .drag_window()
                    .children(|ui| {
                        ui.text("");
                    });

                if ui.button("—").small().aria_label("最小化").clicked() {
                    ui.minimize_window();
                }
                if ui
                    .button(if ui.window_maximized() { "❐" } else { "□" })
                    .small()
                    .aria_label("最大化或还原")
                    .clicked()
                {
                    ui.set_window_maximized(!ui.window_maximized());
                }
                if ui.button("×").small().aria_label("关闭到托盘").clicked() {
                    ui.hide_window();
                }
            });
    }

    fn render_sidebar(&mut self, ui: &mut Ui<'_>, theme: Theme) {
        ui.column()
            .w(72)
            .h_fill()
            .p(4)
            .gap(4)
            .bg(sidebar_color(self.settings.dark_theme))
            .children(|ui| {
                for (page, icon, label) in Page::NAV {
                    let selected = self.page == page;
                    let label = format!("{icon}\n{label}");
                    if ui
                        .button(label)
                        .w_fill()
                        .large()
                        .when(selected, |button| button.primary())
                        .when(!selected, |button| button.ghost())
                        .clicked()
                    {
                        self.page = page;
                        if page != Page::Favorites {
                            self.selected_imported_playlist = None;
                        }
                        if page == Page::Search {
                            self.search_results.clear();
                        }
                        if page == Page::Rankings && self.rankings.is_empty() {
                            self.load_rankings();
                        }
                    }
                }
                ui.column().h_fill();
                ui.text(if self.settings.dark_theme {
                    "深色"
                } else {
                    "浅色"
                })
                .text_sm()
                .muted();
                let _ = theme;
            });
    }

    fn render_content(&mut self, ui: &mut Ui<'_>, theme: Theme) {
        ui.column().w_fill().h_fill().p(24).gap(18).children(|ui| {
            ui.row().w_fill().items_center().children(|ui| {
                ui.heading(self.page.title());
                if self.busy {
                    ui.text("正在加载").text_sm().muted();
                }
            });

            match self.page {
                Page::Home => self.render_home(ui),
                Page::Search => self.render_search(ui),
                Page::Rankings => self.render_rankings(ui),
                Page::Favorites => self.render_favorites(ui),
                Page::Sources => self.render_sources(ui),
                Page::NowPlaying => self.render_now_playing(ui),
                Page::Settings => self.render_settings(ui),
            }

            if let Some(status) = &self.status {
                ui.text(status).text_sm().muted();
            }
            let _ = theme;
        });
    }

    fn render_home(&mut self, ui: &mut Ui<'_>) {
        ui.card().children(|ui| {
            ui.heading("听见喜欢的音乐");
            ui.text("搜索歌曲、歌手或专辑，选择音源开始播放。").muted();
            if ui.button("开始搜索").primary().clicked() {
                self.page = Page::Search;
            }
        });

        ui.row().w_fill().gap(12).children(|ui| {
            for channel in OnlineSearchChannel::ALL {
                if ui.button(channel.label()).outline().clicked() {
                    self.search_channel = channel;
                    self.page = Page::Search;
                }
            }
        });

        ui.row()
            .w_fill()
            .items_center()
            .justify_between()
            .children(|ui| {
                ui.heading("推荐歌单");
                if ui.button("换一批").small().outline().clicked() && !self.busy {
                    self.load_playlists(true);
                }
            });

        if let Some(status) = &self.status {
            ui.text(status).text_sm().muted();
        }
        ui.scroll().w_fill().h(240).gap(8).children(|ui| {
            let mut selected = None;
            let mut favorite = None;
            for playlist in &self.playlists {
                let artwork = self
                    .artwork_cache
                    .get(&playlist_artwork_key(playlist))
                    .cloned();
                ui.card().w(172).gap(6).children(|ui| {
                    if let Some(artwork) = &artwork {
                        ui.image(artwork).size(148, 148);
                    } else {
                        ui.card().w(148).h(148).children(|ui| {
                            ui.text("♫").text_size(32).muted();
                        });
                    }
                    let label = format!(
                        "{}  ·  {} 首",
                        playlist.name,
                        playlist.track_count.unwrap_or_default()
                    );
                    if ui.button(label).w_fill().ghost().clicked() {
                        selected = Some(playlist.clone());
                    }
                    let is_saved = self
                        .settings
                        .saved_playlists
                        .iter()
                        .any(|saved| saved.matches(playlist));
                    if ui
                        .button(if is_saved {
                            "♥ 已收藏"
                        } else {
                            "♡ 收藏"
                        })
                        .small()
                        .ghost()
                        .clicked()
                    {
                        favorite = Some(playlist.clone());
                    }
                });
            }
            if let Some(playlist) = selected {
                self.open_playlist(playlist);
            }
            if let Some(playlist) = favorite {
                self.toggle_playlist_favorite(playlist);
            }
        });

        if let Some(playlist) = self.selected_playlist.clone() {
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .children(|ui| {
                    ui.heading(&playlist.name);
                    let saved = self
                        .settings
                        .saved_playlists
                        .iter()
                        .any(|item| item.matches(&playlist));
                    if ui
                        .button(if saved {
                            "♥ 已收藏"
                        } else {
                            "♡ 收藏歌单"
                        })
                        .small()
                        .outline()
                        .clicked()
                    {
                        self.toggle_playlist_favorite(playlist.clone());
                    }
                });
            self.render_track_list(ui, self.playlist_tracks.clone());
        }

        if !self.search_results.is_empty() {
            self.render_track_list(ui, self.search_results.clone());
        }
    }

    fn render_search(&mut self, ui: &mut Ui<'_>) {
        ui.row().w_fill().gap(8).children(|ui| {
            for channel in OnlineSearchChannel::ALL {
                let selected = self.search_channel == channel;
                if ui
                    .button(channel.label())
                    .small()
                    .when(selected, |button| button.primary())
                    .when(!selected, |button| button.outline())
                    .clicked()
                {
                    self.search_channel = channel;
                    if !self.search_query.trim().is_empty() {
                        self.search();
                    }
                }
            }
        });

        if let Some(status) = &self.search_status {
            ui.text(status).text_sm().muted();
        }
        self.render_track_list(ui, self.search_results.clone());
    }

    fn render_rankings(&mut self, ui: &mut Ui<'_>) {
        ui.row().w_fill().gap(8).children(|ui| {
            for channel in OnlineSearchChannel::ALL {
                let selected = self.search_channel == channel;
                if ui
                    .button(channel.label())
                    .small()
                    .when(selected, |button| button.primary())
                    .when(!selected, |button| button.outline())
                    .clicked()
                {
                    self.search_channel = channel;
                    self.load_rankings();
                }
            }
        });

        if let Some(ranking) = self.selected_ranking.clone() {
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .children(|ui| {
                    ui.heading(&ranking.name);
                    if ui.button("返回榜单").small().outline().clicked() {
                        self.selected_ranking = None;
                    }
                });
            self.render_track_list(ui, self.ranking_tracks.clone());
            return;
        }

        ui.scroll().w_fill().h_fill().gap(8).children(|ui| {
            let mut selected = None;
            for ranking in &self.rankings {
                let artwork = self
                    .artwork_cache
                    .get(&ranking_artwork_key(ranking))
                    .cloned();
                ui.card().w(172).gap(6).children(|ui| {
                    if let Some(artwork) = &artwork {
                        ui.image(artwork).size(148, 148);
                    } else {
                        ui.card().w(148).h(148).children(|ui| {
                            ui.text("↗").text_size(32).muted();
                        });
                    }
                    if ui.button(&ranking.name).w_fill().ghost().clicked() {
                        selected = Some(ranking.clone());
                    }
                });
            }
            if let Some(ranking) = selected {
                self.open_ranking(ranking);
            }
        });
    }

    fn render_favorites(&mut self, ui: &mut Ui<'_>) {
        let tracks: Vec<_> = self
            .settings
            .saved_tracks
            .iter()
            .filter(|saved| saved.folder == self.favorite_folder)
            .map(|saved| saved.track.clone())
            .collect();
        ui.row().w_fill().gap(8).children(|ui| {
            for folder in ["我的收藏", "试听列表", "最近播放", "通勤"] {
                let selected = folder == self.favorite_folder;
                if ui
                    .button(folder)
                    .small()
                    .when(selected, |button| button.primary())
                    .when(!selected, |button| button.outline())
                    .clicked()
                {
                    self.favorite_folder = folder.to_owned();
                }
            }
        });

        ui.row()
            .w_fill()
            .items_center()
            .justify_between()
            .children(|ui| {
                ui.text("收藏的歌单");
                if ui.button("导入歌单…").small().outline().clicked() {
                    ui.show_file_dialog(
                        "playlist-import",
                        FileDialog::open_file()
                            .title("导入歌单")
                            .filter("洛雪备份 / 歌单", &["lxmc", "json", "m3u", "m3u8"]),
                    );
                }
            });
        let mut selected_saved = None;
        for (index, saved) in self.settings.saved_playlists.iter().enumerate() {
            if ui
                .button(format!("♫  {}", saved.playlist.name))
                .small()
                .outline()
                .clicked()
            {
                selected_saved = Some((index, saved.playlist.clone()));
            }
        }
        if let Some((index, playlist)) = selected_saved {
            let _ = index;
            self.open_playlist(playlist);
        }
        if let Some(playlist) = self.selected_playlist.clone() {
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .children(|ui| {
                    ui.text(format!("歌单：{}", playlist.name));
                    if ui.button("取消收藏").small().outline().clicked() {
                        self.settings = self.state.update_settings(|settings| {
                            if let Some(index) = settings
                                .saved_playlists
                                .iter()
                                .position(|saved| saved.matches(&playlist))
                            {
                                settings.saved_playlists.remove(index);
                            }
                        });
                        self.selected_playlist = None;
                        self.playlist_tracks.clear();
                    }
                });
            self.render_track_list(ui, self.playlist_tracks.clone());
        }

        ui.text("本地歌单").text_sm().muted();
        for playlist in self.settings.imported_playlists.clone() {
            if ui
                .button(format!(
                    "♫  {}  ·  {} 首",
                    playlist.name,
                    playlist.tracks.len()
                ))
                .w_fill()
                .outline()
                .clicked()
            {
                self.playlist_tracks = playlist.tracks.clone();
                self.selected_playlist = None;
                self.selected_imported_playlist = Some(playlist);
            }
        }
        if let Some(playlist) = self.selected_imported_playlist.clone() {
            ui.row()
                .w_fill()
                .items_center()
                .justify_between()
                .children(|ui| {
                    ui.text(format!("歌单：{}", playlist.name));
                    if ui.button("关闭").small().outline().clicked() {
                        self.selected_imported_playlist = None;
                        self.playlist_tracks.clear();
                    }
                });
            self.render_track_list(ui, self.playlist_tracks.clone());
        } else {
            self.render_track_list(ui, tracks);
        }
        if let Some([path]) = ui.file_dialog_result("playlist-import") {
            self.import_playlist(path);
            ui.set_appearance(if self.settings.dark_theme {
                Appearance::Dark
            } else {
                Appearance::Light
            });
        }
    }

    fn render_sources(&mut self, ui: &mut Ui<'_>) {
        if ui.button("导入 JavaScript 音源…").outline().clicked() {
            ui.show_file_dialog(
                "source-import",
                FileDialog::open_file()
                    .title("导入音源")
                    .filter("JavaScript 音源", &["js"]),
            );
        }
        let mut aggregate = self.settings.aggregate_sources;
        if ui
            .checkbox(&mut aggregate, "聚合模式：并发尝试全部音源")
            .changed()
        {
            self.settings = self.state.update_settings(|settings| {
                settings.aggregate_sources = aggregate;
            });
        }
        let sources = self.state.with_sources(|store| store.list());
        ui.scroll().w_fill().h_fill().gap(8).children(|ui| {
            for source in sources {
                ui.row().w_fill().gap(8).children(|ui| {
                    let label = if source.active {
                        format!("☑  {}", source.name)
                    } else {
                        format!("□  {}", source.name)
                    };
                    if ui.button(label).w_fill().outline().clicked() {
                        if let Err(error) = self.state.with_sources(|store| store.select(source.id))
                        {
                            self.status = Some(error);
                        }
                    }
                    if source.id.is_removable() && ui.button("删除").small().outline().clicked() {
                        if let Err(error) = self.state.with_sources(|store| store.remove(source.id))
                        {
                            self.status = Some(error);
                        }
                    }
                });
            }
        });
        if let Some([path]) = ui.file_dialog_result("source-import") {
            let result = self
                .state
                .with_sources(|store| source::import_from_path(store, &path.to_string_lossy()));
            self.status = Some(match result {
                Ok(imported) => format!("已导入音源：{}", imported.name),
                Err(error) => error,
            });
        }
    }

    fn render_now_playing(&mut self, ui: &mut Ui<'_>) {
        let lyrics = self.lyrics.clone();
        let show_translation = self.settings.lyrics.show_translation;
        let mut seek_to = None;
        let active_lyric = self
            .lyrics
            .partition_point(|line| {
                line.time_ms
                    <= self
                        .snapshot
                        .position_ms
                        .saturating_add_signed(self.settings.lyrics.offset_ms)
            })
            .checked_sub(1);
        ui.row().w_fill().h_fill().gap(24).children(|ui| {
            ui.column().w(320).gap(10).children(|ui| {
                if let Some(artwork) = &self.artwork {
                    ui.image(artwork).size(320, 320);
                } else {
                    ui.card().w_fill().h(320).children(|ui| {
                        ui.text("♫").text_size(64).muted();
                        if self.snapshot.current.is_none() {
                            ui.text("暂无播放歌曲").muted();
                        }
                    });
                }
                if let Some(track) = &self.snapshot.current {
                    ui.text(track.title.as_str()).text_size(20).truncate();
                    ui.text(track.artist.as_str()).muted().truncate();
                    ui.text(track.album.as_str()).text_sm().muted().truncate();
                }
                if ui.button("返回").outline().clicked() {
                    self.page = self.previous_page();
                }
            });
            ui.column().w_fill().h_fill().gap(8).children(|ui| {
                ui.row().w_fill().items_center().children(|ui| {
                    ui.text("歌词").w_fill().text_sm().muted();
                    if active_lyric.is_some()
                        && ui
                            .button(if self.lyrics_following {
                                "解除锁定"
                            } else {
                                "回到当前歌词"
                            })
                            .small()
                            .ghost()
                            .clicked()
                    {
                        self.lyrics_following = !self.lyrics_following;
                        self.lyrics_scroll_idle_at = None;
                    }
                });
                if let Some(status) = &self.lyrics_status {
                    ui.text(status).text_sm().muted();
                }
                if lyrics.is_empty() {
                    ui.text("歌词将在播放歌曲后显示。").muted();
                }

                let scroll_response = ui.key("now-playing-lyrics-scroll", |ui| {
                    ui.scroll()
                        .w_fill()
                        .h_fill()
                        .children_with_response(|ui| {
                            for (index, line) in lyrics.iter().enumerate() {
                                ui.column()
                                    .w_fill()
                                    .h(DETAIL_LYRIC_ROW_HEIGHT)
                                    .items_center()
                                    .justify_center()
                                    .gap(2)
                                    .children(|ui| {
                                        if ui
                                            .button(line.text.as_str())
                                            .w_fill()
                                            .when(Some(index) == active_lyric, |button| {
                                                button.primary()
                                            })
                                            .when(Some(index) != active_lyric, |button| {
                                                button.ghost()
                                            })
                                            .clicked()
                                        {
                                            seek_to = Some(line.time_ms);
                                        }
                                        if show_translation {
                                            if let Some(translation) = &line.translation {
                                                if !translation.is_empty() {
                                                    ui.text(translation.as_str()).text_sm().muted();
                                                }
                                            }
                                        }
                                    });
                            }
                        })
                        .1
                });

                let current_offset = ui.scroll_offset(&scroll_response).max(0.0);
                let scroll_input = ui.input().scroll != 0.0 || ui.input().touch_scroll;
                if scroll_response.hovered() && scroll_input {
                    self.lyrics_following = false;
                    self.lyrics_scroll_idle_at = Some(Instant::now() + Duration::from_millis(250));
                }

                if self
                    .lyrics_scroll_idle_at
                    .is_some_and(|idle_at| Instant::now() >= idle_at)
                {
                    self.lyrics_scroll_idle_at = None;
                    self.lyrics_following =
                        should_follow_lyrics(current_offset, active_lyric, lyrics.len());
                }

                if self.lyrics_following {
                    let target = (active_lyric.unwrap_or(0) as f32 * DETAIL_LYRIC_ROW_HEIGHT).min(
                        ui.scroll_metrics(&scroll_response)
                            .map_or(0.0, |m| m.max_offset()),
                    );
                    let next_offset = current_offset + (target - current_offset) * 0.22;
                    if (target - current_offset).abs() > 0.5 {
                        ui.set_scroll_offset(&scroll_response, next_offset);
                    }
                }
            });
        });
        if let Some(position) = seek_to {
            self.lyrics_following = true;
            self.lyrics_scroll_idle_at = None;
            self.seek(position);
        }
    }

    fn render_settings(&mut self, ui: &mut Ui<'_>) {
        ui.scroll().w_fill().h_fill().children(|ui| {
            let mut dark_theme = self.settings.dark_theme;
            if ui.checkbox(&mut dark_theme, "深色主题").changed() {
                self.settings = self.state.update_settings(|settings| {
                    settings.dark_theme = dark_theme;
                });
                ui.set_appearance(if dark_theme {
                    Appearance::Dark
                } else {
                    Appearance::Light
                });
            }

            let mut aggregate = self.settings.aggregate_sources;
            if ui.checkbox(&mut aggregate, "内部音乐聚合播放").changed() {
                self.settings = self.state.update_settings(|settings| {
                    settings.aggregate_sources = aggregate;
                });
            }

            let mut lyrics_enabled = self.settings.lyrics_enabled;
            if ui.checkbox(&mut lyrics_enabled, "显示桌面歌词").changed() {
                if self.settings.lyrics_enabled && !lyrics_enabled {
                    self.flush_lyrics_window_position();
                }
                self.settings = self.state.update_settings(|settings| {
                    settings.lyrics_enabled = lyrics_enabled;
                });
            }

            let mut use_proxy = self.settings.use_network_proxy;
            if ui.checkbox(&mut use_proxy, "使用系统网络代理").changed() {
                self.settings = self.state.update_settings(|settings| {
                    settings.use_network_proxy = use_proxy;
                });
            }

            let mut quality = self.settings.quality_index as f32;
            ui.row().w_fill().items_center().gap(10).children(|ui| {
                ui.text("默认音质");
                if ui.slider(&mut quality, 0.0..=2.0).w(220).changed() {
                    self.settings = self.state.update_settings(|settings| {
                        settings.quality_index = quality.round() as usize;
                    });
                }
                ui.text(["标准 128k", "高品 320k", "无损 FLAC"][quality.round() as usize])
                    .text_sm()
                    .muted();
            });

            let mut spatial = self.settings.spatial_audio_enabled;
            if ui.checkbox(&mut spatial, "空间音频").changed() {
                self.state.with_playback(|player| {
                    player.set_spatial(spatial, self.settings.spatial_audio_strength)
                });
                self.settings = self.state.update_settings(|settings| {
                    settings.spatial_audio_enabled = spatial;
                });
            }
            let mut spatial_strength = self.settings.spatial_audio_strength as f32;
            ui.row().w_fill().items_center().gap(10).children(|ui| {
                ui.text("空间音频强度");
                if ui
                    .slider(&mut spatial_strength, 0.0..=100.0)
                    .w(220)
                    .disabled(!self.settings.spatial_audio_enabled)
                    .changed()
                {
                    let strength = spatial_strength.round() as u32;
                    self.state.with_playback(|player| {
                        player.set_spatial(self.settings.spatial_audio_enabled, strength)
                    });
                    self.settings = self.state.update_settings(|settings| {
                        settings.spatial_audio_strength = strength;
                    });
                }
            });

            ui.row().w_fill().gap(8).children(|ui| {
                ui.text("播放模式");
                for mode in PlaybackMode::ALL {
                    if ui
                        .button(mode.label())
                        .small()
                        .when(mode == self.settings.playback_mode, |button| {
                            button.primary()
                        })
                        .when(mode != self.settings.playback_mode, |button| {
                            button.outline()
                        })
                        .clicked()
                    {
                        self.set_playback_mode(mode);
                    }
                }
            });

            ui.heading("桌面歌词样式");
            if let Some(lyrics) = lyrics_settings::render(ui, &self.settings.lyrics) {
                self.settings = self.state.update_settings(|settings| {
                    settings.lyrics = lyrics;
                });
                self.lyric_overlay_revision = self.lyric_overlay_revision.wrapping_add(1);
            }

            self.render_hotkey_settings(ui);
            self.render_update_settings(ui);
        });
    }

    fn render_hotkey_settings(&mut self, ui: &mut Ui<'_>) {
        ui.heading("全局快捷键");
        let mut draft = self.hotkey_draft.clone();
        ui.checkbox(&mut draft.enabled, "启用全局快捷键");

        for action in HotKeyAction::ALL {
            let mut binding = draft.binding(action).to_owned();
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                ui.text(action.label()).w(150).text_sm();
                ui.text_input(&mut binding)
                    .placeholder("ctrl-alt-p，留空可停用")
                    .w_fill();
            });
            draft.set_binding(action, binding);
        }

        let validation = validate_hotkeys(&draft);
        ui.row().w_fill().gap(8).children(|ui| {
            if ui
                .button("应用快捷键")
                .disabled(!validation.is_empty())
                .clicked()
            {
                self.settings = self.state.update_settings(|settings| {
                    settings.hotkeys = draft.clone();
                });
                self.hotkey_draft = self.settings.hotkeys.clone();
                self.state.apply_hotkeys();
                self.status = Some("快捷键设置已应用".to_owned());
            }
            if ui.button("恢复默认值").outline().clicked() {
                draft.restore_defaults();
                draft.enabled = self.settings.hotkeys.enabled;
                self.settings = self.state.update_settings(|settings| {
                    settings.hotkeys = draft.clone();
                });
                self.hotkey_draft = self.settings.hotkeys.clone();
                self.state.apply_hotkeys();
            }
        });

        for (_, message) in validation {
            ui.text(message).text_sm().muted();
        }
        for (action, message) in self.state.hotkey_errors() {
            ui.text(format!("{}：{message}", action.label()))
                .text_sm()
                .muted();
        }
        self.hotkey_draft = draft;
    }

    fn render_update_settings(&mut self, ui: &mut Ui<'_>) {
        ui.heading("版本更新");
        if ui
            .button(if self.update_checking {
                "正在检查…"
            } else {
                "检查更新"
            })
            .disabled(self.update_checking)
            .clicked()
        {
            self.check_for_updates();
        }
        if let Some(result) = &self.update_result {
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                ui.text(result.summary()).text_sm();
                if let Some(url) = &result.release_url {
                    if ui.button("复制下载页").small().outline().clicked() {
                        ui.copy_text(url);
                    }
                }
            });
        }
    }

    fn check_for_updates(&mut self) {
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        self.update_result = None;
        let use_proxy = self.settings.use_network_proxy;
        let sender = self.sender.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let result = crate::update::check_latest_release(crate::VERSION, use_proxy);
            let _ = sender.send(AppEvent::UpdateCheck(result));
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    fn previous_page(&self) -> Page {
        self.previous_page
    }

    fn search(&mut self) {
        let query = self.search_query.trim().to_owned();
        if query.is_empty() || self.busy {
            return;
        }
        self.page = Page::Search;
        self.search_revision = self.search_revision.wrapping_add(1);
        let revision = self.search_revision;
        let channel = self.search_channel;
        let use_proxy = self.settings.use_network_proxy;
        let sender = self.sender.clone();
        let waker = self.waker.clone();
        self.busy = true;
        self.search_status = Some(format!("正在搜索 {}…", channel.label()));

        thread::spawn(move || {
            let result = crate::online::search(&query, channel, SEARCH_LIMIT, use_proxy);
            let _ = sender.send(AppEvent::Search { revision, result });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    fn load_playlists(&mut self, next_page: bool) {
        if self.busy {
            return;
        }
        if next_page {
            self.playlist_page = if self.playlist_page >= 5 {
                1
            } else {
                self.playlist_page + 1
            };
        }
        self.content_revision = self.content_revision.wrapping_add(1);
        let revision = self.content_revision;
        let page = self.playlist_page;
        let channel = self.search_channel;
        let proxy = self.settings.use_network_proxy;
        let sender = self.sender.clone();
        let waker = self.waker.clone();
        self.busy = true;
        self.status = Some("正在加载推荐歌单…".to_owned());
        thread::spawn(move || {
            let result = crate::online::playlists(channel, proxy, page);
            let _ = sender.send(AppEvent::Playlists { revision, result });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    fn load_rankings(&mut self) {
        if self.busy {
            return;
        }
        self.content_revision = self.content_revision.wrapping_add(1);
        let revision = self.content_revision;
        let channel = self.search_channel;
        let proxy = self.settings.use_network_proxy;
        let sender = self.sender.clone();
        let waker = self.waker.clone();
        self.busy = true;
        self.status = Some("正在加载排行榜…".to_owned());
        thread::spawn(move || {
            let result = crate::online::rankings(proxy).map(|items| {
                items
                    .into_iter()
                    .filter(|item| item.channel == channel)
                    .collect()
            });
            let _ = sender.send(AppEvent::Rankings { revision, result });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    fn open_ranking(&mut self, ranking: PlatformRanking) {
        self.selected_ranking = Some(ranking.clone());
        self.ranking_tracks.clear();
        self.content_revision = self.content_revision.wrapping_add(1);
        let revision = self.content_revision;
        let proxy = self.settings.use_network_proxy;
        let sender = self.sender.clone();
        let waker = self.waker.clone();
        self.busy = true;
        self.status = Some(format!("正在加载 {}…", ranking.name));
        thread::spawn(move || {
            let result = crate::online::ranking_tracks(&ranking, proxy);
            let _ = sender.send(AppEvent::RankingTracks { revision, result });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    fn open_playlist(&mut self, playlist: PlatformPlaylist) {
        self.selected_playlist = Some(playlist.clone());
        self.selected_imported_playlist = None;
        self.playlist_tracks.clear();
        self.content_revision = self.content_revision.wrapping_add(1);
        let revision = self.content_revision;
        let proxy = self.settings.use_network_proxy;
        let sender = self.sender.clone();
        let waker = self.waker.clone();
        self.busy = true;
        self.status = Some(format!("正在加载歌单 {}…", playlist.name));
        thread::spawn(move || {
            let result = crate::online::playlist_tracks(&playlist, proxy);
            let _ = sender.send(AppEvent::PlaylistTracks { revision, result });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    fn import_playlist(&mut self, path: &std::path::Path) {
        let result = (|| {
            let bytes = std::fs::read(path).map_err(|error| format!("读取歌单失败：{error}"))?;
            let extension = path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default();
            let (playlists, backup_settings) = if extension.eq_ignore_ascii_case("m3u")
                || extension.eq_ignore_ascii_case("m3u8")
            {
                let name = path
                    .file_stem()
                    .and_then(|value| value.to_str())
                    .unwrap_or("导入歌单");
                (
                    wcmusic_core::parse_m3u(&bytes, name)
                        .map_err(|error| error.to_string())?
                        .playlists,
                    None,
                )
            } else {
                let backup = wcmusic_core::parse_lx_music_backup(&bytes)
                    .map_err(|error| error.to_string())?;
                (backup.playlists, Some(backup.settings))
            };
            if playlists.is_empty() && backup_settings.is_none() {
                return Err("文件中没有可导入的歌单".to_owned());
            }
            self.settings = self.state.update_settings(|settings| {
                if let Some(backup_settings) = backup_settings.as_ref() {
                    settings.merge_lx_music_settings(backup_settings);
                }
                for playlist in playlists {
                    if let Some(index) = settings
                        .imported_playlists
                        .iter()
                        .position(|saved| saved.id == playlist.id)
                    {
                        settings.imported_playlists[index] = playlist;
                    } else {
                        settings.imported_playlists.push(playlist);
                    }
                }
            });
            if let Some(selected_id) = self
                .selected_imported_playlist
                .as_ref()
                .map(|playlist| playlist.id.clone())
            {
                if let Some(updated) = self
                    .settings
                    .imported_playlists
                    .iter()
                    .find(|playlist| playlist.id == selected_id)
                    .cloned()
                {
                    self.playlist_tracks = updated.tracks.clone();
                    self.selected_imported_playlist = Some(updated);
                }
            }
            self.hotkey_draft = self.settings.hotkeys.clone();
            self.state.with_playback(|player| {
                player.set_volume(self.settings.volume);
                player.set_spatial(
                    self.settings.spatial_audio_enabled,
                    self.settings.spatial_audio_strength,
                );
            });
            self.state.apply_hotkeys();
            self.volume = self.settings.volume;
            Ok(format!(
                "已导入歌单：{}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ))
        })();
        self.status = Some(result.unwrap_or_else(|error| error));
    }

    fn play_queue(&mut self, queue: Arc<[Track]>, index: usize) {
        let Some(track) = queue.get(index).cloned() else {
            return;
        };
        let settings = self.state.settings();
        let (scripts, aggregate_sources) = self
            .state
            .with_sources(|sources| sources.playback_sources(settings.aggregate_sources));
        match self.state.with_playback(|player| {
            player.play(
                track.clone(),
                settings.quality_index,
                settings.use_network_proxy,
                scripts.into(),
                aggregate_sources,
            )
        }) {
            Ok(_) => {
                self.queue = queue;
                self.queue_index = index;
                if self.page != Page::NowPlaying {
                    self.previous_page = self.page;
                }
                self.page = Page::NowPlaying;
                self.snapshot = self.state.with_playback(|player| player.snapshot());
                self.lyrics_sampled_at = Instant::now();
                self.active_lyric_index = None;
                self.lyric_line_transition = None;
                self.load_track_artwork(Some(track.clone()));
                self.load_lyrics(track, settings.use_network_proxy);
            }
            Err(error) => self.status = Some(error),
        }
    }

    fn load_lyrics(&mut self, track: Track, use_proxy: bool) {
        self.lyrics_revision = self.lyrics_revision.wrapping_add(1);
        let revision = self.lyrics_revision;
        self.lyrics.clear();
        self.active_lyric_index = None;
        self.lyric_line_transition = None;
        self.lyric_overlay_revision = self.lyric_overlay_revision.wrapping_add(1);
        self.lyrics_status = Some("正在获取歌词…".to_owned());
        let sender = self.sender.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            let result = crate::lyrics::fetch_lyrics(&track, use_proxy);
            let _ = sender.send(AppEvent::Lyrics { revision, result });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    fn toggle_play(&mut self) {
        if let Err(error) = self.state.with_playback(|player| player.toggle()) {
            self.status = Some(error);
        }
        self.refresh_snapshot();
    }

    fn seek(&mut self, milliseconds: u64) {
        if let Err(error) = self
            .state
            .with_playback(|player| player.seek_ms(milliseconds))
        {
            self.status = Some(error);
        }
    }

    fn set_volume(&mut self, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        self.state.with_playback(|player| player.set_volume(volume));
        self.volume = volume;
        self.settings = self.state.update_settings(|settings| {
            settings.volume = volume;
            if volume > 0.0 {
                settings.volume_before_mute = volume;
            }
        });
    }

    fn advance(&mut self, previous: bool) {
        let next = queue_index(
            self.queue.len(),
            self.queue_index,
            self.settings.playback_mode,
            previous,
            false,
        );
        if let Some(index) = next {
            self.play_queue(self.queue.clone(), index);
        }
    }

    fn set_playback_mode(&mut self, mode: PlaybackMode) {
        self.settings = self.state.update_settings(|settings| {
            settings.playback_mode = mode;
        });
    }

    fn toggle_favorite(&mut self, track: &Track) {
        let folder = self.favorite_folder.clone();
        self.settings = self.state.update_settings(|settings| {
            let existing = settings
                .saved_tracks
                .iter()
                .position(|saved| saved.matches(&folder, track));
            match existing {
                Some(index) => {
                    settings.saved_tracks.remove(index);
                }
                None => settings
                    .saved_tracks
                    .push(SavedTrack::new(folder, track.clone())),
            }
        });
    }

    fn render_track_list(&mut self, ui: &mut Ui<'_>, items: Vec<Track>) {
        let action = tracks::render(
            ui,
            &items,
            &self.favorite_folder,
            &self.settings.saved_tracks,
        );
        let Some(action) = action else {
            return;
        };

        match action {
            tracks::TrackAction::Play(index) => {
                self.play_queue(Arc::from(items), index);
            }
            tracks::TrackAction::PlayNext(index) => {
                let Some(track) = items.get(index).cloned() else {
                    return;
                };
                if self.queue.is_empty() || self.snapshot.current.is_none() {
                    self.play_queue(Arc::from([track]), 0);
                } else {
                    let mut queue = self.queue.to_vec();
                    let insert_index = (self.queue_index + 1).min(queue.len());
                    queue.insert(insert_index, track);
                    self.queue = Arc::from(queue);
                    self.status = Some("已添加到下一首播放".to_owned());
                }
            }
            tracks::TrackAction::ToggleFavorite(index) => {
                if let Some(track) = items.get(index) {
                    self.toggle_favorite(track);
                }
            }
            tracks::TrackAction::AddToFolder(index, folder) => {
                if let Some(track) = items.get(index).cloned() {
                    self.settings = self.state.update_settings(|settings| {
                        if !settings
                            .saved_tracks
                            .iter()
                            .any(|saved| saved.matches(&folder, &track))
                        {
                            settings.saved_tracks.push(SavedTrack::new(folder, track));
                        }
                    });
                }
            }
        }
    }

    fn toggle_playlist_favorite(&mut self, playlist: PlatformPlaylist) {
        self.settings = self.state.update_settings(|settings| {
            if let Some(index) = settings
                .saved_playlists
                .iter()
                .position(|saved| saved.matches(&playlist))
            {
                settings.saved_playlists.remove(index);
            } else {
                settings.saved_playlists.push(SavedPlaylist::new(playlist));
            }
        });
    }

    fn refresh_snapshot(&mut self) {
        self.snapshot = self.state.with_playback(|player| player.snapshot());
        self.volume = self.snapshot.volume;
        self.lyrics_sampled_at = Instant::now();
        self.lyric_overlay_revision = self.lyric_overlay_revision.wrapping_add(1);
    }

    fn load_track_artwork(&mut self, track: Option<Track>) {
        self.artwork_revision = self.artwork_revision.wrapping_add(1);
        let revision = self.artwork_revision;
        self.artwork = None;
        self.artwork_key = track.as_ref().map(track_key);

        let Some(mut track) = track else {
            return;
        };

        let use_proxy = self.settings.use_network_proxy;
        let sender = self.sender.clone();
        let waker = self.waker.clone();
        thread::spawn(move || {
            if track.artwork_uri.is_none() {
                track.artwork_uri = crate::online::track_artwork_uri(&track, use_proxy)
                    .ok()
                    .flatten();
            }

            let bitmap = crate::playback::artwork_path(&track, use_proxy)
                .ok()
                .flatten()
                .and_then(|path| std::fs::read(path).ok())
                .and_then(|bytes| image::load_from_memory(&bytes).ok())
                .and_then(|image| {
                    let image = image.into_rgba8();
                    let (width, height) = image.dimensions();
                    cpui::Bitmap::from_rgba(width, height, image.into_raw())
                });

            let _ = sender.send(AppEvent::Artwork { revision, bitmap });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    fn sync_track_artwork(&mut self) {
        let current = self.snapshot.current.clone();
        if current.as_ref().map(track_key) != self.artwork_key {
            self.load_track_artwork(current);
        }
    }

    fn load_remote_artwork(&mut self, key: String, uri: String) {
        if self.artwork_cache.contains_key(&key) || !self.artwork_pending.insert(key.clone()) {
            return;
        }
        let sender = self.sender.clone();
        let waker = self.waker.clone();
        let proxy = self.settings.use_network_proxy;
        let cache_id = key.clone();
        thread::spawn(move || {
            let bitmap = crate::playback::artwork_path_for_uri(&uri, &cache_id, proxy)
                .ok()
                .and_then(|path| std::fs::read(path).ok())
                .and_then(|bytes| image::load_from_memory(&bytes).ok())
                .and_then(|image| {
                    let image = image.into_rgba8();
                    let (width, height) = image.dimensions();
                    cpui::Bitmap::from_rgba(width, height, image.into_raw())
                });
            let _ = sender.send(AppEvent::RemoteArtwork { key, bitmap });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    fn make_lyric_overlay_frame(&mut self) -> lyrics_overlay::FrameState {
        let now = Instant::now();
        let elapsed_ms = now
            .saturating_duration_since(self.lyrics_sampled_at)
            .as_millis()
            .min(400) as u64;
        let position_ms = crate::lyrics::karaoke_position_ms(
            crate::lyrics::extrapolate_position_ms(
                self.snapshot.position_ms,
                self.snapshot.playing,
                elapsed_ms,
            )
            .saturating_add_signed(self.settings.lyrics.offset_ms),
            self.settings.lyrics.karaoke,
        );
        let current_index = (!self.lyrics.is_empty()).then(|| {
            self.lyrics
                .partition_point(|line| line.time_ms <= position_ms)
                .saturating_sub(1)
                .min(self.lyrics.len() - 1)
        });

        if current_index != self.active_lyric_index {
            self.lyric_line_transition = match (self.active_lyric_index, current_index) {
                (Some(from), Some(to))
                    if self.settings.lyrics.animation == crate::lyrics::LyricsAnimation::Slide =>
                {
                    Some((from, to, now))
                }
                _ => None,
            };
            self.active_lyric_index = current_index;
        }

        let transition = self.lyric_line_transition.and_then(|(from, to, started)| {
            let progress =
                (now.saturating_duration_since(started).as_secs_f32() / 0.22).clamp(0.0, 1.0);
            (progress < 1.0).then_some((from, to, progress))
        });
        if self.lyric_line_transition.is_some() && transition.is_none() {
            self.lyric_line_transition = None;
        }

        self.lyric_overlay_revision = self.lyric_overlay_revision.wrapping_add(1);
        let line = |index: Option<usize>| {
            index.and_then(|index| self.lyrics.get(index)).map(|line| {
                let translation = self
                    .settings
                    .lyrics
                    .show_translation
                    .then(|| line.translation.clone())
                    .flatten();
                lyrics_overlay::Line::new(line.text.clone(), translation)
            })
        };
        let progress = current_index.map_or(0.0, |index| {
            let line = &self.lyrics[index];
            let next_time_ms = self
                .lyrics
                .get(index + 1)
                .map(|next| next.time_ms)
                .unwrap_or_else(|| {
                    self.snapshot
                        .current
                        .as_ref()
                        .map_or(line.time_ms, |track| track.duration_ms)
                });
            crate::lyrics::lyric_line_progress(position_ms, line.time_ms, next_time_ms)
        });

        lyrics_overlay::FrameState {
            style: self.settings.lyrics.clone(),
            previous: line(current_index.and_then(|index| index.checked_sub(1))),
            active: line(current_index),
            next: line(
                current_index
                    .and_then(|index| (index + 1 < self.lyrics.len()).then_some(index + 1)),
            ),
            outgoing: transition
                .and_then(|(from, to, _)| (from != to).then(|| line(Some(from))).flatten()),
            transition: transition.map(|(_, _, progress)| progress),
            progress,
            revision: self.lyric_overlay_revision,
        }
    }

    fn toggle_lyrics_lock(&mut self) {
        self.settings = self.state.update_settings(|settings| {
            settings.lyrics.locked = !settings.lyrics.locked;
        });
        if self.settings.lyrics.locked {
            self.flush_lyrics_window_position();
        }
        self.lyric_overlay_revision = self.lyric_overlay_revision.wrapping_add(1);
        self.status = Some(if self.settings.lyrics.locked {
            "桌面歌词已锁定".to_owned()
        } else {
            "桌面歌词可拖动，右键可锁定".to_owned()
        });
    }

    fn save_lyrics_window_position(&mut self, position: Option<(f32, f32)>) {
        let Some(position) = position else {
            return;
        };
        let moved = self.lyrics_last_window_position.is_some_and(|previous| {
            (position.0 - previous.0).abs() > 1.0 || (position.1 - previous.1).abs() > 1.0
        });
        self.lyrics_last_window_position = Some(position);
        if moved && !self.settings.lyrics.locked {
            self.lyrics_position_dirty = true;
        }
        if !self.lyrics_position_dirty
            || self.lyrics_position_saved_at.elapsed() < Duration::from_millis(300)
        {
            return;
        }

        self.lyrics_position_saved_at = Instant::now();
        self.lyrics_position_dirty = false;
        self.settings = self.state.update_settings(|settings| {
            settings.lyrics.window_x = Some(position.0);
            settings.lyrics.window_y = Some(position.1);
        });
    }

    fn flush_lyrics_window_position(&mut self) {
        if !self.lyrics_position_dirty {
            return;
        }
        let Some((x, y)) = self.lyrics_last_window_position else {
            self.lyrics_position_dirty = false;
            return;
        };
        self.settings = self.state.update_settings(|settings| {
            settings.lyrics.window_x = Some(x);
            settings.lyrics.window_y = Some(y);
        });
        self.lyrics_position_dirty = false;
        self.lyrics_position_saved_at = Instant::now();
    }

    fn initialize_runtime(&mut self, app: &mut AppControl<'_>) {
        if !self.home_loaded {
            self.home_loaded = true;
            self.load_playlists(false);
        }
        if self.waker.is_none() {
            let waker = app.waker();
            let sender = self.sender.clone();
            let state = self.state.clone();
            let thread_waker = waker.clone();
            thread::Builder::new()
                .name("wcmusic-cpui-player-poll".to_owned())
                .spawn(move || {
                    loop {
                        let interval = if state.settings().lyrics_enabled {
                            PLAYER_POLL_INTERVAL
                        } else {
                            Duration::from_millis(180)
                        };
                        thread::sleep(interval);
                        let snapshot = state.with_playback(|player| player.snapshot());
                        if sender.send(AppEvent::Playback(snapshot)).is_err() {
                            break;
                        }
                        thread_waker.wake();
                    }
                })
                .expect("启动播放状态监听线程失败");
            self.waker = Some(waker);
        }

        if !self.hotkeys_initialized {
            self.hotkeys_initialized = true;
            let sender = self.sender.clone();
            let waker = self.waker.clone();
            if let Some(service) = HotKeyService::start(move |action| {
                let _ = sender.send(AppEvent::Hotkey(action));
                if let Some(waker) = &waker {
                    waker.wake();
                }
            }) {
                self.state.install_hotkeys(service);
            }
        }

        if !self.tray_initialized {
            self.tray_initialized = true;
            match Tray::new(APP_ID, &app_icon()) {
                Ok(tray) => {
                    tray.wake_with(app.waker());
                    tray.set_tooltip("WCMusic");
                    tray.set_menu(
                        &TrayMenu::new()
                            .item(TrayItem::new("show", "显示主界面"))
                            .separator()
                            .item(TrayItem::new("quit", "退出")),
                    );
                    self.tray = Some(tray);
                }
                Err(error) => {
                    eprintln!("创建系统托盘失败：{error}");
                }
            }
        }

        if self.hide_requested {
            self.hide_requested = false;
            if self.tray.is_some() {
                app.hide_window(Window::MAIN);
            } else {
                app.close_window(Window::MAIN);
            }
        }

        if let Some(tray) = &self.tray {
            for event in tray.events() {
                match event {
                    TrayEvent::Clicked => {
                        app.open_window(Window::MAIN, window_options(self.settings.dark_theme))
                    }
                    TrayEvent::Menu(id) if id == "show" => {
                        app.open_window(Window::MAIN, window_options(self.settings.dark_theme));
                    }
                    TrayEvent::Menu(id) if id == "quit" => app.quit(),
                    _ => {}
                }
            }
        }
    }

    fn handle_events(&mut self) {
        loop {
            let event = match self.receiver.try_recv() {
                Ok(event) => event,
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            };
            match event {
                AppEvent::Search { revision, result } if revision == self.search_revision => {
                    self.busy = false;
                    match result {
                        Ok(tracks) => {
                            self.search_status = Some(format!("找到 {} 首歌曲", tracks.len()));
                            self.search_results = tracks;
                        }
                        Err(error) => self.search_status = Some(error),
                    }
                }
                AppEvent::Lyrics { revision, result } if revision == self.lyrics_revision => {
                    match result {
                        Ok(lines) => {
                            self.lyrics = lines;
                            self.lyrics_status = None;
                            self.active_lyric_index = None;
                            self.lyric_line_transition = None;
                            self.lyrics_following = true;
                            self.lyrics_scroll_idle_at = None;
                            self.lyric_overlay_revision =
                                self.lyric_overlay_revision.wrapping_add(1);
                        }
                        Err(error) => self.lyrics_status = Some(error),
                    }
                }
                AppEvent::Artwork { revision, bitmap } if revision == self.artwork_revision => {
                    self.artwork = bitmap;
                }
                AppEvent::RemoteArtwork { key, bitmap } => {
                    self.artwork_pending.remove(&key);
                    if let Some(bitmap) = bitmap {
                        self.artwork_cache.insert(key, bitmap);
                    }
                }
                AppEvent::Rankings { revision, result } if revision == self.content_revision => {
                    self.busy = false;
                    match result {
                        Ok(rankings) => {
                            self.rankings = rankings;
                            for ranking in self.rankings.clone() {
                                if let Some(uri) = ranking.artwork_uri.as_deref() {
                                    self.load_remote_artwork(
                                        ranking_artwork_key(&ranking),
                                        uri.to_owned(),
                                    );
                                }
                            }
                            self.status = None;
                        }
                        Err(error) => self.status = Some(error),
                    }
                }
                AppEvent::RankingTracks { revision, result }
                    if revision == self.content_revision =>
                {
                    self.busy = false;
                    match result {
                        Ok(tracks) => {
                            self.ranking_tracks = tracks;
                            self.status = None;
                        }
                        Err(error) => self.status = Some(error),
                    }
                }
                AppEvent::Playlists { revision, result } if revision == self.content_revision => {
                    self.busy = false;
                    match result {
                        Ok(playlists) => {
                            self.playlists = playlists;
                            for playlist in self.playlists.clone() {
                                if let Some(uri) = playlist.artwork_uri.as_deref() {
                                    self.load_remote_artwork(
                                        playlist_artwork_key(&playlist),
                                        uri.to_owned(),
                                    );
                                }
                            }
                            self.status = None;
                        }
                        Err(error) => self.status = Some(error),
                    }
                }
                AppEvent::PlaylistTracks { revision, result }
                    if revision == self.content_revision =>
                {
                    self.busy = false;
                    match result {
                        Ok(tracks) => {
                            self.playlist_tracks = tracks;
                            self.status = None;
                        }
                        Err(error) => self.status = Some(error),
                    }
                }
                AppEvent::Playback(snapshot) => {
                    let finished = snapshot.finished && !self.snapshot.finished;
                    self.snapshot = snapshot;
                    self.lyrics_sampled_at = Instant::now();
                    self.lyric_overlay_revision = self.lyric_overlay_revision.wrapping_add(1);
                    if finished {
                        let next = queue_index(
                            self.queue.len(),
                            self.queue_index,
                            self.settings.playback_mode,
                            false,
                            true,
                        );
                        if let Some(index) = next {
                            self.play_queue(self.queue.clone(), index);
                        }
                    }
                }
                AppEvent::Hotkey(action) => self.handle_hotkey(action),
                AppEvent::UpdateCheck(result) => {
                    self.update_checking = false;
                    self.update_result = Some(result);
                }
                _ => {}
            }
        }
    }

    fn handle_hotkey(&mut self, action: HotKeyAction) {
        match action {
            HotKeyAction::Previous => self.advance(true),
            HotKeyAction::Next => self.advance(false),
            HotKeyAction::TogglePlay => self.toggle_play(),
            HotKeyAction::VolumeUp => self.set_volume(self.volume + 0.05),
            HotKeyAction::VolumeDown => self.set_volume(self.volume - 0.05),
            HotKeyAction::Mute => self.set_volume(if self.volume == 0.0 {
                self.settings.volume_before_mute
            } else {
                0.0
            }),
            HotKeyAction::SeekForward => self.seek(self.snapshot.position_ms.saturating_add(5000)),
            HotKeyAction::SeekBackward => self.seek(self.snapshot.position_ms.saturating_sub(5000)),
            HotKeyAction::ToggleLyrics => {
                if self.settings.lyrics_enabled {
                    self.flush_lyrics_window_position();
                }
                self.settings = self.state.update_settings(|settings| {
                    settings.lyrics_enabled = !settings.lyrics_enabled;
                });
            }
            HotKeyAction::ToggleWindow => self.hide_requested = true,
        }
    }
}

impl App for Desktop {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if ui.window() == lyrics_window_id() {
            let position = ui.window_position();
            self.save_lyrics_window_position(position);
            let frame = self.make_lyric_overlay_frame();
            let locked = frame.style.locked;
            let toggled_lock = lyrics_overlay::render(ui, &frame);
            self.lyric_overlay_frame = Some(frame);
            if toggled_lock && !locked {
                self.toggle_lyrics_lock();
            }
            return;
        }

        let light = theme::theme(false);
        let dark = theme::theme(true);
        let theme = if self.settings.dark_theme {
            dark
        } else {
            light
        };
        ui.set_themes(light, dark);

        ui.column()
            .w_fill()
            .h_fill()
            .bg(theme.background)
            .text_color(theme.foreground)
            .children(|ui| {
                self.render_title_bar(ui, theme);
                ui.row().w_fill().h_fill().children(|ui| {
                    self.render_sidebar(ui, theme);
                    self.render_content(ui, theme);
                });
                let favorite = self.snapshot.current.as_ref().is_some_and(|track| {
                    self.settings
                        .saved_tracks
                        .iter()
                        .any(|saved| saved.matches(&self.favorite_folder, track))
                });
                if let Some(action) = player_bar::render(
                    ui,
                    &self.snapshot,
                    &mut self.volume,
                    favorite,
                    self.settings.playback_mode,
                    self.settings.lyrics_enabled,
                    self.settings.lyrics.locked,
                ) {
                    match action {
                        player_bar::PlayerAction::Toggle => self.toggle_play(),
                        player_bar::PlayerAction::Previous => self.advance(true),
                        player_bar::PlayerAction::Next => self.advance(false),
                        player_bar::PlayerAction::Seek(position) => self.seek(position),
                        player_bar::PlayerAction::Volume(volume) => self.set_volume(volume),
                        player_bar::PlayerAction::OpenDetails => {
                            self.previous_page = self.page;
                            self.page = Page::NowPlaying;
                        }
                        player_bar::PlayerAction::ToggleFavorite => {
                            if let Some(track) = self.snapshot.current.clone() {
                                self.toggle_favorite(&track);
                            }
                        }
                        player_bar::PlayerAction::CyclePlaybackMode => {
                            self.set_playback_mode(self.settings.playback_mode.next());
                        }
                        player_bar::PlayerAction::ToggleLyrics => {
                            if self.settings.lyrics_enabled {
                                self.flush_lyrics_window_position();
                            }
                            self.settings = self.state.update_settings(|settings| {
                                settings.lyrics_enabled = !settings.lyrics_enabled;
                            });
                            self.lyric_overlay_revision =
                                self.lyric_overlay_revision.wrapping_add(1);
                            self.status = Some(if self.settings.lyrics_enabled {
                                "已开启桌面歌词".to_owned()
                            } else {
                                "已关闭桌面歌词".to_owned()
                            });
                        }
                        player_bar::PlayerAction::ToggleLyricsLock => self.toggle_lyrics_lock(),
                    }
                }
            });
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.initialize_runtime(app);
        self.handle_events();
        self.sync_track_artwork();

        let lyrics_window = lyrics_window_id();
        let lyrics_window_open = app.windows().contains(&lyrics_window);
        if self.settings.lyrics_enabled {
            if !lyrics_window_open {
                app.open_window(lyrics_window, lyrics_window_options(&self.settings.lyrics));
            } else if self.settings.lyrics.hide_when_paused && !self.snapshot.playing {
                if app.is_window_visible(lyrics_window) {
                    app.hide_window(lyrics_window);
                }
            } else if !app.is_window_visible(lyrics_window) {
                app.show_window(lyrics_window);
            }
        } else if lyrics_window_open {
            self.flush_lyrics_window_position();
            app.close_window(lyrics_window);
        }
    }

    fn paint(&mut self, tag: u32, frame: &mut cpui::Frame<'_>, rect: cpui::Rect) {
        if tag == 0 {
            if let Some(overlay) = &self.lyric_overlay_frame {
                lyrics_overlay::paint(frame, rect, overlay);
            }
        }
    }

    fn close_requested(&mut self, window: Window) -> bool {
        if window == lyrics_window_id() {
            self.flush_lyrics_window_position();
            self.settings = self.state.update_settings(|settings| {
                settings.lyrics_enabled = false;
            });
            return true;
        }

        if self.tray.is_some() {
            self.hide_requested = true;
            false
        } else {
            true
        }
    }
}

fn validate_hotkeys(settings: &crate::settings::HotKeySettings) -> Vec<(HotKeyAction, String)> {
    let mut validation = Vec::new();
    let mut bindings = HashMap::new();

    for action in HotKeyAction::ALL {
        let binding = settings.binding(action).trim();
        if binding.is_empty() {
            continue;
        }

        match crate::hotkey::binding_to_vk(binding) {
            Ok(key) => {
                if let Some(previous) = bindings.insert(key, action) {
                    validation.push((
                        action,
                        format!(
                            "{} 与 {} 使用了相同快捷键",
                            previous.label(),
                            action.label()
                        ),
                    ));
                }
            }
            Err(error) => validation.push((action, error)),
        }
    }

    validation
}

fn should_follow_lyrics(scroll_top: f32, active_line: Option<usize>, line_count: usize) -> bool {
    let (Some(active_line), Some(last_line)) = (active_line, line_count.checked_sub(1)) else {
        return false;
    };
    let aligned_line = (scroll_top.max(0.0) / DETAIL_LYRIC_ROW_HEIGHT).round();
    let line_position = scroll_top.max(0.0) / DETAIL_LYRIC_ROW_HEIGHT;
    if (line_position - aligned_line).abs() > 0.18 {
        return false;
    }
    (aligned_line as usize).min(last_line).abs_diff(active_line) <= 1
}

#[cfg(test)]
mod tests {
    use super::{DETAIL_LYRIC_ROW_HEIGHT, should_follow_lyrics, validate_hotkeys};
    use crate::hotkey::HotKeyAction;
    use crate::settings::HotKeySettings;

    #[test]
    fn lyric_follow_relocks_on_the_current_line_or_a_neighbor() {
        for row in [7.0, 8.0, 9.0] {
            assert!(should_follow_lyrics(
                row * DETAIL_LYRIC_ROW_HEIGHT,
                Some(8),
                20,
            ));
        }
    }

    #[test]
    fn lyric_follow_stays_unlocked_when_far_from_playback_or_between_rows() {
        assert!(!should_follow_lyrics(
            6.0 * DETAIL_LYRIC_ROW_HEIGHT,
            Some(8),
            20,
        ));
        assert!(!should_follow_lyrics(
            8.0 * DETAIL_LYRIC_ROW_HEIGHT + 60.0,
            Some(8),
            20,
        ));
        assert!(!should_follow_lyrics(0.0, None, 20));
    }

    #[test]
    fn hotkey_validation_rejects_duplicate_bindings() {
        let mut settings = HotKeySettings::default();
        settings.set_binding(HotKeyAction::Next, "ctrl-alt-left".to_owned());

        let errors = validate_hotkeys(&settings);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].0, HotKeyAction::Next);
    }
}

fn lyrics_window_id() -> Window {
    Window::named("lyrics")
}

fn lyrics_window_options(style: &crate::lyrics::LyricsStyle) -> Options {
    let options = Options::new("WCMusic 桌面歌词")
        .size(style.window_width, style.window_height)
        .min_size(360, 120)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .focused(false)
        .click_through(style.locked)
        .always_on_top(style.always_on_top)
        .skip_taskbar(true)
        .app_id(APP_ID)
        .appearance(Appearance::System)
        .themes(theme::theme(false), theme::theme(true))
        .font(FontSpec::Bytes(include_bytes!(
            "../../../../assets/fonts/MiSans-Regular.ttf"
        )))
        .font(FontSpec::Bytes(include_bytes!(
            "../../../../assets/fonts/MiSans-Medium.ttf"
        )))
        .font(FontSpec::Bytes(include_bytes!(
            "../../../../assets/fonts/MiSans-Semibold.ttf"
        )))
        .font(FontSpec::Bytes(include_bytes!(
            "../../../../assets/fonts/MiSans-Bold.ttf"
        )));

    match (style.window_x, style.window_y) {
        (Some(x), Some(y)) => options.position(x, y),
        _ => options.centered(),
    }
}

fn track_key(track: &Track) -> String {
    format!("{:?}:{}", track.source, track.id)
}

fn playlist_artwork_key(playlist: &PlatformPlaylist) -> String {
    format!("playlist-{:?}-{}", playlist.channel, playlist.id)
}

fn ranking_artwork_key(ranking: &PlatformRanking) -> String {
    format!("ranking-{:?}-{}", ranking.channel, ranking.id)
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
        PlaybackMode::Shuffle if len == 1 => Some(0),
        PlaybackMode::Shuffle => {
            let pick = fastrand::usize(..len - 1);
            Some(if pick >= index { pick + 1 } else { pick })
        }
        PlaybackMode::ListLoop if previous => Some(index.checked_sub(1).unwrap_or(len - 1)),
        PlaybackMode::ListLoop => Some((index + 1) % len),
        PlaybackMode::SingleLoop if automatic => Some(index),
        _ if previous => index.checked_sub(1),
        _ => (index + 1 < len).then_some(index + 1),
    }
}

fn sidebar_color(dark: bool) -> cpui::Color {
    cpui::Color::hex(if dark { 0x1B1E23 } else { 0xEAF1F6 })
}

fn app_icon() -> cpui::Bitmap {
    let image = image::load_from_memory(include_bytes!("../../../../assets/icons/app_icon.png"))
        .expect("读取 WCMusic 图标失败")
        .into_rgba8();
    let (width, height) = image.dimensions();
    cpui::Bitmap::from_rgba(width, height, image.into_raw()).expect("创建 WCMusic 图标失败")
}
