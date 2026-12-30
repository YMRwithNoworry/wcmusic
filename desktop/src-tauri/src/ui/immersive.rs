//! Native horizontal player. Layout reference: AMLL react-full horizontal layout
//! and core lyric-player (9db9236). All drawing and input stay in GPUI.
use super::*;

pub(super) fn glass(cx: &App) -> ButtonStyle {
    ButtonStyle::new(cx)
        .color(transparent_black())
        .foreground(white())
        .hover(rgba(0xffffff20).into())
        .active(rgba(0xffffff38).into())
}

struct Layout {
    cover: f32,
    left: f32,
    width: f32,
    height: f32,
    font: f32,
}

impl Layout {
    fn new(w: f32, h: f32) -> Self {
        let left = w * 0.45;
        let gutter = if w > 1600. && h > 1000. { 0.15 } else { 0.08 };
        Self {
            cover: (w * 0.38)
                .min(h * if h > 1000. { 0.5 } else { 0.45 })
                .min((h - 280.).max(120.)),
            left,
            width: (w - left) * (1. - gutter),
            height: (h * 0.88).min(h - 84.).max(1.),
            font: (h * 0.05)
                .max(w * 0.025)
                .clamp(24., w.max(880.) * 0.04)
                .min(h * 0.065),
        }
    }
    fn volume_width(&self) -> f32 {
        // 五个 24px 按钮和五处间距，音量条使用剩余宽度。
        (self.cover - 5. * (24. + CONTROL_GAP)).clamp(96., 168.)
    }

    fn window(window: &Window) -> Self {
        let size = window.viewport_size();
        Self::new(size.width.as_f32(), size.height.as_f32())
    }
}

pub(super) const CONTROL_GAP: f32 = 6.;

pub(super) fn volume_width(window: &Window) -> f32 {
    Layout::window(window).volume_width()
}

impl Desktop {
    pub(super) fn render_immersive(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let layout = Layout::window(window);
        let controls = self.render_player_bar(window, cx);
        let player = self.player.read(cx);
        let snapshot = &player.snapshot;
        let current = snapshot.current.as_ref();
        let title = current
            .map_or("播放列表为空", |t| t.title.as_str())
            .to_owned();
        let subtitle = snapshot
            .error
            .clone()
            .or_else(|| snapshot.loading.then(|| "正在加载…".to_string()))
            .or_else(|| {
                current.map(|t| {
                    if t.album.is_empty() {
                        t.artist.clone()
                    } else {
                        format!("{} · {}", t.artist, t.album)
                    }
                })
            })
            .unwrap_or_default();
        let compact = layout.height < 620.;
        let cover = div()
            .size(px(layout.cover))
            .flex_shrink_0()
            .rounded(px(layout.cover * 0.045))
            .shadow_xl()
            .overflow_hidden()
            .bg(rgba(0xffffff18))
            .flex()
            .items_center()
            .justify_center()
            .when_some(player.artwork.as_ref(), |v, path| {
                v.child(
                    img(path.as_ref().clone())
                        .size_full()
                        .rounded(px(layout.cover * 0.045))
                        .object_fit(ObjectFit::Cover),
                )
            })
            .when(player.artwork.is_none(), |v| {
                v.text_size(px(layout.cover * 0.24))
                    .text_color(white().opacity(0.65))
                    .child("♫")
            });
        let info = v_flex()
            .w(px(layout.cover))
            .items_start()
            .gap_1()
            .child(
                div()
                    .w_full()
                    .truncate()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px((layout.cover * 0.053).clamp(17., 30.)))
                    .child(title),
            )
            .child(
                div()
                    .w_full()
                    .truncate()
                    .text_color(white().opacity(0.7))
                    .text_size(px((layout.cover * 0.042).clamp(14., 24.)))
                    .child(subtitle),
            );
        let panel = v_flex()
            .w(px(layout.left))
            .h_full()
            .justify_center()
            .items_center()
            .gap(px(if compact { 10. } else { 20. }))
            .child(cover)
            .child(info)
            .child(div().w(px(layout.cover)).child(controls));
        let lyrics = v_flex()
            .w(px(layout.width))
            .h(px(layout.height))
            .min_h_0()
            .overflow_hidden()
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if event.button == MouseButton::Left {
                    this.begin_lyrics_scroll_interaction(cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.finish_lyrics_scroll_interaction(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.finish_lyrics_scroll_interaction(cx)),
            )
            .on_scroll(cx.listener(|this, _, _, cx| {
                this.now_playing_lyrics_scroll_target_y = None;
                this.handle_lyrics_scroll(cx);
            }))
            .when(player.lines.is_empty(), |v| {
                v.items_center()
                    .justify_center()
                    .gap_3()
                    .text_size(px(20.))
                    .text_color(white().opacity(0.7))
                    .child(player.lyrics_error.as_ref().map_or_else(
                        || {
                            if player.lyrics_loading {
                                "正在加载歌词…".to_owned()
                            } else {
                                "暂无歌词".to_owned()
                            }
                        },
                        |e| format!("歌词加载失败：{e}"),
                    ))
                    .when(player.lyrics_error.is_some(), |v| {
                        v.child(
                            Button::new("retry-lyrics")
                                .custom(glass(cx))
                                .label("重新加载")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let proxy = this.settings.use_network_proxy;
                                    this.player.update(cx, |p, cx| p.load_lyrics(proxy, cx));
                                })),
                        )
                    })
            })
            .when(!player.lines.is_empty(), |v| v.child(self.stage.clone()));
        div()
            .id("player-root")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .font_family(theme::FONT)
            .bg(rgb(0x222332))
            .text_color(white())
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !this.mixer_open {
                    this.return_from_now_playing(cx);
                }
            }))
            .when(self.settings.flow_enabled, |v| v.child(self.fluid.clone()))
            .child(self.mouse_scroll_controller(cx))
            .child(
                h_flex()
                    .size_full()
                    .items_center()
                    .child(panel)
                    .child(lyrics),
            )
            .child(
                h_flex()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(42.))
                    .pl_3()
                    .child(
                        Button::new("now-playing-back")
                            .large()
                            .custom(glass(cx))
                            .icon(IconName::ChevronDown)
                            .tooltip("返回（Esc）")
                            .on_click(
                                cx.listener(|this, _, _, cx| this.return_from_now_playing(cx)),
                            ),
                    )
                    .child(drag_region("player-drag", window, cx).flex_1().h_full())
                    .child(
                        WindowControls::new("player-window-controls")
                            .on_close(self.platform.close_main_handler()),
                    ),
            )
            .when(self.mixer_open, |v| v.child(self.mixer_dialog(cx)))
    }
}

