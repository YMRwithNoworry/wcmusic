use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ely_core::{
    forms::{Input, InputEvent, Slider, TextInput},
    layout::{ScrollArea, Scrollbar},
    menus::{ContextMenu, Menu, MenuItem},
    primitives::{FocusScope, Icon, IconName},
    shell::{WindowControls, drag_region},
    theme::{ActiveTheme as _, ControlSize, IconSize, Mode},
};
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use wcmusic_core::{
    OnlineSearchChannel, PlatformPlaylist, PlatformRanking, Track, TrackSource,
    parse_lx_music_backup,
};

use crate::lyrics::LyricLine;
use crate::settings::{AppSettings, PlaybackMode, SavedPlaylist, SavedTrack};
use crate::source::{self, SourceId, SourceView};
use crate::state::AppState;
use crate::{VERSION, online, playback};

mod controls;
mod fluid;
mod network_library;
mod overlay;
mod platform;
mod player;
mod preferences;
mod theme;

use controls::{Button, ButtonStyle, h_flex, v_flex};
use overlay::Overlay;
pub(crate) use platform::Platform;
use platform::PlatformEvent;
use player::Player;
use preferences::Preferences;

pub(crate) use theme::apply_brand_theme;

const NOW_PLAYING_LYRIC_ROW_HEIGHT: f32 = 78.0;
const NOW_PLAYING_LYRIC_TOP_PADDING: f32 = 280.0;
const LYRIC_RELOCK_ALIGNMENT_TOLERANCE: f32 = 0.2;
const MOUSE_WHEEL_SCROLL_DURATION: Duration = Duration::from_millis(150);
const TRACK_INDEX_COLUMN_WIDTH: f32 = 28.0;
const TRACK_ALBUM_COLUMN_WIDTH: f32 = 160.0;
const TRACK_DURATION_COLUMN_WIDTH: f32 = 44.0;
const TRACK_FAVORITE_COLUMN_WIDTH: f32 = 24.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Search,
    Library,
    Network,
    Rankings,
    Favorites,
    Sources,
    NowPlaying,
    Settings,
}

