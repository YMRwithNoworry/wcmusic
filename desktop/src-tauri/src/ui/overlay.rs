use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ely_core::{buttons::IconButton, primitives::IconName, theme::ControlSize};
use gpui::prelude::FluentBuilder as _;
use gpui::*;
#[cfg(windows)]
use raw_window_handle::HasWindowHandle;

use crate::lyrics::{LyricLine, LyricsStyle};

use super::{Desktop, Player};

// 与洛雪音乐一致，设置中的桌面歌词字号按像素原值绘制。
const DESKTOP_LYRIC_FONT_SCALE: f32 = 1.0;
const DESKTOP_LYRIC_LINE_TRANSITION: Duration = Duration::from_millis(420);
const DESKTOP_LYRIC_FRAME_INTERVAL: Duration = Duration::from_micros(16_667);

#[derive(Clone)]
pub(super) struct Overlay {
    window: WindowHandle<OverlayView>,
    view: Entity<OverlayView>,
    player: Entity<Player>,
    native_handle: isize,
    locked: bool,
}

impl Overlay {
    pub(super) fn open(
        owner: WeakEntity<Desktop>,
        player: Entity<Player>,
        mut style: LyricsStyle,
        cx: &mut App,
    ) -> Result<Self, String> {
        style.clamp();
        let window_bounds = bounds(
            point(
                px(style.window_x.unwrap_or(120.0)),
                px(style.window_y.unwrap_or(120.0)),
            ),
            size(px(style.window_width), px(style.window_height)),
        );
        let mut options = WindowOptions::default();
        options.window_bounds = Some(WindowBounds::Windowed(window_bounds));
        options.titlebar = None;
        options.focus = false;
        options.kind = WindowKind::PopUp;
        // The lyrics window stays unfocused by design. GPUI defaults inactive
        // windows to roughly 30 FPS, which makes karaoke and line transitions
        // visibly stutter. Keep every power-state limit at the 60 FPS interval.
        options.inactive_frame_interval = Some(DESKTOP_LYRIC_FRAME_INTERVAL);
        options.low_power_frame_interval = Some(DESKTOP_LYRIC_FRAME_INTERVAL);
        options.thermal_frame_interval = Some(DESKTOP_LYRIC_FRAME_INTERVAL);
        let can_manipulate_window = overlay_window_can_be_manipulated(style.locked);
        options.is_movable = can_manipulate_window;
        options.is_resizable = can_manipulate_window;
        options.is_minimizable = false;
        options.window_background = WindowBackgroundAppearance::Transparent;
        options.window_min_size = Some(size(px(360.0), px(120.0)));

        let native_window = Rc::new(RefCell::new(None));
        let native_window_for_build = native_window.clone();
        let owner_for_close = owner.clone();
        let player_for_view = player.clone();
        let initial_style = style.clone();
        let initially_paused = !player.read(cx).snapshot.playing;
        let window = cx
            .open_window(options, move |window, cx| {
                let result = native_handle(window).and_then(|handle| {
                    set_native_style(handle, &initial_style, initially_paused)?;
                    Ok(handle)
                });
                *native_window_for_build.borrow_mut() = Some(result);
                window.set_background_appearance(WindowBackgroundAppearance::Transparent);
                window.on_window_should_close(cx, move |_, cx| {
                    let owner = owner_for_close.clone();
                    cx.defer(move |cx| {
                        if let Some(desktop) = owner.upgrade() {
                            if let Some(window) =
                                desktop.read(cx).main_window().downcast::<Desktop>()
                            {
                                let _ = window.update(cx, |desktop, window, cx| {
                                    desktop.set_lyrics_enabled(false, window, cx);
                                });
                            }
                        }
                    });
                    true
                });
                cx.new(|cx| OverlayView::new(owner, player_for_view, initial_style, window, cx))
            })
            .map_err(|error| error.to_string())?;
        let view = window.entity(cx).map_err(|error| error.to_string())?;
        let native_handle = match native_window.borrow_mut().take() {
            Some(Ok(handle)) => handle,
            Some(Err(error)) => {
                let _ = window.update(cx, |_, window, _| window.remove_window());
                return Err(error);
            }
            None => {
                let _ = window.update(cx, |_, window, _| window.remove_window());
                return Err("桌面歌词窗口未创建原生窗口句柄".to_owned());
            }
        };

        Ok(Self {
            window,
            view,
            player,
            native_handle,
            locked: style.locked,
        })
    }

