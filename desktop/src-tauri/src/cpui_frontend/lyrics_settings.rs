use cpui::Ui;

use crate::lyrics::{LyricsAlignment, LyricsAnimation, LyricsStyle};

/// Render the desktop-lyrics settings panel and return the edited style.
pub(super) fn render(ui: &mut Ui<'_>, style: &LyricsStyle) -> Option<LyricsStyle> {
    let mut next = style.clone();
    next.clamp();

    ui.column().w_fill().gap(10).children(|ui| {
        ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.text("字体").w(72).text_sm().muted();
            if ui
                .button(format!("{}  ↻", next.font_family))
                .small()
                .outline()
                .clicked()
            {
                next.next_font_family();
            }
            ui.text("点击循环字体").text_sm().muted();
        });

        ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.text("字号").w(72).text_sm().muted();
            ui.slider(&mut next.font_size, 16.0..=96.0).step(1.0).w(220);
            ui.text(format!("{:.0}px", next.font_size))
                .text_sm()
                .muted();
        });

        ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.text("字重").w(72).text_sm().muted();
            ui.slider(&mut next.font_weight, 100.0..=900.0)
                .step(100.0)
                .w(220);
            ui.text(format!("{:.0}", next.font_weight))
                .text_sm()
                .muted();
        });

        ui.row().w_fill().gap(8).children(|ui| {
            if ui
                .button(format!("文本 {}", next.text_color_label()))
                .small()
                .outline()
                .clicked()
            {
                next.next_text_color();
            }
            if ui
                .button(format!("高亮 {}", next.highlight_color_label()))
                .small()
                .outline()
                .clicked()
            {
                next.next_highlight_color();
            }
        });

        opacity_slider(ui, "文本透明度", &mut next.text_alpha);
        opacity_slider(ui, "高亮透明度", &mut next.highlight_alpha);
        opacity_slider(ui, "整体透明度", &mut next.opacity);

        ui.row().w_fill().gap(8).children(|ui| {
            if ui
                .button(format!("描边 {}", next.stroke_label()))
                .small()
                .outline()
                .clicked()
            {
                next.next_stroke_width();
            }
            if ui
                .button(format!("描边色 {}", next.stroke_color_label()))
                .small()
                .outline()
                .clicked()
            {
                next.next_stroke_color();
            }
        });
        opacity_slider(ui, "描边透明度", &mut next.stroke_alpha);

        ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.text("背景").w(72).text_sm().muted();
            if ui
                .button(format!(
                    "背景色 #{:06X}",
                    next.background_color & 0x00FF_FFFF
                ))
                .small()
                .outline()
                .clicked()
            {
                next.background_color = next_background_color(next.background_color);
            }
            if ui
                .button(next.background_label())
                .small()
                .outline()
                .clicked()
            {
                next.next_background();
            }
            ui.slider(&mut next.background_opacity, 0.0..=1.0)
                .step(0.05)
                .w(160);
        });

        ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.text("对齐").w(72).text_sm().muted();
            for alignment in [
                LyricsAlignment::Left,
                LyricsAlignment::Center,
                LyricsAlignment::Right,
            ] {
                let button = ui.button(alignment.label()).small();
                if button
                    .when(next.alignment == alignment, |button| button.primary())
                    .when(next.alignment != alignment, |button| button.outline())
                    .clicked()
                {
                    next.alignment = alignment;
                }
            }
        });

        ui.row().w_fill().gap(12).children(|ui| {
            ui.checkbox(&mut next.single_line, "单行");
            ui.checkbox(&mut next.show_translation, "显示翻译");
            ui.checkbox(&mut next.karaoke, "卡拉 OK");
        });

        ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.text("动画").w(72).text_sm().muted();
            for animation in [LyricsAnimation::Off, LyricsAnimation::Slide] {
                let button = ui.button(animation.label()).small();
                if button
                    .when(next.animation == animation, |button| button.primary())
                    .when(next.animation != animation, |button| button.outline())
                    .clicked()
                {
                    next.animation = animation;
                }
            }
        });

        ui.row().w_fill().gap(12).children(|ui| {
            ui.checkbox(&mut next.always_on_top, "置顶");
            ui.checkbox(&mut next.locked, "锁定");
            ui.checkbox(&mut next.allow_offscreen, "允许移出屏幕");
            ui.checkbox(&mut next.hide_when_paused, "暂停时隐藏");
        });

        ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.text("歌词偏移").w(72).text_sm().muted();
            ui.number_input(&mut next.offset_ms, -30_000..=30_000)
                .step(50)
                .w(140);
            ui.text("毫秒").text_sm().muted();
        });

        ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.text("窗口尺寸").w(72).text_sm().muted();
            ui.number_input(&mut next.window_width, 360.0..=4000.0)
                .step(10.0)
                .decimals(0)
                .w(130);
            ui.text("×").text_sm().muted();
            ui.number_input(&mut next.window_height, 120.0..=720.0)
                .step(10.0)
                .decimals(0)
                .w(130);
        });
    });

    next.clamp();
    (next != *style).then_some(next)
}

fn opacity_slider(ui: &mut Ui<'_>, label: &str, value: &mut f32) {
    ui.row().w_fill().items_center().gap(8).children(|ui| {
        ui.text(label).w(72).text_sm().muted();
        ui.slider(value, 0.0..=1.0).step(0.05).w(220);
        ui.text(format!("{:.0}%", *value * 100.0)).text_sm().muted();
    });
}

fn next_background_color(current: u32) -> u32 {
    const COLORS: [u32; 4] = [0x101014, 0x000000, 0x20242A, 0xFFFFFF];
    let index = COLORS
        .iter()
        .position(|color| *color == current)
        .unwrap_or(0);
    COLORS[(index + 1) % COLORS.len()]
}