impl Page {
    const NAV: [(Self, &'static str); 8] = [
        (Self::Search, "搜索音乐"),
        (Self::Home, "发现音乐"),
        (Self::Library, "本地曲库"),
        (Self::Network, "网络曲库"),
        (Self::Rankings, "排行榜"),
        (Self::Favorites, "我的收藏"),
        (Self::Sources, "音源管理"),
        (Self::Settings, "设置"),
    ];
}

impl Page {
    fn icon(self) -> IconName {
        match self {
            Self::Home => IconName::Music,
            Self::Search => IconName::Search,
            Self::Network | Self::Library => IconName::Library,
            Self::Rankings => IconName::ChartLine,
            Self::Favorites => IconName::Heart,
            Self::Sources => IconName::Puzzle,
            Self::NowPlaying => IconName::List,
            Self::Settings => IconName::Settings,
        }
    }
}

struct PageSnapshot {
    page: Page,
    selected_playlist: Option<PlatformPlaylist>,
    playlist_tracks: Vec<Track>,
    selected_ranking: Option<PlatformRanking>,
    ranking_tracks: Arc<[Track]>,
    status: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MouseScrollRegion {
    Lyrics,
    Preferences,
    PlaylistDetail,
    Rankings,
    RankingTracks,
    Page,
}

struct MouseScrollAnimation {
    region: MouseScrollRegion,
    handle: ScrollHandle,
    from_y: f32,
    target_y: f32,
    started_at: Instant,
}

pub(super) struct Desktop {
    state: Arc<AppState>,
    settings: AppSettings,
    platform: Platform,
    main_window: AnyWindowHandle,
    player: Entity<Player>,
    now_playing_lyrics_scroll: ScrollHandle,
    preferences_scroll: ScrollHandle,
    playlist_detail_scroll: ScrollHandle,
    page_scroll: ScrollHandle,
    rankings_scroll: UniformListScrollHandle,
    ranking_tracks_scroll: UniformListScrollHandle,
    now_playing_lyrics_scroll_target_y: Option<f32>,
    mouse_scroll_animations: Vec<MouseScrollAnimation>,
    mouse_scroll_animation_running: bool,
    now_playing_lyrics_following: bool,
    lyrics_scroll_interaction_active: bool,
    lyrics_follow_check_revision: u64,
    lyrics_follow_check_task: Option<Task<()>>,
    now_playing_track_key: Option<String>,
    playback_sampled_at: Instant,
    preferences: Preferences,
    page: Page,
    previous_page: Option<PageSnapshot>,
    fluid: Entity<fluid::Fluid>,
    dav: network_library::Library,
    search_input: Entity<TextInput>,
    channel: OnlineSearchChannel,
    search_results: Vec<Track>,
    rankings: Vec<PlatformRanking>,
    ranking_tracks: Arc<[Track]>,
    selected_ranking: Option<PlatformRanking>,
    playlists: Vec<PlatformPlaylist>,
    artwork: HashMap<String, Arc<PathBuf>>,
    pending_artwork: HashSet<String>,
    selected_playlist: Option<PlatformPlaylist>,
    playlist_tracks: Vec<Track>,
    playlist_page: usize,
    favorite_folder: String,
    saved_folders: HashMap<String, HashSet<String>>,
    sources: Vec<SourceView>,
    status: Option<String>,
    busy: bool,
    request_revision: u64,
    focus: FocusHandle,
    seek_dragging: bool,
    seek_preview: Option<f64>,
    request: Option<Task<()>>,
    download_task: Option<Task<()>>,
    _player_subscription: Subscription,
    _platform_task: Task<()>,
    overlay_pending: bool,
    overlay_revision: u64,
    overlay: Option<Overlay>,
    _input_subscription: Subscription,
    _activation_subscription: Subscription,
    lx_importing: bool,
    _lx_import_task: Option<Task<()>>,
    query_revision: u64,
}

impl Desktop {
    pub(super) fn new(
        state: Arc<AppState>,
        settings: AppSettings,
        platform: Platform,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let owner = cx.weak_entity();
        let fluid = cx.new(|_| fluid::Fluid::new(owner));
        let search_input =
            cx.new(|cx| TextInput::new(window, cx).placeholder("搜索歌曲、歌手或专辑"));
        let player = cx.new(|cx| Player::new(state.clone(), cx));
        let now_playing_lyrics_scroll = ScrollHandle::new();
        let preferences_scroll = ScrollHandle::new();
        let playlist_detail_scroll = ScrollHandle::new();
        let page_scroll = ScrollHandle::new();
        let playback_sampled_at = Instant::now();
        let player_subscription = cx.observe_in(&player, window, |this, player, _, cx| {
            this.playback_sampled_at = Instant::now();
            let track_key = player
                .read(cx)
                .track()
                .map(|track| format!("{:?}-{}", track.source, track.id));
            if track_key != this.now_playing_track_key {
                this.now_playing_track_key = track_key;
                this.now_playing_lyrics_following = true;
                this.now_playing_lyrics_scroll_target_y = None;
                this.lyrics_scroll_interaction_active = false;
                this.lyrics_follow_check_revision =
                    this.lyrics_follow_check_revision.wrapping_add(1);
                this.lyrics_follow_check_task.take();
            }
            cx.notify();
        });
        let input_subscription =
            cx.subscribe_in(&search_input, window, |this, _, event, _, cx| match event {
                InputEvent::Changed => {
                    this.query_revision = this.query_revision.wrapping_add(1);
                    cx.notify();
                }
                InputEvent::Submit => this.search(cx),
                InputEvent::Blur | InputEvent::Focus => {}
            });
        let preferences = Preferences::new(window, cx, &settings);
        let activation_subscription = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.seek_dragging = false;
                let seek_cancelled = this.seek_preview.take().is_some();
                let setting_cancelled = this.preferences.cancel_slider_drag();
                let lyrics_scroll_cancelled = this.lyrics_scroll_interaction_active;
                if lyrics_scroll_cancelled {
                    this.finish_lyrics_scroll_interaction(cx);
                }
                if seek_cancelled || setting_cancelled || lyrics_scroll_cancelled {
                    cx.notify();
                }
            }
        });
        let main_window = window.window_handle();
        let platform_task = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                if this
                    .update_in(cx, |this, window, cx| {
                        for event in this.platform.drain() {
                            this.handle_platform(event, window, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let channel = OnlineSearchChannel::Kuwo;
        let mut app = Self {
            state,
            saved_folders: saved_folder_index(&settings),
            settings,
            platform,
            main_window,
            player,
            now_playing_lyrics_scroll,
            preferences_scroll,
            playlist_detail_scroll,
            page_scroll,
            rankings_scroll: UniformListScrollHandle::new(),
            ranking_tracks_scroll: UniformListScrollHandle::new(),
            now_playing_lyrics_scroll_target_y: None,
            mouse_scroll_animations: Vec::new(),
            mouse_scroll_animation_running: false,
            now_playing_lyrics_following: true,
            lyrics_scroll_interaction_active: false,
            lyrics_follow_check_revision: 0,
            lyrics_follow_check_task: None,
            now_playing_track_key: None,
            playback_sampled_at,
            preferences,
            page: Page::Home,
            previous_page: None,
            fluid,
            dav: network_library::Library::new(window, cx),
            search_input,
            channel,
            search_results: Vec::new(),
            rankings: Vec::new(),
            ranking_tracks: Arc::default(),
            selected_ranking: None,
            playlists: Vec::new(),
            artwork: HashMap::new(),
            pending_artwork: HashSet::new(),
            selected_playlist: None,
            playlist_tracks: Vec::new(),
            playlist_page: 1,
            favorite_folder: "我的收藏".into(),
            sources: Vec::new(),
            status: None,
            busy: false,
            request: None,
            download_task: None,
            request_revision: 0,
            focus: cx.focus_handle(),
            seek_dragging: false,
            seek_preview: None,
            _player_subscription: player_subscription,
            _platform_task: platform_task,
            overlay: None,
            overlay_pending: false,
            overlay_revision: 0,
            _input_subscription: input_subscription,
            _activation_subscription: activation_subscription,
            lx_importing: false,
            _lx_import_task: None,
            query_revision: 0,
        };
        app.refresh_sources(cx);
        app.repair_local_metadata(cx);
        app.load_playlists(false, cx);
        app.sync_overlay(window, cx);
        app
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.settings = self
            .state
            .update_settings(|settings| *settings = self.settings.clone());
        self.platform.apply_hotkeys();
        cx.notify();
    }

    fn set_player_volume(&mut self, volume: f32, cx: &mut Context<Self>) {
        let volume = volume.clamp(0.0, 1.0);
        if volume > 0.0 {
            self.settings.volume_before_mute = volume;
        } else if self.settings.volume > 0.0 {
            self.settings.volume_before_mute = self.settings.volume;
        }
        self.settings.volume = volume;
        self.player
            .update(cx, |player, cx| player.set_volume(volume, cx));
        let volume_before_mute = self.settings.volume_before_mute;
        self.settings = self.state.update_settings(|settings| {
            settings.volume = volume;
            settings.volume_before_mute = volume_before_mute;
        });
        cx.notify();
    }

    fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        self.player.update(cx, |player, cx| player.mute(cx));
        self.settings.volume = self.player.read(cx).snapshot.volume;
        let volume = self.settings.volume;
        let volume_before_mute = self.settings.volume_before_mute;
        self.settings = self.state.update_settings(|settings| {
            settings.volume = volume;
            settings.volume_before_mute = volume_before_mute;
        });
        cx.notify();
    }

    fn apply_imported_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        apply_brand_theme(
            if self.settings.dark_theme {
                Mode::Dark
            } else {
                Mode::Light
            },
            cx,
        );
        let volume = self.settings.volume;
        let spatial_audio_enabled = self.settings.spatial_audio_enabled;
        let spatial_audio_strength = self.settings.spatial_audio_strength;
        self.player.update(cx, |player, cx| {
            player.set_volume(volume, cx);
            player.set_spatial(spatial_audio_enabled, spatial_audio_strength);
        });
        self.save(cx);
        self.sync_overlay(window, cx);
    }

    fn begin_lyrics_scroll_interaction(&mut self, cx: &mut Context<Self>) {
        self.lyrics_scroll_interaction_active = true;
        self.lyrics_follow_check_revision = self.lyrics_follow_check_revision.wrapping_add(1);
        self.lyrics_follow_check_task.take();
        if self.now_playing_lyrics_following {
            self.now_playing_lyrics_following = false;
            cx.notify();
        }
    }

    fn handle_lyrics_scroll(&mut self, cx: &mut Context<Self>) {
        if self.now_playing_lyrics_following {
            self.now_playing_lyrics_following = false;
            cx.notify();
        }
        self.schedule_lyrics_follow_check(cx);
    }

    fn finish_lyrics_scroll_interaction(&mut self, cx: &mut Context<Self>) {
        self.lyrics_scroll_interaction_active = false;
        self.schedule_lyrics_follow_check(cx);
    }

    fn set_lyrics_following(&mut self, following: bool, cx: &mut Context<Self>) {
        self.now_playing_lyrics_scroll_target_y = None;
        self.lyrics_scroll_interaction_active = false;
        self.lyrics_follow_check_revision = self.lyrics_follow_check_revision.wrapping_add(1);
        self.lyrics_follow_check_task.take();
        if self.now_playing_lyrics_following != following {
            self.now_playing_lyrics_following = following;
            cx.notify();
        }
    }

    fn schedule_lyrics_follow_check(&mut self, cx: &mut Context<Self>) {
        // Wait until a scroll gesture settles so passing the playing line does not snap back.
        self.lyrics_follow_check_revision = self.lyrics_follow_check_revision.wrapping_add(1);
        let revision = self.lyrics_follow_check_revision;
        self.lyrics_follow_check_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(3000))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.lyrics_follow_check_revision != revision
                    || this.lyrics_scroll_interaction_active
                {
                    return;
                }

                let should_follow = {
                    let player = this.player.read(cx);
                    let elapsed_ms = if player.snapshot.playing {
                        Instant::now()
                            .saturating_duration_since(this.playback_sampled_at)
                            .as_millis()
                            .min(400) as u64
                    } else {
                        0
                    };
                    let position_ms = player.snapshot.position_ms.saturating_add(elapsed_ms);
                    let active_line_index = current_lyric_index(
                        &player.lines,
                        position_ms,
                        this.settings.lyrics.offset_ms,
                    );
                    let scroll_top = (-this.now_playing_lyrics_scroll.offset().y.as_f32()).max(0.0);
                    this.settings.lyric_motion
                        || should_follow_lyrics(scroll_top, active_line_index, player.lines.len())
                };

                if this.now_playing_lyrics_following != should_follow {
                    this.now_playing_lyrics_following = should_follow;
                    cx.notify();
                }
            });
        }));
    }

    fn visible_mouse_scroll_regions(&self) -> Vec<(MouseScrollRegion, ScrollHandle)> {
        if self.page == Page::NowPlaying && self.selected_playlist.is_none() {
            return vec![(
                MouseScrollRegion::Lyrics,
                self.now_playing_lyrics_scroll.clone(),
            )];
        }

        if self.page == Page::Rankings && self.selected_playlist.is_none() {
            return vec![
                (
                    MouseScrollRegion::Rankings,
                    self.rankings_scroll.0.borrow().base_handle.clone(),
                ),
                (
                    MouseScrollRegion::RankingTracks,
                    self.ranking_tracks_scroll.0.borrow().base_handle.clone(),
                ),
            ];
        }
        let mut regions = Vec::with_capacity(2);
        if self.page == Page::Settings {
            regions.push((
                MouseScrollRegion::Preferences,
                self.preferences_scroll.clone(),
            ));
        }
        if self.selected_playlist.is_some() {
            regions.push((
                MouseScrollRegion::PlaylistDetail,
                self.playlist_detail_scroll.clone(),
            ));
        } else {
            regions.push((MouseScrollRegion::Page, self.page_scroll.clone()));
        }
        regions
    }

    fn route_mouse_scroll(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        regions: &[(MouseScrollRegion, ScrollHandle)],
        cx: &mut Context<Self>,
    ) -> bool {
        if event.source != ScrollSource::Pointer || event.delta.precise() || cx.reduce_motion() {
            self.cancel_mouse_scroll_at(event.position, regions, cx);
            return false;
        }

        let delta_y = event.delta.pixel_delta(window.line_height()).y.as_f32();
        if !delta_y.is_finite() || delta_y == 0.0 {
            return false;
        }

        let mut candidates = regions
            .iter()
            .filter_map(|(region, handle)| {
                let bounds = handle.bounds();
                let max_y = handle.max_offset().y.as_f32().max(0.0);
                (max_y > 0.0 && bounds.contains(&event.position)).then(|| {
                    let area = bounds.size.width.as_f32() * bounds.size.height.as_f32();
                    (*region, handle.clone(), max_y, area)
                })
            })
            .collect::<Vec<_>>();
        candidates.sort_by(|left, right| left.3.total_cmp(&right.3));

        for (region, handle, max_y, _) in candidates {
            let offset_y = finite_scroll_value(handle.offset().y.as_f32());
            let current_target_y = self.current_mouse_scroll_target(region, offset_y);
            let target_y = mouse_scroll_target(current_target_y, delta_y, max_y);
            if (target_y - current_target_y).abs() < 0.01 {
                // Don't let native scrolling jump ahead of an animation nearing the edge.
                if (offset_y - target_y).abs() >= 0.01 {
                    return true;
                }
                continue;
            }

            if region == MouseScrollRegion::Lyrics {
                // Drive lyric scrolling through GPUI's keyed spring element. It
                // keeps ScrollHandle mutations in the layout animation path.
                self.now_playing_lyrics_scroll_target_y = Some(target_y);
                self.handle_lyrics_scroll(cx);
                cx.notify();
                return true;
            }

            let now = Instant::now();
            if let Some(animation) = self
                .mouse_scroll_animations
                .iter_mut()
                .find(|animation| animation.region == region)
            {
                animation.handle = handle;
                animation.from_y = offset_y;
                animation.target_y = target_y;
                animation.started_at = now;
            } else {
                self.mouse_scroll_animations.push(MouseScrollAnimation {
                    region,
                    handle,
                    from_y: offset_y,
                    target_y,
                    started_at: now,
                });
            }

            self.start_mouse_scroll_animation(window, cx);
            return true;
        }

        false
    }

    fn cancel_mouse_scroll_at(
        &mut self,
        position: Point<Pixels>,
        regions: &[(MouseScrollRegion, ScrollHandle)],
        cx: &mut Context<Self>,
    ) {
        let matching_region = regions
            .iter()
            .filter(|(_, handle)| {
                handle.max_offset().y > Pixels::ZERO && handle.bounds().contains(&position)
            })
            .min_by(|(_, left), (_, right)| {
                let left_bounds = left.bounds();
                let right_bounds = right.bounds();
                let left_area = left_bounds.size.width.as_f32() * left_bounds.size.height.as_f32();
                let right_area =
                    right_bounds.size.width.as_f32() * right_bounds.size.height.as_f32();
                left_area.total_cmp(&right_area)
            })
            .map(|(region, handle)| (*region, handle.clone()));

        if let Some((region, handle)) = matching_region {
            if region == MouseScrollRegion::Lyrics {
                self.now_playing_lyrics_scroll_target_y =
                    Some(finite_scroll_value(handle.offset().y.as_f32()));
                cx.notify();
            }
            self.mouse_scroll_animations
                .retain(|animation| animation.region != region);
        }
    }

    fn cancel_mouse_scroll_animations(&mut self) {
        self.mouse_scroll_animations.clear();
        self.now_playing_lyrics_scroll_target_y = None;
    }

    fn current_mouse_scroll_target(&self, region: MouseScrollRegion, offset_y: f32) -> f32 {
        if region == MouseScrollRegion::Lyrics {
            self.now_playing_lyrics_scroll_target_y.unwrap_or(offset_y)
        } else {
            self.mouse_scroll_animations
                .iter()
                .find(|animation| animation.region == region)
                .map_or(offset_y, |animation| animation.target_y)
        }
    }

    fn start_mouse_scroll_animation(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.mouse_scroll_animation_running {
            return;
        }
        self.mouse_scroll_animation_running = true;
        let desktop = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let _ = desktop.update(cx, |this, cx| {
                this.mouse_scroll_animation_running = false;
                if this.mouse_scroll_animations.is_empty() {
                    return;
                }
                let now = Instant::now();
                this.mouse_scroll_animations.retain_mut(|animation| {
                    let max_y = animation.handle.max_offset().y.as_f32();
                    let target_y = mouse_scroll_target(animation.target_y, 0.0, max_y);
                    let elapsed = now.saturating_duration_since(animation.started_at);
                    let progress =
                        elapsed.as_secs_f32() / MOUSE_WHEEL_SCROLL_DURATION.as_secs_f32();
                    let mut offset = animation.handle.offset();
                    offset.y = px(mouse_scroll_offset(animation.from_y, target_y, progress));
                    animation.handle.set_offset(offset);
                    progress < 1.0
                });
                cx.notify();
                if !this.mouse_scroll_animations.is_empty() {
                    this.start_mouse_scroll_animation(window, cx);
                }
            });
        });
    }

    fn mouse_scroll_controller(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let desktop = cx.weak_entity();
        let regions = self.visible_mouse_scroll_regions();

        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let desktop_for_scroll = desktop.clone();
                let regions_for_scroll = regions.clone();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let handled = desktop_for_scroll
                        .update(cx, |this, cx| {
                            this.route_mouse_scroll(event, window, &regions_for_scroll, cx)
                        })
                        .unwrap_or(false);
                    if handled {
                        cx.stop_propagation();
                    }
                });

                let desktop_for_pointer = desktop.clone();
                let regions_for_pointer = regions.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = desktop_for_pointer.update(cx, |this, cx| {
                            this.cancel_mouse_scroll_at(event.position, &regions_for_pointer, cx);
                        });
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    fn sync_overlay(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.overlay_revision = self.overlay_revision.wrapping_add(1);
        let revision = self.overlay_revision;
        if !self.settings.lyrics_enabled {
            self.overlay_pending = false;
            if let Some(overlay) = self.overlay.take() {
                cx.defer(move |cx| overlay.close(cx));
            }
            return;
        }

        let style = self.settings.lyrics.clone();
        let lock_state_changed = self
            .overlay
            .as_ref()
            .is_some_and(|overlay| overlay.is_locked() != style.locked);
        if lock_state_changed {
            if let Some(overlay) = self.overlay.take() {
                cx.defer(move |cx| overlay.close(cx));
            }
        }

        if let Some(overlay) = self.overlay.clone() {
            cx.defer(move |cx| overlay.apply(&style, cx));
        } else if !self.overlay_pending {
            self.overlay_pending = true;
            let owner = cx.weak_entity();
            let player = self.player.clone();
            cx.defer(move |cx| {
                let should_open = owner.upgrade().is_some_and(|desktop| {
                    let desktop = desktop.read(cx);
                    desktop.overlay_revision == revision && desktop.settings.lyrics_enabled
                });
                if !should_open {
                    if let Some(desktop) = owner.upgrade() {
                        let main_window = desktop.read(cx).main_window();
                        if let Some(main_window) = main_window.downcast::<Desktop>() {
                            let _ = main_window.update(cx, |desktop, window, cx| {
                                desktop.overlay_pending = false;
                                if desktop.settings.lyrics_enabled {
                                    desktop.sync_overlay(window, cx);
                                }
                            });
                        }
                    }
                    return;
                }

                match Overlay::open(owner.clone(), player, style, cx) {
                    Ok(overlay) => {
                        let mut opened = Some(overlay);
                        let keep = owner.upgrade().is_some_and(|desktop| {
                            desktop.update(cx, |desktop, _| {
                                desktop.overlay_pending = false;
                                if desktop.overlay_revision == revision
                                    && desktop.settings.lyrics_enabled
                                {
                                    desktop.overlay = opened.take();
                                    true
                                } else {
                                    false
                                }
                            })
                        });
                        if !keep {
                            if let Some(overlay) = opened {
                                overlay.close(cx);
                            }
                        }
                    }
                    Err(error) => {
                        if let Some(desktop) = owner.upgrade() {
                            let _ = desktop.update(cx, |desktop, cx| {
                                desktop.overlay_pending = false;
                                if desktop.overlay_revision == revision {
                                    desktop.settings.lyrics_enabled = false;
                                    desktop.save(cx);
                                    desktop.status = Some(format!("桌面歌词窗口打开失败：{error}"));
                                    cx.notify();
                                }
                            });
                        }
                    }
                }
            });
        }
    }

    pub(super) fn main_window(&self) -> AnyWindowHandle {
        self.main_window
    }

    pub(super) fn set_lyrics_enabled(
        &mut self,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.lyrics_enabled = enabled;
        self.save(cx);
        self.sync_overlay(window, cx);
    }

    pub(super) fn toggle_lyrics_lock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.lyrics.locked = !self.settings.lyrics.locked;
        self.save(cx);
        self.sync_overlay(window, cx);
    }

    pub(super) fn persist_overlay_bounds(
        &mut self,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.lyrics.window_x = Some(bounds.origin.x.as_f32());
        self.settings.lyrics.window_y = Some(bounds.origin.y.as_f32());
        self.settings.lyrics.window_width = bounds.size.width.as_f32();
        self.settings.lyrics.window_height = bounds.size.height.as_f32();
        self.settings = self
            .state
            .update_settings(|settings| *settings = self.settings.clone());
        cx.notify();
    }

    fn next_request_revision(&mut self) -> u64 {
        self.request_revision = self.request_revision.wrapping_add(1);
        self.request_revision
    }

    fn invalidate_request(&mut self) {
        self.request_revision = self.request_revision.wrapping_add(1);
        self.request.take();
        self.busy = false;
    }

    fn handle_platform(
        &mut self,
        event: PlatformEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            PlatformEvent::Show => self.platform.show_main(),
            PlatformEvent::Quit => cx.quit(),
            PlatformEvent::Hotkey(action) => match action {
                crate::hotkey::HotKeyAction::Previous => self
                    .player
                    .update(cx, |player, cx| player.advance(true, false, cx)),
                crate::hotkey::HotKeyAction::Next => self
                    .player
                    .update(cx, |player, cx| player.advance(false, false, cx)),
                crate::hotkey::HotKeyAction::TogglePlay => {
                    self.player.update(cx, |player, cx| player.toggle(cx))
                }
                crate::hotkey::HotKeyAction::VolumeUp => self.player.update(cx, |player, cx| {
                    player.set_volume(player.snapshot.volume + 0.05, cx)
                }),
                crate::hotkey::HotKeyAction::VolumeDown => self.player.update(cx, |player, cx| {
                    player.set_volume(player.snapshot.volume - 0.05, cx)
                }),
                crate::hotkey::HotKeyAction::Mute => {
                    self.player.update(cx, |player, cx| player.mute(cx))
                }
                crate::hotkey::HotKeyAction::SeekForward => self.player.update(cx, |player, cx| {
                    player.seek(player.snapshot.position_ms + 5000, cx)
                }),
                crate::hotkey::HotKeyAction::SeekBackward => {
                    self.player.update(cx, |player, cx| {
                        player.seek(player.snapshot.position_ms.saturating_sub(5000), cx)
                    })
                }
                crate::hotkey::HotKeyAction::ToggleWindow => self.platform.toggle_main(),
                crate::hotkey::HotKeyAction::ToggleLyrics => {
                    self.set_lyrics_enabled(!self.settings.lyrics_enabled, window, cx);
                }
            },
        }
        cx.notify();
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let query = self.search_input.read(cx).text().to_string();
        if query.trim().is_empty() || self.busy {
            return;
        }
        self.set_page(Page::Search, cx);
        self.status = None;
        self.busy = true;
        let channel = self.channel;
        let proxy = self.settings.use_network_proxy;
        let query_revision = self.query_revision;
        let request_revision = self.next_request_revision();
        self.request = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { online::search(&query, channel, 30, proxy) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if request_revision == this.request_revision {
                    if query_revision == this.query_revision {
                        match result {
                            Ok(items) => {
                                this.search_results = items;
                                this.status = None;
                            }
                            Err(error) => this.status = Some(error),
                        }
                    }
                    this.busy = false;
                    cx.notify();
                }
            });
        }));
    }

    fn load_playlists(&mut self, next_page: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = None;
        if next_page {
            self.playlist_page = if self.playlist_page >= 5 {
                1
            } else {
                self.playlist_page + 1
            };
        }
        let channel = self.channel;
        let page = self.playlist_page;
        let proxy = self.settings.use_network_proxy;
        let request_revision = self.next_request_revision();
        self.request = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { online::playlists(channel, proxy, page) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if request_revision == this.request_revision {
                    match result {
                        Ok(items) => {
                            this.playlists = items;
                            for playlist in this.playlists.clone() {
                                if let Some(uri) = playlist.artwork_uri.clone() {
                                    this.load_artwork(
                                        playlist_artwork_key(&playlist),
                                        uri,
                                        this.settings.use_network_proxy,
                                        cx,
                                    );
                                }
                            }
                        }
                        Err(error) => this.status = Some(error),
                    }
                    this.busy = false;
                    cx.notify();
                }
            });
        }));
    }

    fn load_rankings(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = None;
        let channel = self.channel;
        let proxy = self.settings.use_network_proxy;
        let request_revision = self.next_request_revision();
        self.request = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { online::rankings(channel, proxy) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if request_revision == this.request_revision {
                    match result {
                        Ok(items) => {
                            this.rankings = items;
                            for ranking in this.rankings.clone() {
                                if let Some(uri) = ranking.artwork_uri.clone() {
                                    this.load_artwork(
                                        ranking_artwork_key(&ranking),
                                        uri,
                                        this.settings.use_network_proxy,
                                        cx,
                                    );
                                }
                            }
                            this.selected_ranking = None;
                            this.ranking_tracks = Arc::default();
                        }
                        Err(error) => this.status = Some(error),
                    }
                    this.busy = false;
                    cx.notify();
                }
            });
        }));
    }

    fn open_ranking(&mut self, ranking: PlatformRanking, cx: &mut Context<Self>) {
        self.mouse_scroll_animations
            .retain(|animation| animation.region != MouseScrollRegion::RankingTracks);
        self.ranking_tracks_scroll = UniformListScrollHandle::new();
        self.selected_ranking = Some(ranking.clone());
        self.ranking_tracks = Arc::default();
        cx.notify();
        self.busy = true;
        self.status = None;
        let proxy = self.settings.use_network_proxy;
        let request_revision = self.next_request_revision();
        self.request = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { online::ranking_tracks(&ranking, proxy) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if request_revision == this.request_revision {
                    match result {
                        Ok(items) => this.ranking_tracks = items.into(),
                        Err(error) => this.status = Some(error),
                    }
                    this.busy = false;
                    cx.notify();
                }
            });
        }));
    }

    fn load_artwork(&mut self, key: String, uri: String, use_proxy: bool, cx: &mut Context<Self>) {
        if self.artwork.contains_key(&key) || !self.pending_artwork.insert(key.clone()) {
            return;
        }

        let cache_id = key.clone();
        cx.spawn(async move |this, cx| {
            let artwork = cx
                .background_spawn(async move {
                    playback::artwork_path_for_uri(&uri, &cache_id, use_proxy)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.pending_artwork.remove(&key);
                if let Ok(path) = artwork {
                    this.artwork.insert(key, Arc::new(path));
                    // Keep the in-process image path cache bounded during long sessions.
                    // The disk cache remains available, so evicted entries can be loaded again.
                    while this.artwork.len() > 256 {
                        let Some(oldest) = this.artwork.keys().next().cloned() else {
                            break;
                        };
                        this.artwork.remove(&oldest);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn open_playlist(&mut self, playlist: PlatformPlaylist, cx: &mut Context<Self>) {
        self.selected_playlist = Some(playlist.clone());
        self.playlist_tracks.clear();
        self.busy = true;
        self.status = None;
        let proxy = self.settings.use_network_proxy;
        let request_revision = self.next_request_revision();
        self.request = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { online::playlist_tracks(&playlist, proxy) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if request_revision == this.request_revision {
                    match result {
                        Ok(items) => this.playlist_tracks = items,
                        Err(error) => this.status = Some(format!("加载歌单失败：{error}")),
                    }
                    this.busy = false;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    fn set_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page == page {
            return;
        }
        self.cancel_mouse_scroll_animations();
        self.previous_page = if page == Page::NowPlaying {
            Some(PageSnapshot {
                page: self.page,
                selected_playlist: self.selected_playlist.clone(),
                playlist_tracks: self.playlist_tracks.clone(),
                selected_ranking: self.selected_ranking.clone(),
                ranking_tracks: self.ranking_tracks.clone(),
                status: self.status.clone(),
            })
        } else {
            None
        };
        self.invalidate_request();
        self.preferences.cancel_slider_drag();
        self.page = page;
        self.status = None;
        self.selected_playlist = None;
        self.playlist_tracks.clear();
        self.selected_ranking = None;
        self.ranking_tracks = Arc::default();
        match page {
            Page::Home if self.playlists.is_empty() => self.load_playlists(false, cx),
            Page::Rankings if self.rankings.is_empty() => self.load_rankings(cx),
            Page::Favorites => {
                for playlist in self
                    .settings
                    .saved_playlists
                    .iter()
                    .map(|saved| saved.playlist.clone())
                    .collect::<Vec<_>>()
                {
                    if let Some(uri) = playlist.artwork_uri.clone() {
                        self.load_artwork(
                            playlist_artwork_key(&playlist),
                            uri,
                            self.settings.use_network_proxy,
                            cx,
                        );
                    }
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn return_from_now_playing(&mut self, cx: &mut Context<Self>) {
        let Some(previous_page) = self.previous_page.take() else {
            self.set_page(Page::Home, cx);
            return;
        };

        self.page = previous_page.page;
        self.selected_playlist = previous_page.selected_playlist;
        self.playlist_tracks = previous_page.playlist_tracks;
        self.selected_ranking = previous_page.selected_ranking;
        self.ranking_tracks = previous_page.ranking_tracks;
        self.status = previous_page.status;
        cx.notify();
    }

    fn play_tracks(&mut self, tracks: Arc<[Track]>, index: usize, cx: &mut Context<Self>) {
        if tracks.get(index).is_none() {
            return;
        }
        self.player
            .update(cx, |player, cx| player.play(tracks, index, cx));
        self.set_page(Page::NowPlaying, cx);
    }

    fn toggle_track(&mut self, track: Track, cx: &mut Context<Self>) {
        let folder = self.favorite_folder.clone();
        self.toggle_track_in_folder(folder, track, cx);
    }

    fn toggle_track_in_folder(&mut self, folder: String, track: Track, cx: &mut Context<Self>) {
        let settings = self.state.update_settings(|settings| {
            match settings
                .saved_tracks
                .iter()
                .position(|saved| saved.matches(&folder, &track))
            {
                Some(index) => {
                    settings.saved_tracks.remove(index);
                }
                None => settings.saved_tracks.push(SavedTrack::new(folder, track)),
            }
        });
        self.settings = settings;
        self.saved_folders = saved_folder_index(&self.settings);
        cx.notify();
    }

    fn add_track_to_folder(&mut self, folder: String, track: Track, cx: &mut Context<Self>) {
        let settings = self.state.update_settings(|settings| {
            if !settings
                .saved_tracks
                .iter()
                .any(|saved| saved.matches(&folder, &track))
            {
                settings.saved_tracks.push(SavedTrack::new(folder, track));
            }
        });
        self.settings = settings;
        self.saved_folders = saved_folder_index(&self.settings);
        cx.notify();
    }

    fn download_track(&mut self, track: Track, quality: String, cx: &mut Context<Self>) {
        if self.download_task.is_some() {
            self.status = Some("已有歌曲正在下载，请稍候".into());
            cx.notify();
            return;
        }
        let proxy = self.settings.use_network_proxy;
        let (scripts, aggregate_sources) = self
            .state
            .with_sources(|sources| sources.playback_sources(self.settings.aggregate_sources));
        let title = track.title.clone();
        self.status = Some(format!("正在下载《{title}》…"));
        self.download_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    download_track_to_file(track, &quality, &scripts, aggregate_sources, proxy)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.download_task = None;
                this.status = Some(match result {
                    Ok(path) => format!("歌曲已下载到 {}", path.display()),
                    Err(error) => format!("下载失败：{error}"),
                });
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn toggle_playlist(&mut self, playlist: PlatformPlaylist, cx: &mut Context<Self>) {
        if let Some(uri) = playlist.artwork_uri.clone() {
            self.load_artwork(
                playlist_artwork_key(&playlist),
                uri,
                self.settings.use_network_proxy,
                cx,
            );
        }
        let settings = self.state.update_settings(|settings| {
            match settings
                .saved_playlists
                .iter()
                .position(|saved| saved.matches(&playlist))
            {
                Some(index) => {
                    settings.saved_playlists.remove(index);
                }
                None => settings.saved_playlists.push(SavedPlaylist::new(playlist)),
            }
        });
        self.settings = settings;
        cx.notify();
    }

    fn set_channel(&mut self, channel: OnlineSearchChannel, cx: &mut Context<Self>) {
        if channel == self.channel {
            return;
        }
        self.invalidate_request();
        self.channel = channel;
        self.playlist_page = 1;
        self.playlists.clear();
        self.cancel_mouse_scroll_animations();
        self.rankings_scroll = UniformListScrollHandle::new();
        self.ranking_tracks_scroll = UniformListScrollHandle::new();
        self.rankings.clear();
        self.ranking_tracks = Arc::default();
        self.selected_ranking = None;
        self.selected_playlist = None;
        self.playlist_tracks.clear();
        self.search_results.clear();
        self.query_revision = self.query_revision.wrapping_add(1);
        self.status = None;
        cx.notify();
        match self.page {
            Page::Home => self.load_playlists(false, cx),
            Page::Rankings => self.load_rankings(cx),
            Page::Search if !self.search_input.read(cx).text().trim().is_empty() => self.search(cx),
            _ => {}
        }
    }

    fn refresh_sources(&mut self, cx: &mut Context<Self>) {
        self.sources = self.state.with_sources(|sources| sources.list());
        cx.notify();
    }

    fn import_source(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择音源脚本".into()),
        });
        let state = self.state.clone();
        self.busy = true;
        self.status = None;
        let revision = self.next_request_revision();
        self.request = Some(cx.spawn(async move |this, cx| {
            let result = match receiver.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => {
                        cx.background_spawn(async move {
                            state
                                .with_sources(|sources| {
                                    source::import_from_path(sources, &path.to_string_lossy())
                                })
                                .map(Some)
                        })
                        .await
                    }
                    None => Ok(None),
                },
                Ok(Ok(None)) => Ok(None),
                Ok(Err(error)) => Err(format!("无法打开文件：{error}")),
                Err(_) => Err("无法打开文件选择器".into()),
            };
            let _ = this.update(cx, |this, cx| {
                if revision != this.request_revision {
                    return;
                }
                match result {
                    Ok(Some(_)) => {
                        this.refresh_sources(cx);
                        this.status = Some("音源已导入".into());
                    }
                    Ok(None) => {}
                    Err(error) => this.status = Some(error),
                }
                this.busy = false;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn repair_local_metadata(&self, cx: &mut Context<Self>) {
        let tracks: Vec<_> = self
            .settings
            .local_tracks
            .iter()
            .filter(|track| track.uri.contains('【'))
            .cloned()
            .collect();
        if tracks.is_empty() {
            return;
        }
        let proxy = self.settings.use_network_proxy;
        cx.spawn(async move |this, cx| {
            let updates = cx
                .background_spawn(async move {
                    tracks
                        .into_iter()
                        .filter_map(|old| {
                            let new = crate::local_music::repair_video_track(&old, proxy)?;
                            Some((old, new))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            if !updates.is_empty() {
                let _ = this.update(cx, |this, cx| {
                    this.settings = this.state.update_settings(|settings| {
                        for (old, new) in updates {
                            if let Some(track) =
                                settings.local_tracks.iter_mut().find(|t| **t == old)
                            {
                                *track = new;
                            }
                        }
                    });
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn import_local_music(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("导入".into()),
        });
        let use_proxy = self.settings.use_network_proxy;
        self.busy = true;
        self.status = None;
        let revision = self.next_request_revision();
        self.request = Some(cx.spawn(async move |this, cx| {
            let result = match receiver.await {
                Ok(Ok(Some(paths))) => {
                    cx.background_spawn(async move {
                        crate::local_music::import_paths(&paths, use_proxy)
                    })
                    .await
                }
                Ok(Ok(None)) => Ok(Vec::new()),
                Ok(Err(error)) => Err(format!("无法打开文件选择器：{error}")),
                Err(_) => Err("无法打开文件选择器".into()),
            };
            let _ = this.update(cx, |this, cx| {
                if revision != this.request_revision {
                    return;
                }
                match result {
                    Ok(tracks) if !tracks.is_empty() => {
                        let count = tracks.len();
                        let settings = this.state.update_settings(|settings| {
                            settings.local_tracks.extend(tracks);
                        });
                        this.settings = settings;
                        this.status = Some(format!("已添加 {count} 首本地音乐，并复制到软件曲库"));
                    }
                    Ok(_) => {}
                    Err(error) => this.status = Some(format!("导入本地音乐失败：{error}")),
                }
                this.busy = false;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn import_lx_music_backup(&mut self, cx: &mut Context<Self>) {
        if self.lx_importing {
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择洛雪音乐备份文件".into()),
        });
        self.lx_importing = true;
        self.status = None;
        self._lx_import_task = Some(cx.spawn(async move |this, cx| {
            let result = match receiver.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => cx
                        .background_spawn(async move {
                            let bytes = std::fs::read(&path)
                                .map_err(|error| format!("读取备份文件失败：{error}"))?;
                            parse_lx_music_backup(&bytes).map_err(|error| error.to_string())
                        })
                        .await
                        .map(Some),
                    None => Ok(None),
                },
                Ok(Ok(None)) => Ok(None),
                Ok(Err(error)) => Err(format!("无法打开文件：{error}")),
                Err(_) => Err("无法打开文件选择器".into()),
            };

            if let Ok(main_window) = this.update(cx, |this, _| this.main_window()) {
                if let Some(window_handle) = main_window.downcast::<Desktop>() {
                    let _ = window_handle.update(cx, |this, window, cx| {
                        this._lx_import_task.take();
                        this.lx_importing = false;
                        match result {
                            Ok(Some(backup)) => {
                                let settings_count =
                                    this.settings.merge_lx_music_settings(&backup.settings);
                                let playlist_count = backup.playlists.len();
                                let track_count = backup
                                    .playlists
                                    .iter()
                                    .map(|playlist| playlist.tracks.len())
                                    .sum::<usize>();
                                for playlist in backup.playlists {
                                    this.settings.import_playlist(playlist);
                                }
                                this.saved_folders = saved_folder_index(&this.settings);
                                this.apply_imported_settings(window, cx);
                                this.status = Some(format!(
                                    "已导入 {settings_count} 项设置、{playlist_count} 个歌单，共 {track_count} 首歌曲"
                                ));
                            }
                            Ok(None) => {}
                            Err(error) => {
                                this.lx_importing = false;
                                this.status = Some(format!("导入洛雪备份失败：{error}"));
                            }
                        }
                        cx.notify();
                    });
                }
            }
        }));
        cx.notify();
    }

    fn select_source(&mut self, id: SourceId, cx: &mut Context<Self>) {
        let result = self.state.with_sources(|sources| sources.select(id));
        match result {
            Ok(()) => self.refresh_sources(cx),
            Err(error) => self.status = Some(error),
        }
        cx.notify();
    }

    fn toggle_aggregate_sources(&mut self, cx: &mut Context<Self>) {
        self.settings.aggregate_sources = !self.settings.aggregate_sources;
        self.save(cx);
        self.status = Some(if self.settings.aggregate_sources {
            "已开启聚合模式，将并发尝试所有音源".into()
        } else {
            "已关闭聚合模式，使用当前音源".into()
        });
        cx.notify();
    }

    fn remove_source(&mut self, id: SourceId, cx: &mut Context<Self>) {
        match self.state.with_sources(|sources| sources.remove(id)) {
            Ok(()) => self.refresh_sources(cx),
            Err(error) => self.status = Some(error),
        }
        cx.notify();
    }

    fn page_button(
        &self,
        page: Page,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + 'static {
        let selected = self.page == page;
        h_flex()
            .w_full()
            .h(px(64.))
            .items_center()
            .child(div().w(px(3.)).h(px(36.)).bg(if selected {
                cx.theme().colors.accent
            } else {
                transparent_black()
            }))
            .child(
                Button::new(label)
                    .icon(page.icon())
                    .large()
                    .flex_1()
                    .h(px(60.))
                    .justify_center()
                    .tooltip(label)
                    .custom(
                        ButtonStyle::new(cx)
                            .color(if selected {
                                cx.theme().colors.selection
                            } else {
                                transparent_black()
                            })
                            .foreground(if selected {
                                theme::selected_text(cx.theme().is_dark())
                            } else {
                                cx.theme().colors.fg_muted
                            })
                            .hover(cx.theme().colors.selection)
                            .active(cx.theme().colors.selection),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.set_page(page, cx))),
            )
    }

    fn render_channel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .items_center()
            .gap_1()
            .children(OnlineSearchChannel::ALL.into_iter().map(|channel| {
                let selected = channel == self.channel;
                Button::new(format!("channel-{channel:?}"))
                    .small()
                    .label(channel.label())
                    .custom(
                        ButtonStyle::new(cx)
                            .color(if selected {
                                cx.theme().colors.selection
                            } else {
                                transparent_black()
                            })
                            .foreground(if selected {
                                theme::selected_text(cx.theme().is_dark())
                            } else {
                                cx.theme().colors.fg_muted
                            })
                            .hover(cx.theme().colors.selection)
                            .active(cx.theme().colors.selection),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.set_channel(channel, cx)))
            }))
    }

    fn render_home(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut columns: [Vec<AnyElement>; 3] = std::array::from_fn(|_| Vec::new());
        for (index, playlist) in self.playlists.iter().cloned().enumerate() {
            let key = playlist_artwork_key(&playlist);
            let artwork = self.artwork.get(&key).cloned();
            let has_artwork = artwork.is_some();
            let open_playlist = playlist.clone();
            let play_count = playlist
                .play_count
                .map(format_count)
                .unwrap_or_else(|| format!("{} 首歌曲", playlist.track_count.unwrap_or_default()));
            let title = playlist.name.clone();
            let author = playlist.author.clone();
            let channel = playlist.channel.label();
            let id = playlist.id.clone();
            let card = h_flex()
                .h(px(148.))
                .items_center()
                .child(
                    Button::new(format!("open-{id}"))
                        .ghost()
                        .flex_1()
                        .min_w_0()
                        .h(px(140.))
                        .justify_start()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_playlist(open_playlist.clone(), cx)
                        }))
                        .child(
                            h_flex()
                                .w_full()
                                .items_start()
                                .gap_2()
                                .child(
                                    div()
                                        .size_32()
                                        .flex_shrink_0()
                                        .rounded(px(4.))
                                        .overflow_hidden()
                                        .bg(cx.theme().colors.sunken)
                                        .when_some(artwork, |view, path| {
                                            view.child(
                                                img(path.as_ref().clone())
                                                    .size_full()
                                                    .object_fit(ObjectFit::Contain),
                                            )
                                        })
                                        .when(!has_artwork, |view| {
                                            view.items_center().justify_center().child(
                                                Icon::new(IconName::Music)
                                                    .size(IconSize::Sm)
                                                    .color(cx.theme().colors.fg_muted),
                                            )
                                        }),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_1()
                                        .items_start()
                                        .child(
                                            div()
                                                .text_base()
                                                .font_weight(FontWeight::MEDIUM)
                                                .truncate()
                                                .child(title),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(cx.theme().colors.fg_muted)
                                                .truncate()
                                                .child(if author.is_empty() {
                                                    channel.to_owned()
                                                } else {
                                                    author
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(cx.theme().colors.fg_muted)
                                                .child(play_count),
                                        ),
                                ),
                        ),
                )
                .into_any_element();
            columns[index % 3].push(card);
        }

        let playlist_columns =
            h_flex()
                .w_full()
                .items_start()
                .gap_3()
                .children(columns.into_iter().map(|cards| {
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .children(cards)
                        .into_any_element()
                }));

        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .h(px(28.))
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::MEDIUM)
                            .child("平台热门歌单"),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new("refresh-playlists")
                                    .ghost()
                                    .small()
                                    .label(if self.busy {
                                        "加载中…"
                                    } else {
                                        "换一批"
                                    })
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.load_playlists(true, cx)),
                                    ),
                            )
                            .child(self.render_channel(cx)),
                    ),
            )
            .child(playlist_columns)
            .when(self.playlists.is_empty() && self.busy, |view| {
                view.child(
                    div()
                        .py_4()
                        .text_base()
                        .text_color(cx.theme().colors.fg_muted)
                        .child("正在加载推荐歌单…"),
                )
            })
            .when(self.playlists.is_empty() && !self.busy, |this| {
                this.child(
                    div()
                        .py_4()
                        .text_base()
                        .text_color(cx.theme().colors.fg_muted)
                        .child("暂时没有推荐歌单。"),
                )
            })
    }

    fn render_playlist_detail(
        &self,
        playlist: &PlatformPlaylist,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tracks = &self.playlist_tracks;
        let save_playlist = playlist.clone();
        let is_saved = self
            .settings
            .saved_playlists
            .iter()
            .any(|saved| saved.matches(playlist));
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .justify_between()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_lg()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(playlist.name.clone()),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new("save-playlist")
                                    .ghost()
                                    .small()
                                    .icon(IconName::Heart)
                                    .tooltip(if is_saved {
                                        "取消收藏歌单"
                                    } else {
                                        "收藏歌单"
                                    })
                                    .when(is_saved, |button| {
                                        button.custom(
                                            ButtonStyle::new(cx)
                                                .color(transparent_black())
                                                .foreground(cx.theme().colors.danger)
                                                .hover(cx.theme().colors.selection)
                                                .active(cx.theme().colors.selection),
                                        )
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_playlist(save_playlist.clone(), cx)
                                    })),
                            )
                            .child(
                                Button::new("close-playlist")
                                    .ghost()
                                    .label("返回歌单")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.invalidate_request();
                                        this.selected_playlist = None;
                                        this.playlist_tracks.clear();
                                        this.status = None;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .when(self.busy, |view| view.child("正在加载歌单…"))
            .when(
                !self.busy && tracks.is_empty() && self.status.is_none(),
                |view| view.child("歌单暂无歌曲"),
            )
            .when(!tracks.is_empty(), |view| {
                view.child(
                    Button::new("play-playlist")
                        .label("播放全部")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.play_tracks(this.playlist_tracks.clone().into(), 0, cx)
                        })),
                )
                .children(self.track_rows(tracks, "playlist", cx))
            })
    }

    fn ranking_button(&self, ranking: PlatformRanking, cx: &mut Context<Self>) -> Button {
        let active = self
            .selected_ranking
            .as_ref()
            .is_some_and(|selected| selected.id == ranking.id);
        let artwork = self.artwork.get(&ranking_artwork_key(&ranking)).cloned();
        let has_artwork = artwork.is_some();
        let name = ranking.name.clone();
        Button::new(format!("ranking-{}", ranking.id))
            .ghost()
            .h(px(52.))
            .flex_shrink_0()
            .w_full()
            .justify_start()
            .when(active, |button| {
                button.custom(
                    ButtonStyle::new(cx)
                        .color(cx.theme().colors.selection)
                        .foreground(cx.theme().colors.accent)
                        .hover(cx.theme().colors.selection)
                        .active(cx.theme().colors.selection),
                )
            })
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .size_10()
                            .flex_shrink_0()
                            .rounded(px(4.))
                            .overflow_hidden()
                            .bg(cx.theme().colors.sunken)
                            .when_some(artwork, |view, path| {
                                view.child(
                                    img(path.as_ref().clone())
                                        .size_full()
                                        .object_fit(ObjectFit::Contain),
                                )
                            })
                            .when(!has_artwork, |view| {
                                view.items_center().justify_center().child(
                                    Icon::new(IconName::ChartLine)
                                        .size(IconSize::Sm)
                                        .color(cx.theme().colors.fg_muted),
                                )
                            }),
                    )
                    .child(div().flex_1().truncate().child(name)),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.open_ranking(ranking.clone(), cx)))
    }

    fn render_rankings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .px(px(14.))
            .py(px(10.))
            .gap_2()
            .child(
                h_flex()
                    .h(px(36.))
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .child(
                        Button::new("load-rankings")
                            .ghost()
                            .small()
                            .label(if self.busy {
                                "正在加载…"
                            } else {
                                "排行榜"
                            })
                            .tooltip("刷新当前平台榜单")
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.load_rankings(cx))),
                    )
                    .child(self.render_channel(cx)),
            )
            .child(self.render_ranking_lists(cx))
    }

    fn render_ranking_lists(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tracks = &self.ranking_tracks;
        h_flex()
            .min_w_0()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .child(
                v_flex()
                    .w(px(184.))
                    .flex_shrink_0()
                    .min_h_0()
                    .pr_2()
                    .border_r_1()
                    .border_color(cx.theme().colors.border)
                    .child(ranking_list(
                        "rankings",
                        self.rankings.len(),
                        &self.rankings_scroll,
                        cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|index| this.ranking_button(this.rankings[index].clone(), cx))
                                .collect()
                        }),
                    )),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .pl_3()
                    .when_some(self.selected_ranking.as_ref(), |view, ranking| {
                        view.child(
                            h_flex()
                                .h(px(38.))
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(ranking.name.clone()),
                                )
                                .child(
                                    Button::new("play-ranking")
                                        .ghost()
                                        .small()
                                        .icon(IconName::Play)
                                        .label("播放全部")
                                        .tooltip(format!("播放全部，{} 首", tracks.len()))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.play_tracks(this.ranking_tracks.clone(), 0, cx)
                                        })),
                                ),
                        )
                    })
                    .when(!tracks.is_empty(), |view| {
                        let queue = tracks.clone();
                        view.child(ranking_list(
                            "ranking-tracks",
                            tracks.len(),
                            &self.ranking_tracks_scroll,
                            cx.processor(move |this, range, _, cx| {
                                this.track_row_range(&queue, range, "ranking", cx)
                            }),
                        ))
                    })
                    .when(tracks.is_empty() && !self.busy, |view| {
                        view.child(
                            div()
                                .py_4()
                                .text_base()
                                .text_color(cx.theme().colors.fg_muted)
                                .child("选择一个榜单查看歌曲。"),
                        )
                    }),
            )
    }

    fn render_search(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .h(px(36.))
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_base()
                            .text_color(cx.theme().colors.fg_muted)
                            .child(if self.busy {
                                "正在搜索…".to_owned()
                            } else {
                                format!("{} 首歌曲", self.search_results.len())
                            }),
                    )
                    .child(self.render_channel(cx)),
            )
            .when(!self.search_results.is_empty(), |view| {
                view.child(
                    h_flex()
                        .h(px(30.))
                        .items_center()
                        .gap_2()
                        .px_1()
                        .border_b_1()
                        .border_color(cx.theme().colors.border)
                        .child(div().w(px(TRACK_INDEX_COLUMN_WIDTH)).flex_shrink_0())
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_3()
                                .px_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_sm()
                                        .text_color(cx.theme().colors.fg_muted)
                                        .child("歌曲"),
                                )
                                .child(
                                    div()
                                        .w(px(TRACK_ALBUM_COLUMN_WIDTH))
                                        .flex_shrink_0()
                                        .text_sm()
                                        .text_color(cx.theme().colors.fg_muted)
                                        .child("专辑"),
                                )
                                .child(
                                    div()
                                        .w(px(TRACK_DURATION_COLUMN_WIDTH))
                                        .flex_shrink_0()
                                        .text_right()
                                        .text_sm()
                                        .text_color(cx.theme().colors.fg_muted)
                                        .child("时长"),
                                ),
                        )
                        .child(div().w(px(TRACK_FAVORITE_COLUMN_WIDTH)).flex_shrink_0()),
                )
            })
            .children(self.track_rows(&self.search_results, "search", cx))
            .when(self.search_results.is_empty() && !self.busy, |view| {
                view.child(
                    div()
                        .py_4()
                        .text_base()
                        .text_color(cx.theme().colors.fg_muted)
                        .child("输入歌曲名、歌手或专辑进行搜索。"),
                )
            })
    }

    fn render_library(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tracks = &self.settings.local_tracks;
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .h(px(36.))
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::MEDIUM)
                            .child(format!("本地曲库 · {} 首", tracks.len())),
                    )
                    .child(
                        Button::new("import-local-music")
                            .icon(IconName::Music)
                            .label(if self.busy {
                                "导入中…"
                            } else {
                                "导入本地音乐"
                            })
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.import_local_music(cx))),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().colors.fg_muted)
                    .child(
                        "按住 Ctrl 多选，按住 Shift 连选。音乐会复制到曲库，删除原文件后仍可播放。",
                    ),
            )
            .when(tracks.is_empty(), |view| {
                view.child(
                    div()
                        .py_8()
                        .text_base()
                        .text_color(cx.theme().colors.fg_muted)
                        .child("还没有本地音乐，点击右上角导入。"),
                )
            })
            .children(self.track_rows(tracks, "local-library", cx))
    }

    fn render_favorites(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = &self.favorite_folder;
        let tracks = self
            .settings
            .saved_tracks
            .iter()
            .filter(|saved| &saved.folder == selected)
            .map(|saved| saved.track.clone())
            .collect::<Vec<_>>();
        h_flex()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .child(
                v_flex()
                    .w(px(168.))
                    .flex_shrink_0()
                    .min_h_0()
                    .pr_2()
                    .border_r_1()
                    .border_color(cx.theme().colors.border)
                    .children(self.settings.folders.iter().cloned().map(|folder| {
                        let active = &folder == selected;
                        Button::new(format!("folder-{folder}"))
                            .ghost()
                            .large()
                            .flex_shrink_0()
                            .text_size(px(16.))
                            .w_full()
                            .justify_start()
                            .tooltip(folder.clone())
                            .child(div().flex_1().min_w_0().truncate().child(folder.clone()))
                            .when(active, |button| {
                                button.custom(
                                    ButtonStyle::new(cx)
                                        .color(cx.theme().colors.selection)
                                        .foreground(cx.theme().colors.accent)
                                        .hover(cx.theme().colors.selection)
                                        .active(cx.theme().colors.selection),
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.favorite_folder = folder.clone();
                                cx.notify();
                            }))
                    })),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .pl_3()
                    .child(
                        h_flex()
                            .h(px(38.))
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_base()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(selected.clone()),
                            )
                            .when(!tracks.is_empty(), |view| {
                                view.child(
                                    Button::new("play-folder")
                                        .flex_shrink_0()
                                        .ghost()
                                        .small()
                                        .icon(IconName::Play)
                                        .label("播放全部")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let folder = this.favorite_folder.clone();
                                            let tracks = this
                                                .settings
                                                .saved_tracks
                                                .iter()
                                                .filter(|saved| saved.folder == folder)
                                                .map(|saved| saved.track.clone())
                                                .collect::<Vec<_>>();
                                            this.play_tracks(tracks.into(), 0, cx);
                                        })),
                                )
                            }),
                    )
                    .children(self.track_rows(&tracks, "favorite", cx))
                    .child(
                        div()
                            .mt_3()
                            .pt_2()
                            .border_t_1()
                            .border_color(cx.theme().colors.border)
                            .text_base()
                            .font_weight(FontWeight::MEDIUM)
                            .child("收藏的平台歌单"),
                    )
                    .children(self.settings.saved_playlists.iter().map(|saved| {
                        let playlist = saved.playlist.clone();
                        let artwork = self.artwork.get(&playlist_artwork_key(&playlist)).cloned();
                        let has_artwork = artwork.is_some();
                        Button::new(format!("saved-playlist-{}", playlist.id))
                            .ghost()
                            .h(px(52.))
                            .flex_shrink_0()
                            .w_full()
                            .justify_start()
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .size_10()
                                            .flex_shrink_0()
                                            .rounded(px(4.))
                                            .overflow_hidden()
                                            .bg(cx.theme().colors.sunken)
                                            .when_some(artwork, |view, path| {
                                                view.child(
                                                    img(path.as_ref().clone())
                                                        .size_full()
                                                        .object_fit(ObjectFit::Contain),
                                                )
                                            })
                                            .when(!has_artwork, |view| {
                                                view.items_center().justify_center().child(
                                                    Icon::new(IconName::Music)
                                                        .size(IconSize::Sm)
                                                        .color(cx.theme().colors.fg_muted),
                                                )
                                            }),
                                    )
                                    .child(div().flex_1().truncate().child(format!(
                                        "{} · {}",
                                        playlist.channel.label(),
                                        playlist.name
                                    ))),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_playlist(playlist.clone(), cx)
                            }))
                    })),
            )
    }

    fn render_sources(&self, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("import-source")
                            .label(if self.busy {
                                "正在导入…"
                            } else {
                                "导入音源…"
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.import_source(cx))),
                    )
                    .child(
                        Button::new("aggregate-sources")
                            .icon(IconName::Layers)
                            .label(if self.settings.aggregate_sources {
                                "聚合模式：已开启"
                            } else {
                                "聚合模式：已关闭"
                            })
                            .custom(
                                ButtonStyle::new(cx)
                                    .color(if self.settings.aggregate_sources {
                                        cx.theme().colors.selection
                                    } else {
                                        transparent_black()
                                    })
                                    .foreground(if self.settings.aggregate_sources {
                                        theme::selected_text(cx.theme().is_dark())
                                    } else {
                                        cx.theme().colors.fg
                                    })
                                    .hover(cx.theme().colors.selection)
                                    .active(cx.theme().colors.selection),
                            )
                            .tooltip("同时尝试所有音源，优先使用最高音质")
                            .on_click(
                                cx.listener(|this, _, _, cx| this.toggle_aggregate_sources(cx)),
                            ),
                    ),
            )
            .children(self.sources.iter().map(|source| {
                let selected = source.active;
                let id = source.id;
                let label = source
                    .category
                    .as_ref()
                    .map(|category| format!("{} · {category}", source.name))
                    .unwrap_or_else(|| source.name.clone());
                let label = if selected {
                    format!("{label} · 当前使用")
                } else {
                    label
                };
                h_flex()
                    .justify_between()
                    .gap_2()
                    .p_3()
                    .child(
                        Button::new(format!("use-source-{}", id.ui_key()))
                            .ghost()
                            .h(px(36.))
                            .flex_1()
                            .justify_start()
                            .icon(if selected {
                                IconName::SquareCheck
                            } else {
                                IconName::Square
                            })
                            .label(label)
                            .custom(
                                ButtonStyle::new(cx)
                                    .color(transparent_black())
                                    .foreground(if selected {
                                        theme::selected_text(cx.theme().is_dark())
                                    } else {
                                        cx.theme().colors.fg
                                    })
                                    .hover(cx.theme().colors.selection)
                                    .active(cx.theme().colors.selection),
                            )
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.select_source(id, cx)),
                            ),
                    )
                    .when(id.is_removable(), |this| {
                        this.child(
                            Button::new(format!("remove-source-{}", id.ui_key()))
                                .danger()
                                .label("删除")
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.remove_source(id, cx)),
                                ),
                        )
                    })
            }))
            .child(
                div()
                    .text_base()
                    .text_color(cx.theme().colors.fg_muted)
                    .child("导入的音源仅保存在本次运行期间。"),
            )
    }

    fn render_now_playing(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let player = self.player.read(cx);
        let snapshot = &player.snapshot;
        if snapshot.playing
            && window.is_window_active()
            && self.settings.lyric_motion
            && self.settings.lyrics.karaoke
            && !player.lines.is_empty()
            && !cx.reduce_motion()
        {
            window.request_animation_frame();
        }
        let current = snapshot.current.as_ref();
        let elapsed_ms = if snapshot.playing {
            Instant::now()
                .saturating_duration_since(self.playback_sampled_at)
                .as_millis()
                .min(400) as u64
        } else {
            0
        };
        let position_ms = crate::lyrics::extrapolate_position_ms(
            snapshot.position_ms,
            snapshot.playing,
            elapsed_ms,
        );
        let position_ms = self.seek_preview.map_or(position_ms, |percent| {
            (percent * current.map_or(0, |t| t.duration_ms) as f64 / 100.) as u64
        });
        let lyric_position_ms = crate::lyrics::karaoke_position_ms(
            position_ms.saturating_add_signed(self.settings.lyrics.offset_ms),
            self.settings.lyrics.karaoke,
        );
        let active_line_index =
            current_lyric_index(&player.lines, position_ms, self.settings.lyrics.offset_ms);
        let active_line_progress = active_line_index.map_or(0.0, |index| {
            let line = &player.lines[index];
            let next_time_ms = player
                .lines
                .get(index + 1)
                .map(|next_line| next_line.time_ms)
                .unwrap_or_else(|| current.map_or(line.time_ms, |track| track.duration_ms));
            if !line.words.is_empty() {
                return line.progress(lyric_position_ms, next_time_ms);
            }
            let duration_ms = next_time_ms.saturating_sub(line.time_ms);
            if duration_ms == 0 {
                0.0
            } else {
                (lyric_position_ms.saturating_sub(line.time_ms) as f64 / duration_ms as f64)
                    .clamp(0.0, 1.0) as f32
            }
        });
        let initial_scroll_offset = (-self.now_playing_lyrics_scroll.offset().y.as_f32()).max(0.0);
        let follow_scroll = self.now_playing_lyrics_following;
        let manual_scroll_target_y = self.now_playing_lyrics_scroll_target_y;
        let target_scroll_offset = if follow_scroll {
            active_line_index.unwrap_or(0) as f32 * NOW_PLAYING_LYRIC_ROW_HEIGHT
        } else {
            manual_scroll_target_y.map_or(initial_scroll_offset, |target_y| -target_y)
        };
        let lyrics_content = if player.lines.is_empty() {
            v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .text_color(cx.theme().colors.fg_muted)
                .child("暂无歌词")
                .into_any_element()
        } else {
            let scroll = self.now_playing_lyrics_scroll.clone();
            let spring_id = current.map_or_else(
                || "now-playing-lyrics-empty-track".to_owned(),
                |track| format!("now-playing-lyrics-{:?}-{}", track.source, track.id),
            );
            v_flex()
                .w_full()
                .on_scroll(cx.listener(|this, _, _, cx| {
                    this.now_playing_lyrics_scroll_target_y = None;
                    this.handle_lyrics_scroll(cx);
                }))
                .pt(px(NOW_PLAYING_LYRIC_TOP_PADDING))
                .pb(px(NOW_PLAYING_LYRIC_TOP_PADDING))
                .children(player.lines.iter().enumerate().map(|(index, line)| {
                    let active = active_line_index == Some(index);
                    let time = line.time_ms;
                    let label: SharedString = line.text.clone().into();
                    let translation = if self.settings.lyrics.show_translation {
                        line.translation.clone()
                    } else {
                        None
                    };
                    let karaoke =
                        active && self.settings.lyric_motion && self.settings.lyrics.karaoke;
                    let distance = active_line_index.map_or(1, |i| i.abs_diff(index)).min(5) as f32;
                    let font_size = if active && self.settings.lyric_motion {
                        px(24.)
                    } else {
                        px(18.)
                    };
                    let highlight_color = rgba(crate::lyrics::tint(
                        self.settings.lyrics.highlight_color,
                        self.settings.lyrics.highlight_alpha,
                    ))
                    .into();
                    v_flex()
                        .w_full()
                        .opacity(if self.settings.lyric_blur && !active {
                            0.78 - distance * 0.09
                        } else {
                            1.
                        })
                        .h(px(NOW_PLAYING_LYRIC_ROW_HEIGHT))
                        .flex_shrink_0()
                        .justify_center()
                        .gap_1()
                        .child({
                            let mut button = Button::new(format!("lyric-{time}-{index}"))
                                .ghost()
                                .large()
                                .w_full()
                                .h(px(44.))
                                .truncate()
                                .text_center()
                                .text_size(font_size)
                                .custom(
                                    ButtonStyle::new(cx)
                                        .color(transparent_black())
                                        .foreground(if active && !karaoke {
                                            cx.theme().colors.accent
                                        } else {
                                            cx.theme().colors.fg
                                        })
                                        .hover(transparent_black())
                                        .active(transparent_black()),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let position =
                                        time.saturating_add_signed(-this.settings.lyrics.offset_ms);
                                    this.set_lyrics_following(true, cx);
                                    this.player
                                        .update(cx, |player, cx| player.seek(position, cx));
                                }));

                            if karaoke || (self.settings.lyric_blur && !active) {
                                button =
                                    button.aria_label(label.clone()).child(karaoke_lyric_text(
                                        label,
                                        if karaoke { active_line_progress } else { 0. },
                                        if active { 0. } else { distance * 0.35 },
                                        font_size,
                                        highlight_color,
                                        cx.theme().colors.fg,
                                    ));
                            } else {
                                button = button.label(label);
                            }

                            button
                        })
                        .when_some(translation, |this, text| {
                            this.child(
                                div()
                                    .w_full()
                                    .truncate()
                                    .text_sm()
                                    .text_center()
                                    .text_color(cx.theme().colors.fg_muted)
                                    .child(text),
                            )
                        })
                }))
                .with_spring(
                    spring_id,
                    SpringAnimation::new(SpringConfig::new(180.0, 28.0, 1.0))
                        .to(target_scroll_offset)
                        .from(initial_scroll_offset),
                    move |view, offset| {
                        if (offset - target_scroll_offset).abs() > 0.01 {
                            scroll.set_offset(point(px(0.), px(-offset)));
                        }
                        view
                    },
                )
                .into_any_element()
        };

        let cover = div()
            .w(px(280.))
            .h(px(280.))
            .rounded(px(24.))
            .overflow_hidden()
            .bg(cx.theme().colors.bg)
            .when_some(player.artwork.as_ref(), |view, path| {
                view.child(
                    img(path.as_ref().clone())
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
            })
            .when(player.artwork.is_none(), |view| {
                view.flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(58.))
                    .text_color(cx.theme().colors.fg_muted)
                    .child("♫")
            });

        let song_info = current
            .map(|track| {
                v_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_center()
                            .text_size(px(22.))
                            .child(track.title.clone()),
                    )
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_base()
                            .text_center()
                            .text_color(cx.theme().colors.fg_muted)
                            .child(track.artist.clone()),
                    )
                    .when(!track.album.is_empty(), |view| {
                        view.child(
                            div()
                                .w_full()
                                .truncate()
                                .text_sm()
                                .text_center()
                                .text_color(cx.theme().colors.fg_muted)
                                .child(track.album.clone()),
                        )
                    })
            })
            .unwrap_or_else(|| v_flex().items_center().child("播放列表为空"));

        v_flex()
            .flex_1()
            .w_full()
            .min_w_0()
            .min_h_0()
            .px(px(14.))
            .pt(px(10.))
            .pb(px(10.))
            .gap_3()
            .child(
                h_flex().w_full().items_center().child(
                    Button::new("now-playing-back")
                        .ghost()
                        .icon(IconName::ArrowLeft)
                        .label("返回")
                        .on_click(cx.listener(|this, _, _, cx| this.return_from_now_playing(cx))),
                ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .items_stretch()
                    .gap_6()
                    .child(
                        v_flex()
                            .w(px(320.))
                            .h_full()
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .gap_5()
                            .child(cover)
                            .child(song_info)
                            .when(snapshot.loading, |this| {
                                this.child(
                                    div()
                                        .text_sm()
                                        .text_color(cx.theme().colors.fg_muted)
                                        .child("正在解析歌曲并启动播放…"),
                                )
                            })
                            .when_some(snapshot.error.as_ref(), |view, error| {
                                view.child(
                                    div()
                                        .w_full()
                                        .text_center()
                                        .text_color(cx.theme().colors.danger)
                                        .child(error.clone()),
                                )
                            }),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .gap_2()
                            .child(
                                h_flex()
                                    .w_full()
                                    .justify_between()
                                    .child(
                                        div()
                                            .px_1()
                                            .text_sm()
                                            .text_color(cx.theme().colors.fg_muted)
                                            .child("歌词"),
                                    )
                                    .when(active_line_index.is_some(), |view| {
                                        view.child(
                                            Button::new("lyrics-follow-mode")
                                                .ghost()
                                                .label(if follow_scroll {
                                                    "解除锁定"
                                                } else {
                                                    "回到当前歌词"
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.set_lyrics_following(
                                                        !this.now_playing_lyrics_following,
                                                        cx,
                                                    );
                                                })),
                                        )
                                    }),
                            )
                            .when(player.lyrics_loading, |view| {
                                view.child(
                                    div()
                                        .px_1()
                                        .text_sm()
                                        .text_color(cx.theme().colors.fg_muted)
                                        .child("正在加载歌词…"),
                                )
                            })
                            .when_some(player.lyrics_error.as_ref(), |view, error| {
                                view.child(
                                    h_flex()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(cx.theme().colors.fg_muted)
                                                .child(format!("歌词加载失败：{error}")),
                                        )
                                        .child(
                                            Button::new("retry-lyrics")
                                                .small()
                                                .label("重新加载")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    let proxy = this.settings.use_network_proxy;
                                                    this.player.update(cx, |player, cx| {
                                                        player.load_lyrics(proxy, cx)
                                                    });
                                                })),
                                        ),
                                )
                            })
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .capture_any_mouse_down(cx.listener(
                                        |this, event: &MouseDownEvent, _, cx| {
                                            if event.button == MouseButton::Left {
                                                this.begin_lyrics_scroll_interaction(cx);
                                            }
                                        },
                                    ))
                                    .on_mouse_up(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.finish_lyrics_scroll_interaction(cx);
                                        }),
                                    )
                                    .on_mouse_up_out(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.finish_lyrics_scroll_interaction(cx);
                                        }),
                                    )
                                    .child(
                                        ScrollArea::new("now-playing-lyrics-scroll")
                                            .vertical()
                                            .track_scroll(&self.now_playing_lyrics_scroll)
                                            .flex_1()
                                            .min_w_0()
                                            .min_h_0()
                                            .child(lyrics_content),
                                    ),
                            ),
                    ),
            )
    }

    fn track_rows(
        &self,
        tracks: &[Track],
        namespace: &'static str,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.track_row_range(&Arc::from(tracks), 0..tracks.len(), namespace, cx)
    }

    fn track_row_range(
        &self,
        queue: &Arc<[Track]>,
        range: std::ops::Range<usize>,
        namespace: &'static str,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let is_search = namespace == "search";
        range
            .map(|index| {
                let track = queue[index].clone();
                let id = format!("{:?}-{}", track.source, track.id);
                let folders = self.saved_folders.get(&id);
                let is_saved = |folder: &str| folders.is_some_and(|names| names.contains(folder));
                let favorite = is_saved(&self.favorite_folder);
                let title = track.title.clone();
                let artist = track.artist.clone();
                let album = track.album.clone();
                let duration = track.duration_ms;
                let queue = queue.clone();
                let desktop = cx.weak_entity();
                let play_queue = queue.clone();
                let play_menu =
                    MenuItem::new("播放")
                        .icon(IconName::Play)
                        .on_click(move |_, cx| {
                            let _ = desktop.update(cx, |this, cx| {
                                this.play_tracks(play_queue.clone(), index, cx);
                            });
                        });

                let desktop = cx.weak_entity();
                let next_track = track.clone();
                let next_menu = MenuItem::new("下一首播放").on_click(move |_, cx| {
                    let _ = desktop.update(cx, |this, cx| {
                        this.player.update(cx, |player, cx| {
                            player.play_next(next_track.clone(), cx);
                        });
                    });
                });

                let folder_menu = self
                    .settings
                    .folders
                    .iter()
                    .cloned()
                    .map(|folder| {
                        let already_saved = is_saved(&folder);
                        let desktop = cx.weak_entity();
                        let saved_track = track.clone();
                        MenuItem::new(folder.clone())
                            .disabled(already_saved)
                            .on_click(move |_, cx| {
                                let _ = desktop.update(cx, |this, cx| {
                                    this.add_track_to_folder(
                                        folder.clone(),
                                        saved_track.clone(),
                                        cx,
                                    );
                                });
                            })
                    })
                    .collect::<Vec<_>>();

                let desktop = cx.weak_entity();
                let favorite_track = track.clone();
                let favorite_folder = self.favorite_folder.clone();
                let favorite_label = if favorite {
                    "取消收藏"
                } else {
                    "收藏到当前收藏夹"
                };
                let favorite_menu = MenuItem::new(favorite_label)
                    .icon(IconName::Heart)
                    .on_click(move |_, cx| {
                        let _ = desktop.update(cx, |this, cx| {
                            this.toggle_track_in_folder(
                                favorite_folder.clone(),
                                favorite_track.clone(),
                                cx,
                            );
                        });
                    });

                let download_menu = source::QUALITIES.iter().fold(Menu::new(), |menu, quality| {
                    let desktop = cx.weak_entity();
                    let download_track = track.clone();
                    let quality = (*quality).to_owned();
                    menu.item(MenuItem::new(quality.clone()).on_click(move |_, cx| {
                        let _ = desktop.update(cx, |this, cx| {
                            this.download_track(download_track.clone(), quality.clone(), cx);
                        });
                    }))
                });
                let download_menu =
                    MenuItem::submenu("下载", download_menu).icon(IconName::Download);

                let copy_title = track.title.clone();
                let copy_menu =
                    MenuItem::new("复制歌曲名")
                        .icon(IconName::Copy)
                        .on_click(move |_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_title.clone()));
                        });

                let menu = Menu::new()
                    .item(play_menu)
                    .item(next_menu)
                    .item(MenuItem::submenu(
                        "添加到收藏夹…",
                        folder_menu
                            .into_iter()
                            .fold(Menu::new(), |menu, item| menu.item(item)),
                    ))
                    .separator()
                    .item(download_menu)
                    .separator()
                    .item(favorite_menu)
                    .item(copy_menu);

                let row = h_flex()
                    .h(px(52.))
                    .items_center()
                    .gap_2()
                    .px_1()
                    .border_b_1()
                    .border_color(cx.theme().colors.border)
                    .child(
                        div()
                            .w(px(TRACK_INDEX_COLUMN_WIDTH))
                            .flex_shrink_0()
                            .text_sm()
                            .text_color(cx.theme().colors.fg_muted)
                            .child(format!("{:02}", index + 1)),
                    )
                    .child(
                        Button::new(format!("{namespace}-play-{id}"))
                            .ghost()
                            .flex_1()
                            .min_w_0()
                            .h(px(48.))
                            .justify_start()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.play_tracks(queue.clone(), index, cx)
                            }))
                            .child(
                                h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .when(!is_search, |view| view.justify_between())
                                    .gap_3()
                                    .child(
                                        v_flex()
                                            .min_w_0()
                                            .when(is_search, |view| view.flex_1())
                                            .gap_1()
                                            .child(div().truncate().text_base().child(title))
                                            .child(
                                                div()
                                                    .truncate()
                                                    .text_sm()
                                                    .text_color(cx.theme().colors.fg_muted)
                                                    .child(artist),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w(px(TRACK_ALBUM_COLUMN_WIDTH))
                                            .flex_shrink_0()
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .text_color(cx.theme().colors.fg_muted)
                                            .child(album),
                                    )
                                    .child(
                                        div()
                                            .w(px(TRACK_DURATION_COLUMN_WIDTH))
                                            .flex_shrink_0()
                                            .text_right()
                                            .text_sm()
                                            .text_color(cx.theme().colors.fg_muted)
                                            .child(format_time(duration)),
                                    ),
                            ),
                    )
                    .child(
                        Button::new(format!("{namespace}-save-{id}"))
                            .ghost()
                            .small()
                            .w(px(TRACK_FAVORITE_COLUMN_WIDTH))
                            .icon(IconName::Heart)
                            .tooltip(if favorite { "取消收藏" } else { "收藏" })
                            .when(favorite, |button| {
                                button.custom(
                                    ButtonStyle::new(cx)
                                        .color(transparent_black())
                                        .foreground(cx.theme().colors.danger)
                                        .hover(cx.theme().colors.selection)
                                        .active(cx.theme().colors.selection),
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_track(track.clone(), cx)
                            })),
                    )
                    .into_any_element();

                ContextMenu::new(format!("{namespace}-context-{id}"), menu)
                    .w_full()
                    .h(px(52.))
                    .child(row)
                    .into_any_element()
            })
            .collect()
    }

    fn finish_seek(&mut self, cx: &mut Context<Self>) {
        self.seek_dragging = false;
        if let Some(value) = self.seek_preview.take() {
            self.player.update(cx, |player, cx| {
                let duration = player
                    .snapshot
                    .current
                    .as_ref()
                    .map_or(0, |track| track.duration_ms);
                player.seek(
                    (value.clamp(0.0, 100.0) * duration as f64 / 100.0) as u64,
                    cx,
                );
            });
            cx.notify();
        }
    }

    fn render_player_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let player = self.player.read(cx);
        let snapshot = &player.snapshot;
        let current = snapshot.current.as_ref();
        let duration = current.map(|track| track.duration_ms).unwrap_or(0);
        let position = snapshot.position_ms.min(duration.max(snapshot.position_ms));
        let track_title = current
            .map(|track| track.title.clone())
            .unwrap_or_else(|| "未在播放".into());
        let track_subtitle = snapshot
            .error
            .clone()
            .or_else(|| snapshot.loading.then_some("正在解析整曲地址".into()))
            .or_else(|| current.map(|track| format!("{} · 查看歌词", track.artist)))
            .unwrap_or_else(|| "搜索音乐，或打开一个歌单".into());
        let artwork = player.artwork.clone();
        let play_icon = if snapshot.playing {
            IconName::Pause
        } else {
            IconName::Play
        };
        let volume_icon = if snapshot.volume > 0.0 {
            IconName::Volume2
        } else {
            IconName::VolumeX
        };
        let mode = self.settings.playback_mode;
        let favorite = current.is_some_and(|track| {
            self.settings
                .saved_tracks
                .iter()
                .any(|saved| saved.matches(&self.favorite_folder, track))
        });

        let favorite_menu_owner = cx.weak_entity();
        let favorite_menu = current.cloned().map(|track| {
            self.settings
                .folders
                .iter()
                .cloned()
                .fold(Menu::new(), |menu, folder| {
                    let saved = self
                        .settings
                        .saved_tracks
                        .iter()
                        .any(|item| item.matches(&folder, &track));
                    let label = if saved {
                        format!("✓ {folder}")
                    } else {
                        format!("收藏到 {folder}")
                    };
                    let desktop = favorite_menu_owner.clone();
                    let saved_track = track.clone();
                    menu.item(MenuItem::new(label).on_click(move |_, cx| {
                        let _ = desktop.update(cx, |this, cx| {
                            this.toggle_track_in_folder(folder.clone(), saved_track.clone(), cx);
                        });
                    }))
                })
        });

        let mute = cx.weak_entity();
        let lower = mute.clone();
        let raise = mute.clone();
        let spatial = mute.clone();
        let audio_menu = Menu::new()
            .item(
                MenuItem::new(if snapshot.volume > 0.0 {
                    "静音"
                } else {
                    "恢复音量"
                })
                .on_click(move |_, cx| {
                    let _ = mute.update(cx, |this, cx| {
                        this.toggle_mute(cx);
                    });
                }),
            )
            .item(MenuItem::new("音量降低").on_click(move |_, cx| {
                let _ = lower.update(cx, |this, cx| {
                    let volume = this.player.read(cx).snapshot.volume - 0.05;
                    this.set_player_volume(volume, cx);
                });
            }))
            .item(MenuItem::new("音量提高").on_click(move |_, cx| {
                let _ = raise.update(cx, |this, cx| {
                    let volume = this.player.read(cx).snapshot.volume + 0.05;
                    this.set_player_volume(volume, cx);
                });
            }))
            .item(
                MenuItem::check(
                    if self.settings.spatial_audio_enabled {
                        "关闭空间音效"
                    } else {
                        "开启空间音效"
                    },
                    self.settings.spatial_audio_enabled,
                )
                .on_click(move |_, cx| {
                    let _ = spatial.update(cx, |this, cx| {
                        this.settings.spatial_audio_enabled = !this.settings.spatial_audio_enabled;
                        let enabled = this.settings.spatial_audio_enabled;
                        let strength = this.settings.spatial_audio_strength;
                        this.player
                            .update(cx, |player, _| player.set_spatial(enabled, strength));
                        this.save(cx);
                    });
                }),
            );

        h_flex()
            .w_full()
            .h(px(66.))
            .items_center()
            .gap_3()
            .border_t_1()
            .border_color(cx.theme().colors.border.opacity(0.7))
            .bg(cx.theme().colors.bg)
            .px_3()
            .child(
                Button::new("current-track")
                    .ghost()
                    .h(px(52.))
                    .max_w(px(256.))
                    .min_w_0()
                    .justify_start()
                    .gap_3()
                    .disabled(current.is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.set_page(Page::NowPlaying, cx)))
                    .child(
                        div()
                            .size_12()
                            .flex_shrink_0()
                            .rounded(px(4.))
                            .overflow_hidden()
                            .bg(cx.theme().colors.sunken)
                            .when_some(artwork, |view, path| {
                                view.child(
                                    img(path.as_ref().clone())
                                        .size_full()
                                        .object_fit(ObjectFit::Contain),
                                )
                            })
                            .when(player.artwork.is_none(), |view| {
                                view.items_center().justify_center().child(
                                    Icon::new(IconName::Music)
                                        .size(IconSize::Sm)
                                        .color(cx.theme().colors.fg_muted),
                                )
                            }),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .truncate()
                                    .text_base()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(track_title),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .text_color(cx.theme().colors.fg_muted)
                                    .child(track_subtitle),
                            ),
                    ),
            )
            .child(div().flex_1().min_w_0())
            .child(
                h_flex()
                    .w(px(240.))
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(40.))
                            .text_right()
                            .text_sm()
                            .text_color(cx.theme().colors.fg_muted)
                            .child(format_time(position)),
                    )
                    .child(
                        div()
                            .id("seek-gesture")
                            .flex_1()
                            .min_w_0()
                            .capture_any_mouse_down(cx.listener(
                                |this, event: &MouseDownEvent, _, _| {
                                    if event.button == MouseButton::Left {
                                        this.seek_dragging = true;
                                    }
                                },
                            ))
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| this.finish_seek(cx)),
                            )
                            .on_mouse_up_out(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| this.finish_seek(cx)),
                            )
                            .child(
                                Slider::new(
                                    "progress",
                                    self.seek_preview.unwrap_or_else(|| {
                                        if duration == 0 {
                                            0.0
                                        } else {
                                            position as f64 * 100.0 / duration as f64
                                        }
                                    }),
                                )
                                .label("播放进度")
                                .range(0.0, 100.0)
                                .step(1.0)
                                .disabled(duration == 0)
                                .on_change({
                                    let owner = cx.weak_entity();
                                    move |value, _, cx| {
                                        let _ = owner.update(cx, |this, cx| {
                                            this.now_playing_lyrics_following = true;
                                            this.seek_preview = Some(value);
                                            if this.seek_dragging {
                                                cx.notify();
                                            } else {
                                                this.finish_seek(cx);
                                            }
                                        });
                                    }
                                }),
                            ),
                    )
                    .child(
                        div()
                            .w(px(40.))
                            .text_sm()
                            .text_color(cx.theme().colors.fg_muted)
                            .child(format_time(duration)),
                    ),
            )
            .child({
                let mut favorite_button = Button::new("player-favorite")
                    .ghost()
                    .small()
                    .icon(IconName::Heart)
                    .tooltip(if favorite {
                        "选择收藏文件夹（当前已收藏）"
                    } else {
                        "选择收藏文件夹"
                    })
                    .disabled(current.is_none())
                    .when(favorite, |button| {
                        button.custom(
                            ButtonStyle::new(cx)
                                .color(transparent_black())
                                .foreground(cx.theme().colors.danger)
                                .hover(cx.theme().colors.selection)
                                .active(cx.theme().colors.selection),
                        )
                    });
                if let Some(menu) = favorite_menu {
                    favorite_button = favorite_button.menu(menu);
                }

                h_flex()
                    .items_center()
                    .gap_1()
                    .flex_shrink_0()
                    .child(favorite_button)
                    .child(
                        Button::new("lyrics-window")
                            .ghost()
                            .small()
                            .icon(IconName::Captions)
                            .tooltip(if self.settings.lyrics.locked {
                                "桌面歌词（右键解锁拖动）"
                            } else {
                                "桌面歌词（右键锁定位置）"
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_lyrics_enabled(!this.settings.lyrics_enabled, window, cx);
                            }))
                            .on_right_mouse_down(cx.listener(|this, _, window, cx| {
                                this.toggle_lyrics_lock(window, cx);
                            })),
                    )
                    .child(
                        Button::new("volume-controls")
                            .ghost()
                            .small()
                            .icon(volume_icon)
                            .tooltip("音量与音效")
                            .menu(audio_menu),
                    )
                    .child(
                        div().w_16().flex_shrink_0().child(
                            Slider::new("volume", (snapshot.volume * 100.0).round().into())
                                .label("音量")
                                .range(0.0, 100.0)
                                .step(1.0)
                                .on_change({
                                    let desktop = cx.weak_entity();
                                    move |value, _, cx| {
                                        let _ = desktop.update(cx, |this, cx| {
                                            this.set_player_volume(value as f32 / 100.0, cx);
                                        });
                                    }
                                }),
                        ),
                    )
                    .child(
                        Button::new("mode")
                            .ghost()
                            .small()
                            .icon(mode_icon(mode))
                            .tooltip(format!("播放方式：{}，点击切换", mode.label()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.settings.playback_mode = this.settings.playback_mode.next();
                                this.save(cx);
                            })),
                    )
                    .child(
                        Button::new("previous")
                            .ghost()
                            .small()
                            .icon(IconName::SkipBack)
                            .tooltip("上一首")
                            .disabled(current.is_none())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.player
                                    .update(cx, |player, cx| player.advance(true, false, cx));
                            })),
                    )
                    .child(
                        Button::new("toggle-play")
                            .ghost()
                            .large()
                            .icon(play_icon)
                            .tooltip(if snapshot.playing { "暂停" } else { "播放" })
                            .custom(
                                ButtonStyle::new(cx)
                                    .color(transparent_black())
                                    .foreground(cx.theme().colors.accent)
                                    .hover(cx.theme().colors.selection)
                                    .active(cx.theme().colors.selection),
                            )
                            .disabled(current.is_none())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.player.update(cx, |player, cx| player.toggle(cx));
                            })),
                    )
                    .child(
                        Button::new("next")
                            .ghost()
                            .small()
                            .icon(IconName::SkipForward)
                            .tooltip("下一首")
                            .disabled(current.is_none())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.player
                                    .update(cx, |player, cx| player.advance(false, false, cx));
                            })),
                    )
            })
    }
    fn render_content(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if matches!(self.page, Page::NowPlaying | Page::Rankings)
            && self.selected_playlist.is_none()
        {
            return v_flex()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .when_some(self.status.as_ref(), |view, status| {
                    view.child(
                        div()
                            .px_4()
                            .py_1()
                            .text_sm()
                            .text_color(cx.theme().colors.danger)
                            .child(status.clone()),
                    )
                })
                .child(if self.page == Page::Rankings {
                    self.render_rankings(cx).into_any_element()
                } else {
                    self.render_now_playing(window, cx).into_any_element()
                });
        }

        let (scroll_id, page) = if let Some(playlist) = &self.selected_playlist {
            (
                "playlist-detail-scroll",
                self.render_playlist_detail(playlist, cx).into_any_element(),
            )
        } else {
            let page = match self.page {
                Page::Home => self.render_home(cx).into_any_element(),
                Page::Search => self.render_search(window, cx).into_any_element(),
                Page::Network => self.render_network(cx).into_any_element(),
                Page::Library => self.render_library(cx).into_any_element(),
                Page::Rankings | Page::NowPlaying => unreachable!(),
                Page::Favorites => self.render_favorites(cx).into_any_element(),
                Page::Sources => self.render_sources(cx).into_any_element(),
                Page::Settings => self.render_preferences(cx).into_any_element(),
            };
            ("page-scroll", page)
        };
        let scroll_handle = if self.selected_playlist.is_some() {
            &self.playlist_detail_scroll
        } else {
            &self.page_scroll
        };
        v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .when_some(self.status.as_ref(), |view, status| {
                view.child(
                    div()
                        .px_4()
                        .py_1()
                        .text_sm()
                        .text_color(cx.theme().colors.danger)
                        .child(status.clone()),
                )
            })
            .child(
                ScrollArea::new(scroll_id)
                    .vertical()
                    .track_scroll(scroll_handle)
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .px(px(14.))
                    .pt(
                        if self.page == Page::Home && self.selected_playlist.is_none() {
                            px(34.)
                        } else {
                            px(10.)
                        },
                    )
                    .pb(px(10.))
                    .child(page),
            )
    }
}

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut page_buttons = Vec::with_capacity(Page::NAV.len());
        for &(page, label) in &Page::NAV {
            page_buttons.push(self.page_button(page, label, cx).into_any_element());
        }

        FocusScope::new(&self.focus)
            .root()
            .flex()
            .flex_col()
            .size_full()
            .font_family(theme::FONT)
            .bg(cx.theme().colors.bg)
            .text_color(cx.theme().colors.fg)
            .relative()
            .when(
                self.page == Page::NowPlaying && self.settings.flow_enabled,
                |v| v.child(self.fluid.clone()),
            )
            .child(self.mouse_scroll_controller(cx))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .h(px(44.))
                    .bg(cx.theme().colors.bg)
                    .child(
                        drag_region("title-bar-sidebar", window, cx)
                            .w(px(72.))
                            .h_full()
                            .flex_shrink_0()
                            .bg(theme::sidebar(cx.theme().is_dark())),
                    )
                    .child(
                        h_flex()
                            .ml_3()
                            .w(px(440.))
                            .min_w_0()
                            .h(px(36.))
                            .gap_1()
                            .rounded(px(4.))
                            .bg(cx.theme().colors.border_strong)
                            .px_1()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&self.search_input).size(ControlSize::Lg)),
                            )
                            .child(
                                Button::new("search")
                                    .ghost()
                                    .flex_shrink_0()
                                    .icon(IconName::Search)
                                    .tooltip(if self.busy { "正在搜索" } else { "搜索" })
                                    .on_click(cx.listener(|this, _, _, cx| this.search(cx))),
                            ),
                    )
                    .child(drag_region("main-title-bar", window, cx).flex_1().h_full())
                    .child(
                        WindowControls::new("main-window-controls")
                            .on_close(self.platform.close_main_handler()),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(
                        v_flex()
                            .w(px(72.))
                            .h_full()
                            .items_center()
                            .bg(theme::sidebar(cx.theme().is_dark()))
                            .child(div().w_full().h(px(4.)))
                            .children(page_buttons)
                            .child(div().flex_1().min_h_0()),
                    )
                    .child(self.render_content(window, cx)),
            )
            .child(self.render_player_bar(cx))
    }
}