    pub(super) fn is_locked(&self) -> bool {
        self.locked
    }

    pub(super) fn apply(&self, style: &LyricsStyle, cx: &mut App) {
        let style = style.clone();
        let playing = self.player.read(cx).snapshot.playing;
        let _ = self.view.update(cx, |view, cx| {
            view.font_family = style.font_family.clone().into();
            view.style = style.clone();
            view.native_interactive = !style.locked && !(style.hide_when_paused && !playing);
            let now = Instant::now();
            let animate_line_change = !cx.reduce_motion()
                && !matches!(style.animation, crate::lyrics::LyricsAnimation::Off);
            view.line_transition.set_target(
                view.current_line_index(now, cx),
                now,
                animate_line_change,
            );
            cx.notify();
        });
        if let Err(error) = set_native_style(self.native_handle, &style, !playing) {
            eprintln!("应用桌面歌词窗口设置失败：{error}");
        }
    }

    pub(super) fn close(self, cx: &mut App) {
        let _ = self
            .window
            .update(cx, |_, window, _| window.remove_window());
    }
}

struct OverlayView {
    owner: WeakEntity<Desktop>,
    player: Entity<Player>,
    style: LyricsStyle,
    font_family: SharedString,
    lines: Vec<PreparedLine>,
    track_key: Option<(String, String)>,
    line_transition: LineTransition,
    has_translation: bool,
    sampled_at: Instant,
    native_handle: isize,
    native_interactive: bool,
    pending_bounds: Option<Bounds<Pixels>>,
    bounds_save_task: Option<Task<()>>,
    _player_subscription: Option<Subscription>,
    _bounds_subscription: Option<Subscription>,
}

impl OverlayView {
    fn new(
        owner: WeakEntity<Desktop>,
        player: Entity<Player>,
        style: LyricsStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let native_handle = native_handle(window).unwrap_or_default();
        let mut view = Self {
            owner,
            player: player.clone(),
            font_family: style.font_family.clone().into(),
            style,
            lines: Vec::new(),
            track_key: None,
            line_transition: LineTransition::new(None, Instant::now()),
            has_translation: false,
            sampled_at: Instant::now(),
            native_handle,
            native_interactive: false,
            pending_bounds: None,
            bounds_save_task: None,
            _player_subscription: None,
            _bounds_subscription: None,
        };
        view.refresh_player_data(cx);
        let now = Instant::now();
        view.line_transition
            .reset(view.current_line_index(now, cx), now);
        let player_subscription = cx.observe(&player, |this, _, cx| {
            let now = Instant::now();
            this.sampled_at = now;
            if this.refresh_player_data(cx) {
                this.line_transition
                    .reset(this.current_line_index(now, cx), now);
            } else {
                let animate = !cx.reduce_motion()
                    && !matches!(this.style.animation, crate::lyrics::LyricsAnimation::Off);
                this.line_transition
                    .set_target(this.current_line_index(now, cx), now, animate);
            }
            this.apply_player_interaction(cx);
            cx.notify();
        });
        let bounds_subscription = cx.observe_window_bounds(window, |this, window, cx| {
            this.schedule_bounds_save(window.bounds(), cx);
        });
        view._player_subscription = Some(player_subscription);
        view._bounds_subscription = Some(bounds_subscription);
        view
    }

    fn refresh_player_data(&mut self, cx: &App) -> bool {
        let player = self.player.read(cx);
        let track_key = player
            .snapshot
            .current
            .as_ref()
            .map(|track| (format!("{:?}", track.source), track.id.clone()));
        let lines_changed = track_key != self.track_key
            || self.lines.len() != player.lines.len()
            || self
                .lines
                .iter()
                .zip(&player.lines)
                .any(|(prepared, line)| {
                    prepared.time_ms != line.time_ms
                        || prepared.text.as_ref()
                            != line
                                .text
                                .lines()
                                .next()
                                .filter(|text| !text.is_empty())
                                .unwrap_or("♪")
                        || prepared.translation.as_deref()
                            != line.translation.as_deref().filter(|translation| {
                                !translation.trim().is_empty() && *translation != "//"
                            })
                });
        if !lines_changed {
            return false;
        }
        self.track_key = track_key;
        self.lines = player
            .lines
            .iter()
            .map(|line| PreparedLine::from(line))
            .collect();
        self.has_translation = self.lines.iter().any(|line| line.translation.is_some());
        true
    }