struct Segment {
    text: SharedString,
    start_px: f32,
    translation: bool,
}

struct Row {
    top: f32,
    height: f32,
    segments: Vec<Segment>,
    width: f32,
    word_ends: Vec<f32>,
}

impl Row {
    // 换行后的各段共用同一条以像素计的时间轴，译文不占用演唱时间。
    fn reveal(&self, line: &LyricLine, now: u64, next: u64) -> f32 {
        if line.words.is_empty() {
            return self.width * crate::lyrics::lyric_line_progress(now, line.time_ms, next);
        }
        let mut left = 0.;
        let mut covered = 0.;
        for (word, &right) in line.words.iter().zip(&self.word_ends) {
            if now < word.start {
                break;
            }
            covered +=
                (right - left) * crate::lyrics::lyric_line_progress(now, word.start, word.end);
            left = right;
        }
        covered
    }
}

fn shape(window: &Window, text: SharedString, font_size: f32, color: Hsla) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: Font {
            weight: FontWeight::BOLD,
            ..font(theme::FONT)
        },
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text, px(font_size), &[run], None)
}

fn wrap(text: &str, width: f32, mut x: impl FnMut(usize) -> f32) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let (mut start, mut space) = (0, 0);
    for (i, ch) in text.char_indices() {
        let end = i + ch.len_utf8();
        if i > start && x(end) - x(start) > width {
            let split = if space > start && ch.is_ascii_alphanumeric() && text[start..i].is_ascii()
            {
                space
            } else {
                i
            };
            ranges.push(start..split);
            start = split;
        }
        if ch.is_whitespace() {
            space = end;
        }
    }
    if start < text.len() {
        ranges.push(start..text.len());
    }
    ranges
}