fn mode_icon(mode: PlaybackMode) -> IconName {
    match mode {
        PlaybackMode::Sequence => IconName::ArrowDownUp,
        PlaybackMode::ListLoop => IconName::Repeat,
        PlaybackMode::Shuffle => IconName::Shuffle,
        PlaybackMode::SingleLoop => IconName::Repeat1,
    }
}

fn format_time(milliseconds: u64) -> String {
    let total_seconds = milliseconds / 1000;
    format!("{}:{:02}", total_seconds / 60, total_seconds % 60)
}

fn format_count(count: u64) -> String {
    if count >= 100_000_000 {
        format!("{:.1}亿", count as f64 / 100_000_000.0)
    } else if count >= 10_000 {
        format!("{:.1}万", count as f64 / 10_000.0)
    } else {
        format!("{count}次播放")
    }
}

fn download_track_to_file(
    track: Track,
    quality: &str,
    scripts: &[String],
    aggregate_sources: bool,
    use_proxy: bool,
) -> Result<PathBuf, String> {
    if track.source == TrackSource::WebDav {
        return Err("网络曲库仅支持在线播放".into());
    }
    let bytes = if track.source == TrackSource::Local || local_file_exists(&track.uri) {
        let path = track
            .uri
            .strip_prefix("file:///")
            .map(|value| value.replace('/', "\\"))
            .unwrap_or_else(|| track.uri.clone());
        fs::read(path).map_err(|error| format!("读取本地音频失败：{error}"))?
    } else {
        let source_key = crate::source::source_key(track.source);
        let song_id = track.source_id.as_deref();
        let mut candidates = Vec::new();
        if !track.uri.trim().is_empty() {
            candidates.push(track.uri.clone());
        }
        if let (Some(source_key), Some(song_id)) = (source_key, song_id) {
            for script in scripts {
                if !aggregate_sources && !candidates.is_empty() {
                    break;
                }
                if let Ok(url) =
                    crate::source::resolve_url(script, source_key, song_id, quality, use_proxy)
                {
                    candidates.push(url);
                    if !aggregate_sources {
                        break;
                    }
                }
            }
        }
        if candidates.is_empty() {
            return Err("该歌曲没有可下载的音频地址".into());
        }
        let mut last_error = None;
        let mut downloaded = None;
        for url in candidates {
            match crate::audio::download_audio_with_proxy(&url, use_proxy) {
                Ok(bytes) => {
                    downloaded = Some(bytes);
                    break;
                }
                Err(error) => last_error = Some(error),
            }
        }
        downloaded.ok_or_else(|| last_error.unwrap_or_else(|| "所有音源都无法下载这首歌".into()))?
    };

    let directory = download_directory()?;
    fs::create_dir_all(&directory).map_err(|error| format!("创建下载目录失败：{error}"))?;
    let extension = download_extension(quality);
    let stem = sanitize_file_name(&format!("{} - {}", track.title, track.artist));
    let path = unique_download_path(&directory, &stem, extension);
    fs::write(&path, bytes).map_err(|error| format!("保存音频失败：{error}"))?;
    Ok(path)
}