    fn lyric_position_ms(&self, now: Instant, cx: &App) -> u64 {
        let snapshot = &self.player.read(cx).snapshot;
        let elapsed_ms = if snapshot.playing {
            now.saturating_duration_since(self.sampled_at)
                .as_millis()
                .min(400) as u64
        } else {
            0
        };
        crate::lyrics::karaoke_position_ms(
            crate::lyrics::extrapolate_position_ms(
                snapshot.position_ms,
                snapshot.playing,
                elapsed_ms,
            )
            .saturating_add_signed(self.style.offset_ms),
            self.style.karaoke,
        )
    }

    fn current_line_index(&self, now: Instant, cx: &App) -> Option<usize> {
        let line_count = self.lines.len();
        (line_count > 0).then(|| {
            self.lines
                .partition_point(|line| line.time_ms <= self.lyric_position_ms(now, cx))
                .saturating_sub(1)
                .min(line_count - 1)
        })
    }

    fn apply_player_interaction(&mut self, cx: &App) {
        let playing = self.player.read(cx).snapshot.playing;
        let interactive = !self.style.locked && !(self.style.hide_when_paused && !playing);
        if self.native_interactive == interactive {
            return;
        }
        self.native_interactive = interactive;
        if let Err(error) = set_native_style(self.native_handle, &self.style, !playing) {
            eprintln!("更新桌面歌词鼠标行为失败：{error}");
        }
    }

    fn schedule_bounds_save(&mut self, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        self.pending_bounds = Some(bounds);
        let owner = self.owner.clone();
        self.bounds_save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let Ok(bounds) = this.update(cx, |view, _| view.pending_bounds.take()) else {
                return;
            };
            let Some(bounds) = bounds else { return };
            let Some(desktop) = owner.upgrade() else {
                return;
            };
            let main_window = desktop.read_with(cx, |desktop, _| desktop.main_window());
            let Some(window) = main_window.downcast::<Desktop>() else {
                return;
            };
            let _ = window.update(cx, |desktop, window, cx| {
                desktop.persist_overlay_bounds(bounds, window, cx);
            });
        }));
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        let owner = self.owner.clone();
        cx.defer(move |cx| {
            if let Some(desktop) = owner.upgrade() {
                if let Some(window) = desktop.read(cx).main_window().downcast::<Desktop>() {
                    let _ = window.update(cx, |desktop, window, cx| {
                        desktop.set_lyrics_enabled(false, window, cx);
                    });
                }
            }
        });
    }

    fn drawing(&self, now: Instant, cx: &App) -> Drawing {
        let player = self.player.read(cx);
        let snapshot = &player.snapshot;
        let lyric_position_ms = self.lyric_position_ms(now, cx);
        let line_count = self.lines.len();
        let current_ix = if line_count == 0 {
            0
        } else {
            self.lines
                .partition_point(|line| line.time_ms <= lyric_position_ms)
                .saturating_sub(1)
                .min(line_count - 1)
        };
        let next_time = self
            .lines
            .get(current_ix.saturating_add(1))
            .map(|line| line.time_ms)
            .unwrap_or_else(|| self.lines.get(current_ix).map_or(0, |line| line.time_ms));
        let current_time = self.lines.get(current_ix).map_or(0, |line| line.time_ms);
        let line_progress =
            crate::lyrics::lyric_line_progress(lyric_position_ms, current_time, next_time);
        let animation_enabled =
            !matches!(self.style.animation, crate::lyrics::LyricsAnimation::Off)
                && !cx.reduce_motion();
        let displayed_ix = self.line_transition.position_at(now, animation_enabled);
        let visible_range = crate::lyrics::visible_lyric_range(displayed_ix, line_count);
        let rows = std::array::from_fn(|slot| {
            let (first_ix, last_ix) = visible_range?;
            let ix = first_ix + slot;
            if ix > last_ix {
                return None;
            }
            let line = self.lines.get(ix)?;
            let emphasis = crate::lyrics::line_emphasis(ix, displayed_ix);
            Some(DrawLine {
                text: line.text.clone(),
                translation: line.translation.clone(),
                position_offset: ix as f32 - displayed_ix,
                emphasis,
                current: ix == current_ix,
                karaoke_progress: if ix == current_ix { line_progress } else { 0.0 },
            })
        });
        let empty_message = if line_count > 0 {
            None
        } else if let Some(error) = player.lyrics_error.as_ref() {
            Some(error.clone().into())
        } else if player.lyrics_loading {
            Some("正在加载歌词…".into())
        } else if snapshot.current.is_some() {
            Some("这首歌没有找到歌词".into())
        } else {
            Some("未在播放".into())
        };
        Drawing {
            rows,
            empty_message,
            font_family: self.font_family.clone(),
            font_size: px(self.style.font_size * DESKTOP_LYRIC_FONT_SCALE),
            font_weight: FontWeight(self.style.font_weight),
            text_color: self.style.text_color,
            text_alpha: self.style.text_alpha * self.style.opacity,
            highlight_color: self.style.highlight_color,
            highlight_alpha: self.style.highlight_alpha * self.style.opacity,
            stroke_color: self.style.stroke_color,
            stroke_alpha: self.style.stroke_alpha * self.style.opacity,
            stroke_width: px(self.style.stroke_width * DESKTOP_LYRIC_FONT_SCALE),
            background_color: (self.style.background_opacity * self.style.opacity > 0.0).then(
                || {
                    color(
                        self.style.background_color,
                        self.style.background_opacity * self.style.opacity,
                    )
                },
            ),
            alignment: self.style.alignment,
            show_translation: self.style.show_translation,
            karaoke: self.style.karaoke,
            single_line: self.style.single_line,
            hidden: self.style.hide_when_paused && !snapshot.playing,
            has_translation: self.has_translation,
        }
    }
}

