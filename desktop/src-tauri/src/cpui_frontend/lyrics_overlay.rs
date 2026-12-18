use cpui::{Color, Font, FontWeight, Frame, Rect, Sizing, TextDirection, Ui};

use crate::lyrics::{LyricsAlignment, LyricsStyle};

#[derive(Clone)]
pub(super) struct Line {
    text: String,
    translation: Option<String>,
}

impl Line {
    pub(super) fn new(text: String, translation: Option<String>) -> Self {
        let text = text
            .lines()
            .next()
            .filter(|line| !line.trim().is_empty())
            .unwrap_or("♪")
            .to_owned();
        Self {
            text,
            translation: translation.filter(|line| !line.trim().is_empty() && line != "//"),
        }
    }
}

pub(super) struct FrameState {
    pub(super) style: LyricsStyle,
    pub(super) previous: Option<Line>,
    pub(super) active: Option<Line>,
    pub(super) next: Option<Line>,
    pub(super) outgoing: Option<Line>,
    pub(super) transition: Option<f32>,
    pub(super) progress: f32,
    pub(super) revision: u64,
}

pub(super) fn render(ui: &mut Ui<'_>, state: &FrameState) -> bool {
    ui.set_always_on_top(state.style.always_on_top);
    ui.set_click_through(state.style.locked);
    if !state.style.locked {
        ui.drag_window();
    }

    ui.custom_area(0, Sizing::FILL, Sizing::FILL)
        .revision(state.revision)
        .secondary_clicked()
}

pub(super) fn paint(frame: &mut Frame<'_>, rect: Rect, state: &FrameState) {
    let style = &state.style;
    let background = color(
        style.background_color,
        style.background_opacity * style.opacity,
    );
    if background.a > 0.0 {
        frame.rect(rect, background);
    }

    let font_size = style.font_size;
    let row_height = font_size * 1.45;
    let center_y = rect.y + rect.h * 0.5;
    let foreground = color(style.text_color, style.text_alpha * style.opacity);
    let stroke = color(style.stroke_color, style.stroke_alpha * style.opacity);
    let current = state.active.as_ref();

    if let (Some(outgoing), Some(transition)) = (state.outgoing.as_ref(), state.transition) {
        let progress = ease_out(transition);
        draw_line(
            frame,
            rect,
            outgoing,
            center_y - row_height * progress,
            font_size,
            foreground.alpha(1.0 - progress * 0.45),
            style.font_weight,
            style.alignment,
            stroke,
            style.stroke_width,
            None,
        );
        if let Some(current) = current {
            draw_line(
                frame,
                rect,
                current,
                center_y + row_height * (1.0 - progress),
                font_size,
                foreground,
                style.font_weight,
                style.alignment,
                stroke,
                style.stroke_width,
                style.karaoke.then_some((
                    color(style.highlight_color, style.highlight_alpha * style.opacity),
                    state.progress,
                )),
            );
        }
        if !style.single_line {
            if let Some(next) = state.next.as_ref() {
                draw_line(
                    frame,
                    rect,
                    next,
                    center_y + row_height * (2.0 - progress),
                    font_size * 0.72,
                    foreground.alpha(0.58),
                    style.font_weight,
                    style.alignment,
                    stroke,
                    style.stroke_width * 0.6,
                    None,
                );
            }
        }
    } else if let Some(current) = current {
        if !style.single_line {
            if let Some(previous) = state.previous.as_ref() {
                draw_line(
                    frame,
                    rect,
                    previous,
                    center_y - row_height,
                    font_size * 0.72,
                    foreground.alpha(0.58),
                    style.font_weight,
                    style.alignment,
                    stroke,
                    style.stroke_width * 0.6,
                    None,
                );
            }
        }
        draw_line(
            frame,
            rect,
            current,
            center_y,
            font_size,
            foreground,
            style.font_weight,
            style.alignment,
            stroke,
            style.stroke_width,
            style.karaoke.then_some((
                color(style.highlight_color, style.highlight_alpha * style.opacity),
                state.progress,
            )),
        );
        if !style.single_line {
            if let Some(next) = state.next.as_ref() {
                draw_line(
                    frame,
                    rect,
                    next,
                    center_y + row_height,
                    font_size * 0.72,
                    foreground.alpha(0.58),
                    style.font_weight,
                    style.alignment,
                    stroke,
                    style.stroke_width * 0.6,
                    None,
                );
            }
        }
    } else {
        let placeholder = Line::new("♪".to_owned(), None);
        draw_line(
            frame,
            rect,
            &placeholder,
            center_y,
            font_size,
            foreground.alpha(0.72),
            style.font_weight,
            style.alignment,
            stroke,
            style.stroke_width,
            None,
        );
    }
}

fn draw_line(
    frame: &mut Frame<'_>,
    rect: Rect,
    line: &Line,
    center_y: f32,
    size: f32,
    color: Color,
    weight: f32,
    alignment: LyricsAlignment,
    stroke: Color,
    stroke_width: f32,
    highlight: Option<(Color, f32)>,
) {
    let font = Font::ui(size).weight(FontWeight(weight.round().clamp(100.0, 900.0) as u16));
    let direction = TextDirection::of(&line.text);
    let text_width = frame.measure_line(font, &line.text, direction);
    let x = match alignment {
        LyricsAlignment::Left => rect.x,
        LyricsAlignment::Center => rect.x + (rect.w - text_width).max(0.0) * 0.5,
        LyricsAlignment::Right => rect.right() - text_width,
    };
    let baseline = center_y + size * 0.36;

    if stroke_width > 0.0 && stroke.a > 0.0 {
        let offsets = [
            (-1.0, -1.0),
            (0.0, -1.0),
            (1.0, -1.0),
            (-1.0, 0.0),
            (1.0, 0.0),
            (-1.0, 1.0),
            (0.0, 1.0),
            (1.0, 1.0),
        ];
        for (dx, dy) in offsets {
            frame.text_line(
                font,
                (x + dx * stroke_width, baseline + dy * stroke_width),
                &line.text,
                direction,
                stroke,
                rect,
            );
        }
    }

    frame.text_line(font, (x, baseline), &line.text, direction, color, rect);
    if let Some((highlight, progress)) = highlight {
        let reveal_width = text_width * progress.clamp(0.0, 1.0);
        let reveal_x = if direction.is_rtl() {
            x + text_width - reveal_width
        } else {
            x
        };
        let clip = Rect::new(reveal_x, rect.y, reveal_width, rect.h);
        frame.text_line(font, (x, baseline), &line.text, direction, highlight, clip);
    }

    if let Some(translation) = line.translation.as_deref() {
        // Translations are deliberately smaller and kept below the matching lyric line.
        let size = size * 0.62;
        let font = Font::ui(size).weight(FontWeight::NORMAL);
        let direction = TextDirection::of(translation);
        let width = frame.measure_line(font, translation, direction);
        let x = match alignment {
            LyricsAlignment::Left => rect.x,
            LyricsAlignment::Center => rect.x + (rect.w - width).max(0.0) * 0.5,
            LyricsAlignment::Right => rect.right() - width,
        };
        let translation_color = color.alpha(0.78);
        frame.text_line(
            font,
            (x, baseline + size * 1.3),
            translation,
            direction,
            translation_color,
            rect,
        );
    }
}

fn color(hex: u32, alpha: f32) -> Color {
    Color::hex(hex).alpha(alpha.clamp(0.0, 1.0))
}

fn ease_out(progress: f32) -> f32 {
    1.0 - (1.0 - progress.clamp(0.0, 1.0)).powi(3)
}