fn local_file_exists(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("data:")
    {
        return false;
    }
    let path = trimmed
        .strip_prefix("file:///")
        .map(|value| value.replace('/', "\\"))
        .or_else(|| {
            trimmed
                .strip_prefix("file://")
                .map(|value| value.replace('/', "\\"))
        })
        .unwrap_or_else(|| trimmed.to_owned());
    fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
}

fn download_directory() -> Result<PathBuf, String> {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME").map(PathBuf::from);
    home.map(|path| path.join("Downloads"))
        .ok_or_else(|| "无法确定系统下载目录".into())
}

fn download_extension(quality: &str) -> &'static str {
    match quality {
        "flac" | "flac24bit" | "hires" => "flac",
        "ape" => "ape",
        "wav" => "wav",
        _ => "mp3",
    }
}

fn sanitize_file_name(value: &str) -> String {
    let sanitized = value
        .chars()
        .map(|character| match character {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            character if character.is_control() => '_',
            character => character,
        })
        .collect::<String>();
    sanitized.trim().trim_end_matches('.').to_owned()
}

fn unique_download_path(directory: &std::path::Path, stem: &str, extension: &str) -> PathBuf {
    let base = if stem.is_empty() {
        "未命名歌曲"
    } else {
        stem
    };
    let first = directory.join(format!("{base}.{extension}"));
    if !first.exists() {
        return first;
    }
    for index in 1.. {
        let candidate = directory.join(format!("{base} ({index}).{extension}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!()
}

fn playlist_artwork_key(playlist: &PlatformPlaylist) -> String {
    format!("playlist-{:?}-{}", playlist.channel, playlist.id)
}

fn saved_folder_index(settings: &AppSettings) -> HashMap<String, HashSet<String>> {
    let mut folders = HashMap::new();
    for saved in &settings.saved_tracks {
        let key = format!("{:?}-{}", saved.track.source, saved.track.id);
        folders
            .entry(key)
            .or_insert_with(HashSet::new)
            .insert(saved.folder.clone());
    }
    folders
}

fn ranking_list<R: IntoElement>(
    id: &'static str,
    count: usize,
    scroll: &UniformListScrollHandle,
    render: impl Fn(std::ops::Range<usize>, &mut Window, &mut App) -> Vec<R> + 'static,
) -> impl IntoElement {
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .pr_2()
        .child(
            uniform_list(id, count, render)
                .track_scroll(scroll)
                .size_full(),
        )
        .child(Scrollbar::new(
            format!("{id}-bar"),
            &scroll.0.borrow().base_handle,
            Axis::Vertical,
        ))
}

fn ranking_artwork_key(ranking: &PlatformRanking) -> String {
    format!("ranking-{:?}-{}", ranking.channel, ranking.id)
}

fn snapshot_mode(mode: PlaybackMode) -> &'static str {
    mode.label()
}

fn karaoke_lyric_text(
    text: SharedString,
    progress: f32,
    blur: f32,
    font_size: Pixels,
    highlight_color: Hsla,
    foreground: Hsla,
) -> impl IntoElement {
    let font = Font {
        weight: FontWeight::NORMAL,
        ..font(theme::FONT)
    };
    canvas(
        |bounds, _, _| bounds,
        move |bounds, _, window, cx| {
            let text_len = text.len();
            if text_len == 0 {
                return;
            }

            let make_run = |color: Hsla| TextRun {
                len: text_len,
                font: font.clone(),
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let mut foreground = foreground;
            if blur > 0. {
                foreground.a *= 0.17;
            }
            let foreground_runs = [make_run(foreground)];
            let foreground_line =
                window
                    .text_system()
                    .shape_line(text.clone(), font_size, &foreground_runs, None);
            let line_height = font_size * 1.32;
            let origin = point(
                bounds.origin.x,
                bounds.origin.y + (bounds.size.height - line_height) / 2.0,
            );
            if blur > 0. {
                for (dx, dy) in [
                    (-1., 0.),
                    (1., 0.),
                    (0., -1.),
                    (0., 1.),
                    (-0.7, -0.7),
                    (0.7, 0.7),
                    (-0.7, 0.7),
                    (0.7, -0.7),
                ] {
                    let _ = foreground_line.paint(
                        origin + point(px(dx * blur), px(dy * blur)),
                        line_height,
                        TextAlign::Center,
                        Some(bounds.size.width),
                        window,
                        cx,
                    );
                }
            }
            let _ = foreground_line.paint(
                origin,
                line_height,
                TextAlign::Center,
                Some(bounds.size.width),
                window,
                cx,
            );

            let reveal_bounds =
                karaoke_reveal_bounds(bounds, foreground_line.width(), TextAlign::Center, progress);
            if reveal_bounds.size.width > px(0.0) {
                let highlight_runs = [make_run(highlight_color)];
                let highlight_line =
                    window
                        .text_system()
                        .shape_line(text, font_size, &highlight_runs, None);
                let _ = window.with_content_mask(
                    Some(ContentMask {
                        bounds: reveal_bounds,
                    }),
                    |window| {
                        highlight_line.paint(
                            origin,
                            line_height,
                            TextAlign::Center,
                            Some(bounds.size.width),
                            window,
                            cx,
                        )
                    },
                );
            }
        },
    )
    .size_full()
}

fn karaoke_reveal_bounds(
    bounds: Bounds<Pixels>,
    line_width: Pixels,
    alignment: TextAlign,
    progress: f32,
) -> Bounds<Pixels> {
    let left = match alignment {
        TextAlign::Left => bounds.origin.x,
        TextAlign::Center => bounds.origin.x + (bounds.size.width - line_width) / 2.0,
        TextAlign::Right => bounds.origin.x + bounds.size.width - line_width,
    };
    let reveal_width = px(crate::lyrics::karaoke_reveal_width(
        line_width.as_f32(),
        progress,
    ));
    Bounds::new(
        point(left, bounds.origin.y),
        size(reveal_width, bounds.size.height),
    )
}

fn current_lyric_index(lines: &[LyricLine], position_ms: u64, offset_ms: i64) -> Option<usize> {
    let time = position_ms.saturating_add_signed(offset_ms);
    let count = lines.partition_point(|line| line.time_ms <= time);
    count.checked_sub(1)
}

fn should_follow_lyrics(
    scroll_top: f32,
    active_line_index: Option<usize>,
    line_count: usize,
) -> bool {
    let Some(active_line_index) = active_line_index else {
        return false;
    };
    let Some(last_line_index) = line_count.checked_sub(1) else {
        return false;
    };
    if active_line_index > last_line_index {
        return false;
    }

    let manual_line_position = scroll_top.max(0.0) / NOW_PLAYING_LYRIC_ROW_HEIGHT;
    let nearest_line_position = manual_line_position.round();
    if (manual_line_position - nearest_line_position).abs() > LYRIC_RELOCK_ALIGNMENT_TOLERANCE {
        return false;
    }
    let manual_line_index = nearest_line_position as usize;
    manual_line_index
        .min(last_line_index)
        .abs_diff(active_line_index)
        <= 1
}

fn mouse_scroll_target(current_target: f32, delta: f32, max_offset: f32) -> f32 {
    let current_target = finite_scroll_value(current_target);
    let delta = finite_scroll_value(delta);
    let max_offset = finite_scroll_value(max_offset).max(0.0);
    (current_target + delta).clamp(-max_offset, 0.0)
}

fn mouse_scroll_offset(from: f32, target: f32, progress: f32) -> f32 {
    let from = finite_scroll_value(from);
    let target = finite_scroll_value(target);
    let progress = finite_scroll_value(progress).clamp(0.0, 1.0);
    let eased_progress = 1.0 - (1.0 - progress).powi(3);
    from + (target - from) * eased_progress
}

fn finite_scroll_value(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

#[cfg(test)]
mod lyrics_follow_tests {
    use super::{
        NOW_PLAYING_LYRIC_ROW_HEIGHT, mouse_scroll_offset, mouse_scroll_target,
        should_follow_lyrics,
    };

    #[test]
    fn locks_at_the_playing_line_and_its_neighbors() {
        let active_line_index = Some(8);
        for manual_line_index in [7, 8, 9] {
            assert!(should_follow_lyrics(
                manual_line_index as f32 * NOW_PLAYING_LYRIC_ROW_HEIGHT,
                active_line_index,
                20,
            ));
        }
    }

    #[test]
    fn stays_unlocked_when_the_manual_line_is_far_from_playback() {
        assert!(!should_follow_lyrics(
            6.0 * NOW_PLAYING_LYRIC_ROW_HEIGHT,
            Some(8),
            20,
        ));
        assert!(!should_follow_lyrics(
            10.0 * NOW_PLAYING_LYRIC_ROW_HEIGHT,
            Some(8),
            20,
        ));
    }

    #[test]
    fn does_not_relock_between_rows_after_a_wheel_step() {
        let playback_offset = 8.0 * NOW_PLAYING_LYRIC_ROW_HEIGHT;
        let one_wheel_step = 60.0;

        assert!(!should_follow_lyrics(
            playback_offset + one_wheel_step,
            Some(8),
            20,
        ));
    }

    #[test]
    fn relocks_when_the_current_or_neighbor_line_is_aligned() {
        let active_line_index = Some(8);
        for aligned_line_index in [7.0, 8.0, 9.0] {
            assert!(should_follow_lyrics(
                aligned_line_index * NOW_PLAYING_LYRIC_ROW_HEIGHT
                    + 0.15 * NOW_PLAYING_LYRIC_ROW_HEIGHT,
                active_line_index,
                20,
            ));
        }
    }

    #[test]
    fn does_not_lock_without_an_active_lyric() {
        assert!(!should_follow_lyrics(0.0, None, 20));
        assert!(!should_follow_lyrics(0.0, Some(0), 0));
    }

    #[test]
    fn mouse_wheel_scroll_target_stays_within_the_scroll_extent() {
        assert_eq!(mouse_scroll_target(-40.0, -120.0, 200.0), -160.0);
        assert_eq!(mouse_scroll_target(-180.0, -120.0, 200.0), -200.0);
        assert_eq!(mouse_scroll_target(-20.0, 60.0, 200.0), 0.0);
    }

    #[test]
    fn mouse_wheel_scroll_moves_continuously_toward_its_target() {
        let midpoint = mouse_scroll_offset(0.0, -120.0, 0.5);
        assert_eq!(mouse_scroll_offset(0.0, -120.0, 0.0), 0.0);
        assert!(midpoint < 0.0 && midpoint > -120.0);
        assert_eq!(mouse_scroll_offset(0.0, -120.0, 1.0), -120.0);
    }

    #[test]
    fn mouse_wheel_scroll_sanitizes_non_finite_values() {
        assert_eq!(mouse_scroll_target(f32::NAN, -120.0, 200.0), -120.0);
        assert_eq!(mouse_scroll_target(-40.0, f32::INFINITY, 200.0), -40.0);
        assert!(mouse_scroll_offset(f32::NAN, -120.0, 0.5).is_finite());
    }
}