impl Render for OverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let reduce_motion = cx.reduce_motion();
        let playing = self.player.read(cx).snapshot.playing;
        let karaoke_animating = self.style.karaoke && playing;
        let line_animating = !reduce_motion
            && !matches!(self.style.animation, crate::lyrics::LyricsAnimation::Off)
            && self.line_transition.is_animating(now);
        if (karaoke_animating && !reduce_motion) || line_animating {
            window.request_animation_frame();
        }
        let drawing = self.drawing(now, cx);
        let close = (!self.style.locked).then(|| {
            IconButton::new("lyrics-close", IconName::X)
                .size(ControlSize::Sm)
                .tooltip("关闭桌面歌词")
                .on_click(cx.listener(|this, _, _, cx| this.close(cx)))
        });
        let background_color = if drawing.hidden {
            None
        } else {
            drawing.background_color
        };
        let can_manipulate = overlay_can_be_manipulated(self.style.locked, drawing.hidden);
        let mut surface = div()
            .id("desktop-lyrics-overlay")
            .relative()
            .size_full()
            .when_some(background_color, |surface, color| surface.bg(color))
            .when(can_manipulate, |surface| {
                surface.window_control_area(WindowControlArea::Drag)
            })
            // 画布没有固有尺寸，必须填满歌词窗口才能按真实高度计算行距。
            .child(
                canvas(
                    |bounds, _, _| bounds,
                    move |bounds, _, window, cx| {
                        paint_drawing(bounds, drawing, window, cx);
                    },
                )
                .size_full(),
            );
        if let Some(close) = close {
            surface = surface.child(div().absolute().top_2().right_2().child(close));
        }
        if can_manipulate {
            surface = add_resize_handles(surface);
        }
        surface
    }
}

fn overlay_can_be_manipulated(locked: bool, hidden: bool) -> bool {
    overlay_window_can_be_manipulated(locked) && !hidden
}

fn overlay_window_can_be_manipulated(locked: bool) -> bool {
    !locked
}

#[derive(Clone, Copy)]
struct LineTransition {
    target_index: Option<usize>,
    from_position: f32,
    to_position: f32,
    started_at: Instant,
}

impl LineTransition {
    fn new(target_index: Option<usize>, now: Instant) -> Self {
        let position = target_index.unwrap_or_default() as f32;
        Self {
            target_index,
            from_position: position,
            to_position: position,
            started_at: now,
        }
    }

    fn reset(&mut self, target_index: Option<usize>, now: Instant) {
        *self = Self::new(target_index, now);
    }

    fn set_target(&mut self, target_index: Option<usize>, now: Instant, animate: bool) {
        if target_index == self.target_index {
            return;
        }

        let target_position = target_index.unwrap_or_default() as f32;
        let current_position = self.position_at(now, true);
        let should_animate = animate && self.target_index.is_some();
        self.target_index = target_index;
        self.from_position = if should_animate {
            current_position
        } else {
            target_position
        };
        self.to_position = target_position;
        self.started_at = now;
    }