fn measure(lines: &[LyricLine], layout: &Layout, translate: bool, window: &Window) -> Vec<Row> {
    let mut top = 0.;
    let em = layout.font;
    lines
        .iter()
        .map(|line| {
            let mut segments = Vec::new();
            let mut height = 0.8 * em;
            let mut width = 0.;
            let mut word_ends = Vec::with_capacity(line.words.len());
            let mut words = line
                .words
                .iter()
                .scan(0usize, |index, w| {
                    *index = index.saturating_add(w.length);
                    Some(*index)
                })
                .peekable();
            let translation = line.translation.as_deref().filter(|_| translate);
            for (text, secondary) in [
                (line.text.as_str(), false),
                (translation.unwrap_or(""), true),
            ] {
                if text.is_empty() {
                    continue;
                }
                let size = if secondary { em * 0.52 } else { em };
                let shaped = shape(window, text.to_owned().into(), size, white());
                let mut start = 0;
                for range in wrap(text, layout.width - 2. * em, |i| {
                    shaped.x_for_index(i).as_f32()
                }) {
                    let part = &text[range];
                    let label: SharedString = part.trim_end().to_owned().into();
                    segments.push(Segment {
                        text: label.clone(),
                        start_px: width,
                        translation: secondary,
                    });
                    if !secondary {
                        let measured = shape(window, label, size, white());
                        let end = start + part.chars().count();
                        while let Some(boundary) = words.next_if(|&n| n <= end) {
                            let n = boundary - start;
                            let byte = measured
                                .text
                                .char_indices()
                                .nth(n)
                                .map_or(measured.text.len(), |(i, _)| i);
                            word_ends.push(width + measured.x_for_index(byte).as_f32());
                        }
                        width += measured.width().as_f32();
                        start = end;
                    }
                    height += size * 1.32;
                }
            }
            word_ends.resize(line.words.len(), width);
            let row = Row {
                width,
                word_ends,
                top,
                height,
                segments,
            };
            top += height;
            row
        })
        .collect()
}

#[derive(Default)]
struct Motion {
    from: f32,
    target: f32,
    started: Option<Instant>,
    rate: f32,
}

impl Motion {
    fn sample(&self, now: Instant, delay: f32) -> f32 {
        let Some(start) = self.started else {
            return self.target;
        };
        let t = (now.saturating_duration_since(start).as_secs_f32() - delay).max(0.) * self.rate;
        self.target + (self.from - self.target) * (1. + t) * (-t).exp()
    }
    fn update(&mut self, target: f32, now: Instant, rate: f32, snap: bool) {
        if snap {
            self.target = target;
            self.started = None;
        } else if (target - self.target).abs() > 0.1 {
            self.from = self.sample(now, 0.);
            self.target = target;
            self.rate = rate;
            self.started = Some(now);
        }
    }
}