    fn position_at(&self, now: Instant, animate: bool) -> f32 {
        if !animate || !self.is_animating(now) {
            return self.to_position;
        }

        let progress = now.saturating_duration_since(self.started_at).as_secs_f32()
            / DESKTOP_LYRIC_LINE_TRANSITION.as_secs_f32();
        let eased = crate::lyrics::ease_in_out(progress);
        self.from_position + (self.to_position - self.from_position) * eased
    }

    fn is_animating(&self, now: Instant) -> bool {
        self.from_position != self.to_position
            && now.saturating_duration_since(self.started_at) < DESKTOP_LYRIC_LINE_TRANSITION
    }
}

#[derive(Clone)]
struct PreparedLine {
    time_ms: u64,
    text: SharedString,
    translation: Option<SharedString>,
}

impl From<&LyricLine> for PreparedLine {
    fn from(line: &LyricLine) -> Self {
        Self {
            time_ms: line.time_ms,
            text: line
                .text
                .lines()
                .next()
                .filter(|text| !text.is_empty())
                .unwrap_or("♪")
                .to_owned()
                .into(),
            translation: line
                .translation
                .as_deref()
                .filter(|translation| !translation.trim().is_empty() && *translation != "//")
                .map(|translation| translation.to_owned().into()),
        }
    }
}

#[derive(Clone)]
struct DrawLine {
    text: SharedString,
    translation: Option<SharedString>,
    position_offset: f32,
    emphasis: f32,
    current: bool,
    karaoke_progress: f32,
}

struct Drawing {
    rows: [Option<DrawLine>; crate::lyrics::DESKTOP_LYRIC_RENDER_ROWS],
    empty_message: Option<SharedString>,
    font_family: SharedString,
    font_size: Pixels,
    font_weight: FontWeight,
    text_color: u32,
    text_alpha: f32,
    highlight_color: u32,
    highlight_alpha: f32,
    stroke_color: u32,
    stroke_alpha: f32,
    stroke_width: Pixels,
    background_color: Option<Hsla>,
    alignment: crate::lyrics::LyricsAlignment,
    show_translation: bool,
    karaoke: bool,
    single_line: bool,
    hidden: bool,
    has_translation: bool,
}

fn paint_drawing(bounds: Bounds<Pixels>, drawing: Drawing, window: &mut Window, cx: &mut App) {
    if drawing.hidden {
        return;
    }
    if !drawing.rows.iter().any(Option::is_some) {
        if let Some(message) = drawing.empty_message.clone() {
            paint_text(
                message,
                bounds,
                point(
                    bounds.origin.x,
                    bounds.origin.y + bounds.size.height / 2.0 - px(14.0),
                ),
                px(20.0),
                &drawing,
                drawing.text_color,
                drawing.text_alpha,
                0.0,
                window,
                cx,
            );
        }
        return;
    }
    let font_size = fit_overlay_font_size(
        drawing.font_size,
        drawing.stroke_width,
        bounds.size.height,
        drawing.show_translation && drawing.has_translation,
    );
    let translation_size = overlay_translation_font_size(font_size);
    let main_line_height = font_size * 1.32;
    let content_row_height = main_line_height
        + if drawing.show_translation && drawing.has_translation {
            translation_size * 1.32 + px(2.0)
        } else {
            Pixels::ZERO
        };
    let row_height = content_row_height + drawing.stroke_width * 2.0;
    let natural_spacing = font_size * 1.86
        + if drawing.show_translation && drawing.has_translation {
            font_size * 0.8
        } else {
            Pixels::ZERO
        };
    let spacing = if drawing.single_line {
        natural_spacing
    } else {
        let outer_height = row_height;
        // During the line transition, the retained edge row can sit 2.5 lines from center.
        let available = ((bounds.size.height - outer_height).max(px(1.0)) / 5.0).max(px(1.0));
        natural_spacing.min(available)
    };
    for row in &drawing.rows {
        let Some(row) = row else { continue };
        if drawing.single_line && !row.current {
            continue;
        }
        let relative = if drawing.single_line {
            0.0
        } else {
            row.position_offset
        };
        let center_y = bounds.origin.y + bounds.size.height / 2.0 + spacing * relative;
        let row_height = row_height.max(main_line_height + drawing.stroke_width * 2.0);
        let top = center_y - row_height / 2.0;
        let text_alpha = drawing.text_alpha * row.emphasis;
        let current_color = if row.current && !drawing.karaoke {
            drawing.highlight_color
        } else {
            drawing.text_color
        };
        let current_alpha = if row.current && !drawing.karaoke {
            drawing.highlight_alpha
        } else {
            text_alpha
        };
        let karaoke = drawing.karaoke && row.current && !row.text.is_empty();
        let stroke_inset = drawing.stroke_width;
        let row_has_translation = drawing.show_translation && row.translation.is_some();
        let text_top = if row_has_translation {
            top + stroke_inset
        } else {
            top + stroke_inset + (row_height - stroke_inset * 2.0 - main_line_height) / 2.0
        };
        paint_text(
            row.text.clone(),
            bounds,
            point(bounds.origin.x, text_top),
            font_size,
            &drawing,
            current_color,
            current_alpha,
            if karaoke { row.karaoke_progress } else { 0.0 },
            window,
            cx,
        );
        if drawing.show_translation {
            if let Some(translation) = row.translation.as_ref() {
                let translation_alpha = text_alpha * if row.current { 0.86 } else { 0.68 };
                paint_text(
                    translation.clone(),
                    bounds,
                    point(bounds.origin.x, text_top + main_line_height + px(2.0)),
                    translation_size,
                    &drawing,
                    drawing.text_color,
                    translation_alpha,
                    0.0,
                    window,
                    cx,
                );
            }
        }
    }
}