pub(super) struct Stage {
    owner: WeakEntity<Desktop>,
    key: Option<(u64, f32, f32, bool)>,
    rows: Vec<Row>,
    motion: Motion,
}
impl Stage {
    pub(super) fn new(owner: WeakEntity<Desktop>) -> Self {
        Self {
            owner,
            key: None,
            rows: Vec::new(),
            motion: Motion::default(),
        }
    }
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(owner) = self.owner.upgrade() else {
            return div();
        };
        let desktop = owner.read(cx);
        let player = desktop.player.read(cx);
        let settings = &desktop.settings;
        let style = &settings.lyrics;
        let layout = Layout::window(window);
        let key = (
            player.lyrics_request_id,
            layout.width,
            layout.font,
            style.show_translation,
        );
        let changed = self.key != Some(key);
        if changed {
            self.rows = measure(&player.lines, &layout, style.show_translation, window);
            self.key = Some(key);
        }
        let Some(last) = self.rows.last() else {
            return div();
        };
        let now = Instant::now();
        let snapshot = &player.snapshot;
        let duration = snapshot.current.as_ref().map_or(0, |t| t.duration_ms);
        let position = desktop.seek_preview.map_or_else(
            || player.lyric_position_ms(now),
            |p| (p * duration as f64 / 100.) as u64,
        );
        let active = current_lyric_index(&player.lines, position, style.offset_ms);
        let focus = active.unwrap_or(0);
        let follow = desktop.now_playing_lyrics_following;
        let scroll = &desktop.now_playing_lyrics_scroll;
        let target = if follow {
            self.rows[focus].top
        } else {
            -desktop
                .now_playing_lyrics_scroll_target_y
                .unwrap_or(scroll.offset().y.as_f32())
        };
        let live = window.is_window_active() && window.is_visible();
        let animate = settings.lyric_motion && !cx.reduce_motion() && live;
        let next = player.lines.get(focus + 1).map_or(duration, |l| l.time_ms);
        let interval = next.saturating_sub(player.lines[focus].time_ms);
        let rate = if follow {
            13. + 2. * (1. - interval.min(800) as f32 / 800.)
        } else {
            28.
        };
        let snap = changed
            || !animate
            || desktop.seek_preview.is_some()
            || (!follow && desktop.now_playing_lyrics_scroll_target_y.is_none())
            || (self.motion.target - target).abs() > layout.height;
        self.motion.update(target, now, rate, snap);
        let offset = self.motion.sample(now, 0.);
        if follow || desktop.now_playing_lyrics_scroll_target_y.is_some() {
            scroll.set_offset(point(px(0.), px(-offset)));
        }
        let karaoke = style.karaoke && settings.lyric_motion && !cx.reduce_motion();
        if (window.is_visible() && karaoke && snapshot.playing)
            || (live && (self.motion.sample(now, 0.12) - target).abs() > 0.1)
        {
            window.request_animation_frame();
        }
        let anchor = layout.height * 0.39;
        let mut content = div()
            .relative()
            .w_full()
            .flex_shrink_0()
            .h(px(last.top + layout.height.max(anchor + last.height)));
        for (i, row) in self.rows.iter().enumerate() {
            let delay = if follow {
                (i.saturating_sub(focus).min(6) as f32) * 0.019
            } else {
                0.
            };
            let top = anchor + row.top - self.motion.sample(now, delay);
            if top + row.height < 0. || top > layout.height {
                continue;
            }
            let line = &player.lines[i];
            let time = line.time_ms;
            let current = active == Some(i);
            let distance = focus.abs_diff(i).min(5) as f32;
            let blur = if settings.lyric_blur && follow && !current {
                distance * 0.55
            } else {
                0.
            };
            let scale = if animate && !current { 0.94 } else { 1. };
            let progress = if current && karaoke {
                Some(row.reveal(line, position.saturating_add_signed(style.offset_ms), next))
            } else {
                None
            };
            let mut block = v_flex().size_full().justify_center();
            let mut y = top + 0.4 * layout.font;
            for part in &row.segments {
                let size = layout.font * if part.translation { 0.52 } else { 1. };
                let center = y + size * 0.66;
                let fade =
                    (center.min(layout.height - center) / (layout.height * 0.1)).clamp(0., 1.);
                let opacity = if current {
                    1.
                } else if follow {
                    0.58
                } else {
                    0.82
                };
                block = block.child(
                    lyric_text(
                        part.text.clone(),
                        size * scale,
                        blur,
                        fade * opacity * if part.translation { 0.72 } else { 1. },
                        progress
                            .filter(|_| !part.translation)
                            .map(|n| n - part.start_px),
                    )
                    .w_full()
                    .h(px(size * 1.32))
                    .flex_shrink_0(),
                );
                y += size * 1.32;
            }
            let weak = self.owner.clone();
            content = content.child(
                Button::new(("lyric", i))
                    .absolute()
                    .left_0()
                    .top(px(top + offset))
                    .w_full()
                    .h(px(row.height))
                    .px(px(layout.font))
                    .rounded(px(14.))
                    .custom(glass(cx))
                    .aria_label(line.text.clone())
                    .child(block)
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |desktop, cx| {
                            let pos =
                                time.saturating_add_signed(-desktop.settings.lyrics.offset_ms);
                            desktop.set_lyrics_following(true, cx);
                            desktop.player.update(cx, |p, cx| p.seek(pos, cx));
                        });
                    }),
            );
        }
        div().size_full().child(
            div()
                .id("lyric-viewport")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(scroll)
                .child(content),
        )
    }
}

fn lyric_text(
    text: SharedString,
    em: f32,
    blur: f32,
    alpha: f32,
    progress: Option<f32>,
) -> impl IntoElement + Styled {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let h = px(em * 1.32);
            let origin = bounds.origin + point(px(0.), (bounds.size.height - h) * 0.5);
            let base = if progress.is_some() { 0.52 } else { 1. };
            let line = shape(
                window,
                text.clone(),
                em,
                white().opacity(alpha * base * if blur > 0. { 0.25 } else { 1. }),
            );
            let paint = |window: &mut Window, cx: &mut App, dx, dy| {
                let _ = line.paint(
                    origin + point(px(dx), px(dy)),
                    h,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            };
            paint(window, cx, 0., 0.);
            if blur > 0. {
                for (x, y) in [(1., 0.), (-1., 0.), (0., 1.), (0., -1.)] {
                    paint(window, cx, x * blur, y * blur);
                }
            }
            let Some(n) = progress.filter(|n| *n > 0.) else {
                return;
            };
            let edge = px(n);
            let feather = if edge >= line.width() {
                px(0.)
            } else {
                px(em * 0.32)
            };
            let mut left = px(0.);
            for step in 0..5 {
                let right = (edge + feather * (step as f32 * 0.25 - 0.5)).max(px(0.));
                if right > left {
                    let mask = Bounds::new(
                        bounds.origin + point(left, px(0.)),
                        size(right - left, bounds.size.height),
                    );
                    window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                        let bright = shape(
                            window,
                            text.clone(),
                            em,
                            white().opacity(alpha * (1. - step as f32 * 0.2)),
                        );
                        let _ = bright.paint(origin, h, TextAlign::Left, None, window, cx);
                    });
                    left = right;
                }
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::{CONTROL_GAP, Layout, Motion, Row, wrap};
    use crate::lyrics::{LyricLine, LyricWord};
    use std::time::{Duration, Instant};

    #[test]
    fn reveal_uses_pixel_distance_and_honors_timed_gaps() {
        let row = Row {
            top: 0.,
            height: 60.,
            segments: vec![],
            width: 100.,
            word_ends: vec![20., 100.],
        };
        let mut line = LyricLine {
            words: vec![],
            time_ms: 0,
            text: "iW".into(),
            translation: None,
        };
        assert_eq!(row.reveal(&line, 500, 1000), 50.);
        line.words = vec![
            LyricWord {
                start: 0,
                end: 300,
                length: 1,
            },
            LyricWord {
                start: 500,
                end: 1000,
                length: 1,
            },
        ];
        assert_eq!(row.reveal(&line, 400, 1000), 20.);
        assert_eq!(row.reveal(&line, 750, 1000), 60.);
        assert_eq!(row.reveal(&line, 1000, 1000), 100.);
    }

    #[test]
    fn horizontal_layout_scales_with_the_window() {
        for (w, h, cover) in [
            (880., 560., 252.),
            (1180., 760., 342.),
            (1920., 1040., 520.),
        ] {
            let l = Layout::new(w, h);
            assert!((l.cover - cover).abs() < 0.1);
            assert!(l.volume_width() + 5. * (24. + CONTROL_GAP) <= l.cover);
            if w >= 1180. {
                assert_eq!(l.volume_width(), 168.);
            }
            assert!(l.cover < l.left && l.left + l.width < w);
            assert!(l.cover + 250. < h && l.width > l.font * 12.);
        }
    }

    #[test]
    fn wrapping_preserves_character_boundaries_and_word_spacing() {
        for (text, width, expected) in [
            ("one two three", 6., vec!["one ", "two ", "three"]),
            ("你好世界", 2., vec!["你好", "世界"]),
            ("abcdefg", 3., vec!["abc", "def", "g"]),
        ] {
            let lines = wrap(text, width, |i| text[..i].chars().count() as f32)
                .into_iter()
                .map(|range| &text[range])
                .collect::<Vec<_>>();
            assert_eq!(lines, expected);
            assert_eq!(lines.concat(), text);
        }
    }

    #[test]
    fn following_rows_lag_then_settle_and_seeks_snap() {
        let mut motion = Motion::default();
        let start = Instant::now();
        motion.update(200., start, 14., false);
        let mid = start + Duration::from_millis(100);
        assert!(motion.sample(mid, 0.) > motion.sample(mid, 0.04));
        assert!((motion.sample(start + Duration::from_secs(1), 0.12) - 200.).abs() < 0.1);
        motion.update(1200., mid, 14., true);
        assert_eq!(motion.sample(mid, 0.12), 1200.);
    }
}