fn fit_overlay_font_size(
    font_size: Pixels,
    stroke_width: Pixels,
    available_height: Pixels,
    has_translation: bool,
) -> Pixels {
    let translation_gap = if has_translation {
        px(2.0)
    } else {
        Pixels::ZERO
    };
    let vertical_inset = stroke_width * 2.0 + px(4.0);
    let text_height = (available_height - vertical_inset).max(px(8.0));
    let max_font_size = if has_translation {
        let translation_scale = crate::lyrics::DESKTOP_LYRIC_TRANSLATION_SCALE;
        let scaled_font_size = (text_height - translation_gap) / (1.32 * (1.0 + translation_scale));
        if scaled_font_size * translation_scale
            >= px(crate::lyrics::DESKTOP_LYRIC_TRANSLATION_MIN_FONT_SIZE)
        {
            scaled_font_size
        } else {
            ((text_height
                - translation_gap
                - px(crate::lyrics::DESKTOP_LYRIC_TRANSLATION_MIN_FONT_SIZE) * 1.32)
                / 1.32)
                .max(px(8.0))
        }
    } else {
        text_height / 1.32
    };
    font_size.min(max_font_size)
}

fn overlay_translation_font_size(font_size: Pixels) -> Pixels {
    (font_size * crate::lyrics::DESKTOP_LYRIC_TRANSLATION_SCALE)
        .max(px(crate::lyrics::DESKTOP_LYRIC_TRANSLATION_MIN_FONT_SIZE))
}

fn paint_text(
    text: SharedString,
    bounds: Bounds<Pixels>,
    origin: Point<Pixels>,
    font_size: Pixels,
    drawing: &Drawing,
    foreground: u32,
    alpha: f32,
    karaoke_progress: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let text_len = text.len();
    if text_len == 0 {
        return;
    }
    let font = Font {
        weight: drawing.font_weight,
        ..font(drawing.font_family.clone())
    };
    let make_run = |color: Hsla| TextRun {
        len: text_len,
        font: font.clone(),
        color: color.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let text_color = color(foreground, alpha);
    let highlight_color = color(drawing.highlight_color, drawing.highlight_alpha);
    let horizontal_inset = drawing.stroke_width + px(2.0);
    let text_bounds = Bounds {
        origin: point(bounds.origin.x + horizontal_inset, bounds.origin.y),
        size: size(
            (bounds.size.width - horizontal_inset * 2.0).max(px(8.0)),
            bounds.size.height,
        ),
    };
    let text_origin = point(origin.x + horizontal_inset, origin.y);
    let available_width = text_bounds.size.width;
    let foreground_runs = [make_run(text_color)];
    let mut effective_font_size = font_size;
    let mut shaped =
        window
            .text_system()
            .shape_line(text.clone(), effective_font_size, &foreground_runs, None);
    if shaped.width() > available_width {
        effective_font_size = effective_font_size * (available_width / shaped.width()) * 0.96;
        shaped = window
            .text_system()
            .shape_line(text, effective_font_size, &foreground_runs, None);
    }
    let align = match drawing.alignment {
        crate::lyrics::LyricsAlignment::Left => TextAlign::Left,
        crate::lyrics::LyricsAlignment::Center => TextAlign::Center,
        crate::lyrics::LyricsAlignment::Right => TextAlign::Right,
    };
    if drawing.stroke_width > px(0.0) {
        let stroke_color = color(
            drawing.stroke_color,
            drawing.stroke_alpha * drawing.text_alpha,
        );
        let stroke_runs = [make_run(stroke_color)];
        let stroke = window.text_system().shape_line(
            shaped.text.clone(),
            effective_font_size,
            &stroke_runs,
            None,
        );
        let width = drawing.stroke_width;
        for (dx, dy) in [
            (-1.0, -1.0),
            (0.0, -1.0),
            (1.0, -1.0),
            (-1.0, 0.0),
            (1.0, 0.0),
            (-1.0, 1.0),
            (0.0, 1.0),
            (1.0, 1.0),
        ] {
            let _ = stroke.paint(
                point(text_origin.x + width * dx, text_origin.y + width * dy),
                effective_font_size * 1.32,
                align,
                Some(text_bounds.size.width),
                window,
                cx,
            );
        }
    }
    let _ = shaped.paint(
        text_origin,
        effective_font_size * 1.32,
        align,
        Some(text_bounds.size.width),
        window,
        cx,
    );

    let reveal_bounds =
        super::karaoke_reveal_bounds(text_bounds, shaped.width(), align, karaoke_progress);
    if reveal_bounds.size.width > px(0.0) {
        let highlight_runs = [make_run(highlight_color)];
        let highlighted = window.text_system().shape_line(
            shaped.text.clone(),
            effective_font_size,
            &highlight_runs,
            None,
        );
        let _ = window.with_content_mask(
            Some(ContentMask {
                bounds: reveal_bounds,
            }),
            |window| {
                highlighted.paint(
                    text_origin,
                    effective_font_size * 1.32,
                    align,
                    Some(text_bounds.size.width),
                    window,
                    cx,
                )
            },
        );
    }
}

fn color(rgb: u32, alpha: f32) -> Hsla {
    let alpha = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    rgba(((rgb & 0x00ff_ffff) << 8) | alpha).into()
}

fn add_resize_handles(surface: Stateful<Div>) -> Stateful<Div> {
    surface
        .child(
            resize_handle("resize-top", ResizeEdge::Top)
                .top_0()
                .left_0()
                .right_0()
                .h(px(6.0)),
        )
        .child(
            resize_handle("resize-right", ResizeEdge::Right)
                .top_0()
                .right_0()
                .bottom_0()
                .w(px(6.0)),
        )
        .child(
            resize_handle("resize-bottom", ResizeEdge::Bottom)
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(6.0)),
        )
        .child(
            resize_handle("resize-left", ResizeEdge::Left)
                .top_0()
                .left_0()
                .bottom_0()
                .w(px(6.0)),
        )
}

fn resize_handle(id: &'static str, edge: ResizeEdge) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .on_mouse_down(MouseButton::Left, move |_, window, _| {
            window.start_window_resize(edge);
        })
}

fn native_handle(window: &Window) -> Result<isize, String> {
    #[cfg(windows)]
    {
        use raw_window_handle::RawWindowHandle;
        return match HasWindowHandle::window_handle(window)
            .map_err(|error| error.to_string())?
            .as_raw()
        {
            RawWindowHandle::Win32(handle) => Ok(handle.hwnd.get() as isize),
            _ => Err("桌面歌词窗口不是 Win32 原生窗口".to_owned()),
        };
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        Ok(0)
    }
}

#[cfg(windows)]
fn set_native_style(hwnd: isize, style: &LyricsStyle, paused: bool) -> Result<(), String> {
    use windows_sys::Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DwmSetWindowAttribute},
        UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GWL_STYLE, HWND_NOTOPMOST, HWND_TOPMOST, LWA_ALPHA, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetLayeredWindowAttributes, SetWindowLongPtrW,
            SetWindowPos, WS_BORDER, WS_CAPTION, WS_DLGFRAME, WS_EX_LAYERED, WS_EX_NOACTIVATE,
            WS_EX_TRANSPARENT,
        },
    };

    let hwnd = hwnd as HWND;
    unsafe {
        let mut window_style =
            windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWL_STYLE);
        window_style &= !((WS_BORDER | WS_DLGFRAME | WS_CAPTION) as isize);
        SetWindowLongPtrW(hwnd, GWL_STYLE, window_style);

        // Windows 11 draws a DWM frame around otherwise borderless top-level windows.
        // Hide that native frame while leaving custom resize handles and WS_THICKFRAME intact.
        let border_color = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            (&border_color as *const u32).cast(),
            std::mem::size_of_val(&border_color) as u32,
        );

        let mut ex_style =
            windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        ex_style |= WS_EX_LAYERED as isize;
        if style.locked || (style.hide_when_paused && paused) {
            ex_style |= (WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) as isize;
        } else {
            ex_style &= !((WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) as isize);
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style);
        if SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let insert_after = if style.always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        if SetWindowPos(
            hwnd,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        ) == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn set_native_style(_hwnd: isize, _style: &LyricsStyle, _paused: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        DESKTOP_LYRIC_FONT_SCALE, LineTransition, fit_overlay_font_size,
        overlay_can_be_manipulated, overlay_translation_font_size,
        overlay_window_can_be_manipulated,
    };
    use gpui::px;
    use std::time::{Duration, Instant};

    #[test]
    fn locked_overlay_cannot_be_dragged_or_resized() {
        assert!(!overlay_can_be_manipulated(true, false));
        assert!(!overlay_can_be_manipulated(true, true));
        assert!(!overlay_window_can_be_manipulated(true));
        assert!(!overlay_can_be_manipulated(false, true));
        assert!(overlay_can_be_manipulated(false, false));
        assert!(overlay_window_can_be_manipulated(false));
    }

    #[test]
    fn desktop_lyric_position_stays_still_until_the_current_line_changes() {
        let start = Instant::now();
        let mut transition = LineTransition::new(Some(4), start);

        transition.set_target(Some(4), start + Duration::from_secs(2), true);

        assert_eq!(
            transition.position_at(start + Duration::from_secs(4), true),
            4.0
        );
        assert!(!transition.is_animating(start + Duration::from_secs(4)));
    }

    #[test]
    fn desktop_lyric_position_eases_only_when_the_current_line_changes() {
        let start = Instant::now();
        let mut transition = LineTransition::new(Some(4), start);
        transition.set_target(Some(5), start + Duration::from_secs(1), true);

        assert_eq!(
            transition.position_at(start + Duration::from_secs(1), true),
            4.0
        );
        assert!(
            (transition.position_at(start + Duration::from_millis(1_210), true) - 4.5).abs()
                < 0.001
        );
        assert_eq!(
            transition.position_at(start + Duration::from_millis(1_420), true),
            5.0
        );
        assert!(!transition.is_animating(start + Duration::from_millis(1_420)));
    }

    #[test]
    fn desktop_lyric_line_transition_can_be_disabled_or_reset() {
        let start = Instant::now();
        let mut transition = LineTransition::new(Some(4), start);
        transition.set_target(Some(5), start + Duration::from_secs(1), false);

        assert_eq!(
            transition.position_at(start + Duration::from_secs(1), true),
            5.0
        );
        assert!(!transition.is_animating(start + Duration::from_secs(1)));

        transition.set_target(Some(6), start + Duration::from_secs(2), true);
        transition.reset(Some(2), start + Duration::from_millis(2_100));

        assert_eq!(
            transition.position_at(start + Duration::from_millis(2_100), true),
            2.0
        );
        assert!(!transition.is_animating(start + Duration::from_millis(2_100)));
    }

    #[test]
    fn overlay_font_size_shrinks_for_translated_rows_in_short_windows() {
        let font_size = fit_overlay_font_size(px(28.0), px(1.0), px(48.0), true);
        let translation_size = overlay_translation_font_size(font_size);
        let required_height = font_size * 1.32 + translation_size * 1.32 + px(2.0) + px(6.0);

        assert!(font_size < px(28.0));
        assert!(font_size > px(8.0));
        assert!(required_height <= px(48.0));
    }

    #[test]
    fn overlay_translation_uses_the_configured_ratio_and_minimum_size() {
        assert_eq!(overlay_translation_font_size(px(30.0)), px(30.0 * 0.45));
        assert_eq!(overlay_translation_font_size(px(18.0)), px(12.0));
    }

    #[test]
    fn overlay_font_size_keeps_preference_in_large_windows() {
        let font_size = fit_overlay_font_size(px(23.8), px(1.0), px(420.0), true);

        assert_eq!(font_size, px(23.8));
    }

    #[test]
    fn overlay_font_size_matches_lx_music_default() {
        assert_eq!(px(20.0 * DESKTOP_LYRIC_FONT_SCALE), px(20.0));
    }
}
