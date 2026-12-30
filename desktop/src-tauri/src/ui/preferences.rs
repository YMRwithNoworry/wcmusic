use ely_core::buttons::{Button, ButtonVariant};
use ely_core::forms::{Input, InputEvent, Slider, Switch, TextInput};
use ely_core::layout::ScrollArea;
use ely_core::theme::{ActiveTheme as _, ControlSize, Mode, Radius};
use gpui::prelude::FluentBuilder as _;
use gpui::*;

use crate::hotkey::HotKeyAction;
use crate::lyrics::{FONT_FAMILIES, HIGHLIGHT_COLORS, STROKE_COLORS, TEXT_COLORS};
use crate::settings::{AppSettings, HotKeySettings};
use crate::update::UpdateCheck;

use super::Desktop;
use super::controls::{h_flex, v_flex};

const QUALITIES: [&str; 3] = ["标准 128k", "高品 320k", "无损 FLAC"];
const FONT_WEIGHTS: [(f32, &str); 5] = [
    (100.0, "Thin · 纤细"),
    (400.0, "Regular · 常规"),
    (500.0, "Medium · 中等"),
    (600.0, "Semibold · 半粗"),
    (700.0, "Bold · 粗体"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingSlider {
    SpatialStrength,
    LyricsHeight,
    LyricsFontSize,
    LyricsStrokeWidth,
    LyricsBackgroundOpacity,
    LyricsOpacity,
}

impl SettingSlider {
    fn spec(self) -> (&'static str, &'static str, f64, f64, f64) {
        match self {
            Self::SpatialStrength => ("spatial-strength", "空间音频强度", 0.0, 100.0, 5.0),
            Self::LyricsHeight => ("lyrics-height", "歌词窗口高度", 120.0, 720.0, 20.0),
            Self::LyricsFontSize => ("lyrics-font-size", "歌词字号", 16.0, 72.0, 1.0),
            Self::LyricsStrokeWidth => ("lyrics-stroke-width", "歌词描边粗细", 0.0, 4.0, 0.5),
            Self::LyricsBackgroundOpacity => (
                "lyrics-background-opacity",
                "歌词背景不透明度",
                0.0,
                100.0,
                1.0,
            ),
            Self::LyricsOpacity => ("lyrics-opacity", "歌词整体不透明度", 25.0, 100.0, 1.0),
        }
    }

    fn value(self, settings: &AppSettings) -> f64 {
        match self {
            Self::SpatialStrength => f64::from(settings.spatial_audio_strength),
            Self::LyricsHeight => f64::from(settings.lyrics.window_height),
            Self::LyricsFontSize => f64::from(settings.lyrics.font_size),
            Self::LyricsStrokeWidth => f64::from(settings.lyrics.stroke_width),
            Self::LyricsBackgroundOpacity => {
                f64::from(settings.lyrics.background_opacity * 100.0).round()
            }
            Self::LyricsOpacity => f64::from(settings.lyrics.opacity * 100.0).round(),
        }
    }

    fn display(self, value: f64) -> String {
        match self {
            Self::SpatialStrength | Self::LyricsBackgroundOpacity | Self::LyricsOpacity => {
                format!("{value:.0}%")
            }
            Self::LyricsStrokeWidth => format!("{value:.1}"),
            _ => format!("{value:.0}"),
        }
    }
}

struct HotKeyEditor {
    action: HotKeyAction,
    input: Entity<TextInput>,
}

/// Retained controls and background work owned by the desktop preferences page.
pub(super) struct Preferences {
    offset_input: Entity<TextInput>,
    slider_drag: Option<(SettingSlider, Option<f64>)>,
    hotkey_editors: Vec<HotKeyEditor>,
    _subscriptions: Vec<Subscription>,
    update_checking: bool,
    update_result: Option<UpdateCheck>,
    _update_task: Option<Task<()>>,
}

impl Preferences {
    pub(super) fn new(
        window: &mut Window,
        cx: &mut Context<Desktop>,
        settings: &AppSettings,
    ) -> Self {
        let mut subscriptions = Vec::new();
        let offset_input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx)
                .label("歌词延迟")
                .placeholder("-30000 到 30000");
            input.set_text(settings.lyrics.offset_ms.to_string(), cx);
            input
        });
        subscriptions.push(cx.subscribe_in(
            &offset_input,
            window,
            |this, state, event: &InputEvent, window, cx| match event {
                InputEvent::Changed => cx.notify(),
                InputEvent::Submit | InputEvent::Blur => {
                    let value = state.read(cx).text().parse::<i64>().ok();
                    if let Some(value) = value.filter(|value| (-30_000..=30_000).contains(value)) {
                        if this.settings.lyrics.offset_ms != value {
                            this.settings.lyrics.offset_ms = value;
                            this.persist_lyrics_preferences(window, cx);
                        } else {
                            cx.notify();
                        }
                    } else {
                        cx.notify();
                    }
                }
                InputEvent::Focus => {}
            },
        ));

        let mut hotkey_editors = Vec::with_capacity(HotKeyAction::ALL.len());
        for action in HotKeyAction::ALL {
            let input = cx.new(|cx| {
                let mut input = TextInput::new(window, cx)
                    .label(action.label())
                    .placeholder("ctrl-alt-space；留空可停用");
                input.set_text(settings.hotkeys.binding(action), cx);
                input
            });
            subscriptions.push(cx.subscribe_in(
                &input,
                window,
                |_, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Changed) {
                        cx.notify();
                    }
                },
            ));
            hotkey_editors.push(HotKeyEditor { action, input });
        }

        Self {
            slider_drag: None,
            offset_input,
            hotkey_editors,
            _subscriptions: subscriptions,
            update_checking: false,
            update_result: None,
            _update_task: None,
        }
    }

    pub(super) fn cancel_slider_drag(&mut self) -> bool {
        self.slider_drag.take().is_some()
    }

    fn hotkey_candidate(&self, current: &HotKeySettings, cx: &App) -> HotKeySettings {
        let mut candidate = current.clone();
        for editor in &self.hotkey_editors {
            candidate.set_binding(editor.action, editor.input.read(cx).text().to_string());
        }
        candidate
    }

    fn offset_error(&self, cx: &App) -> Option<String> {
        let value = self.offset_input.read(cx).text();
        match value.parse::<i64>() {
            Ok(value) if (-30_000..=30_000).contains(&value) => None,
            _ => Some("请输入 -30000 至 30000 之间的整数；按 Enter 或离开输入框后应用".to_owned()),
        }
    }
}

impl Desktop {
    fn commit_setting_slider(
        &mut self,
        slider: SettingSlider,
        value: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if slider.value(&self.settings) == value {
            cx.notify();
            return;
        }
        match slider {
            SettingSlider::SpatialStrength => {
                let strength = value.round() as u32;
                self.settings.spatial_audio_strength = strength;
                let enabled = self.settings.spatial_audio_enabled;
                self.player
                    .update(cx, |player, _| player.set_spatial(enabled, strength));
                self.save(cx);
                return;
            }
            SettingSlider::LyricsHeight => self.settings.lyrics.window_height = value as f32,
            SettingSlider::LyricsFontSize => self.settings.lyrics.font_size = value as f32,
            SettingSlider::LyricsStrokeWidth => self.settings.lyrics.stroke_width = value as f32,
            SettingSlider::LyricsBackgroundOpacity => {
                self.settings.lyrics.background_opacity = (value / 100.0) as f32;
            }
            SettingSlider::LyricsOpacity => self.settings.lyrics.opacity = (value / 100.0) as f32,
        }
        self.persist_lyrics_preferences(window, cx);
    }

    fn finish_setting_slider_drag(
        &mut self,
        slider: SettingSlider,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((active, value)) = self.preferences.slider_drag
            && active == slider
        {
            self.preferences.slider_drag = None;
            if let Some(value) = value {
                self.commit_setting_slider(slider, value, window, cx);
            }
        }
    }

    fn render_setting_slider(
        &self,
        slider: SettingSlider,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (id, name, min, max, step) = slider.spec();
        let value = match self.preferences.slider_drag {
            Some((active, Some(value))) if active == slider => value,
            _ => slider.value(&self.settings).clamp(min, max),
        };
        let disabled =
            slider == SettingSlider::SpatialStrength && !self.settings.spatial_audio_enabled;
        let desktop = cx.entity().downgrade();
        h_flex()
            .gap_3()
            .child(
                div()
                    .id((ElementId::from("preference-slider"), id))
                    .w_48()
                    .when(!disabled, |track| {
                        track
                            .capture_any_mouse_down(cx.listener(
                                move |this, event: &MouseDownEvent, _, _| {
                                    if event.button == MouseButton::Left {
                                        this.preferences.slider_drag = Some((slider, None));
                                    }
                                },
                            ))
                            .capture_any_mouse_up(cx.listener(
                                move |this, event: &MouseUpEvent, window, cx| {
                                    if event.button == MouseButton::Left {
                                        this.finish_setting_slider_drag(slider, window, cx);
                                    }
                                },
                            ))
                            .on_mouse_up_out(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    this.finish_setting_slider_drag(slider, window, cx);
                                }),
                            )
                    })
                    .child(
                        Slider::new(id, value)
                            .label(name)
                            .range(min, max)
                            .step(step)
                            .disabled(disabled)
                            .on_change(move |value, window, cx| {
                                let _ = desktop.update(cx, |this, cx| {
                                    if let Some((active, pending)) =
                                        &mut this.preferences.slider_drag
                                        && *active == slider
                                    {
                                        *pending = Some(value);
                                        cx.notify();
                                    } else {
                                        this.commit_setting_slider(slider, value, window, cx);
                                    }
                                });
                            }),
                    ),
            )
            .child(
                div()
                    .w(if slider == SettingSlider::LyricsHeight {
                        rems(3.0)
                    } else {
                        rems(2.5)
                    })
                    .text_right()
                    .child(slider.display(value)),
            )
    }

    fn persist_lyrics_preferences(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.lyrics.clamp();
        self.save(cx);
        self.sync_overlay(window, cx);
        cx.notify();
    }

    fn apply_hotkey_preferences(
        &mut self,
        hotkeys: HotKeySettings,
        cx: &mut Context<Self>,
    ) -> bool {
        if !validate_hotkeys(&hotkeys).is_empty() {
            return false;
        }
        self.settings.hotkeys = hotkeys;
        self.save(cx);
        self.platform.apply_hotkeys();
        cx.notify();
        true
    }

    fn replace_hotkey_drafts(&mut self, hotkeys: &HotKeySettings, cx: &mut Context<Self>) {
        let inputs = self
            .preferences
            .hotkey_editors
            .iter()
            .map(|editor| (editor.action, editor.input.clone()))
            .collect::<Vec<_>>();
        for (action, input) in inputs {
            let value = hotkeys.binding(action).to_owned();
            input.update(cx, |state, cx| state.set_text(value, cx));
        }
        cx.notify();
    }
}

impl Desktop {
    pub(super) fn render_preferences(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = &self.settings;
        let lyrics = &settings.lyrics;
        let theme_background = cx.theme().colors.bg;
        let theme_foreground = cx.theme().colors.fg;
        let theme_muted_foreground = cx.theme().colors.fg_muted;
        let theme_danger = cx.theme().colors.danger;
        let hotkey_candidate = self.preferences.hotkey_candidate(&settings.hotkeys, cx);
        let hotkey_validation = validate_hotkeys(&hotkey_candidate);
        let active_hotkey_errors = self.platform.hotkey_errors();
        let appearance = setting_section(
            "外观",
            None,
            vec![setting_row(
                "深色主题",
                None,
                Switch::new("dark-theme", settings.dark_theme)
                    .name("深色主题")
                    .on_change(setting_switch_listener(cx, |this, enabled, _, cx| {
                        this.settings.dark_theme = enabled;
                        super::apply_brand_theme(
                            if enabled { Mode::Dark } else { Mode::Light },
                            cx,
                        );
                        this.save(cx);
                    })),
                cx,
            )],
            cx,
        );
        let playback = setting_section(
            "播放",
            None,
            vec![
                setting_row(
                    "播放方式",
                    None,
                    Button::new(
                        "playback-mode",
                        format!("{}  ·  更改", settings.playback_mode.label()),
                    )
                    .variant(ButtonVariant::Outline)
                    .size(ControlSize::Sm)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.playback_mode = this.settings.playback_mode.next();
                        this.save(cx);
                        cx.notify();
                    })),
                    cx,
                ),
                setting_row(
                    "音质",
                    None,
                    Button::new(
                        "playback-quality",
                        format!("{}  ·  更改", QUALITIES[settings.quality_index.min(2)]),
                    )
                    .variant(ButtonVariant::Outline)
                    .size(ControlSize::Sm)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.quality_index =
                            (this.settings.quality_index + 1) % QUALITIES.len();
                        this.save(cx);
                        cx.notify();
                    })),
                    cx,
                ),
                setting_row(
                    "AMLL 流体背景",
                    None,
                    Switch::new("flow_enabled", settings.flow_enabled)
                        .name("AMLL 流体背景")
                        .on_change(setting_switch_listener(cx, |this, v, _, cx| {
                            this.settings.flow_enabled = v;
                            this.save(cx);
                        })),
                    cx,
                ),
                setting_row(
                    "AMLL 歌词动效",
                    None,
                    Switch::new("lyric_motion", settings.lyric_motion)
                        .name("AMLL 歌词动效")
                        .on_change(setting_switch_listener(cx, |this, v, _, cx| {
                            this.settings.lyric_motion = v;
                            this.save(cx);
                        })),
                    cx,
                ),
                setting_row(
                    "非当前行歌词虚化",
                    None,
                    Switch::new("lyric_blur", settings.lyric_blur)
                        .name("非当前行歌词虚化")
                        .on_change(setting_switch_listener(cx, |this, v, _, cx| {
                            this.settings.lyric_blur = v;
                            this.save(cx);
                        })),
                    cx,
                ),
                setting_row(
                    "流体动画质量",
                    None,
                    Button::new(
                        "flow-quality",
                        ["自动", "高", "省电", "静态"][settings.flow_quality.min(3)],
                    )
                    .variant(ButtonVariant::Outline)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.flow_quality = (this.settings.flow_quality.min(3) + 1) % 4;
                        this.save(cx);
                    })),
                    cx,
                ),
                setting_row(
                    "流体动画速度",
                    None,
                    Button::new("flow-speed", format!("{} 倍", settings.flow_speed))
                        .variant(ButtonVariant::Outline)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.flow_speed = if this.settings.flow_speed >= 2. {
                                0.25
                            } else {
                                this.settings.flow_speed + 0.25
                            };
                            this.save(cx);
                        })),
                    cx,
                ),
                setting_row(
                    "歌曲换源",
                    Some("原平台无法播放或响应过慢时，尝试其他平台的同名歌曲"),
                    Switch::new("song-source-fallback", settings.song_source_fallback)
                        .name("歌曲换源")
                        .on_change(setting_switch_listener(cx, |this, enabled, _, cx| {
                            this.settings.song_source_fallback = enabled;
                            this.save(cx);
                            cx.notify();
                        })),
                    cx,
                ),
                setting_row(
                    "多轨音效",
                    Some("实时调整人声、鼓组、贝斯和其他伴奏的音量与声像"),
                    Button::new(
                        "mix-open",
                        if settings.multitrack.enabled {
                            "已开启 · 调音台…"
                        } else {
                            "调音台…"
                        },
                    )
                    .variant(ButtonVariant::Outline)
                    .size(ControlSize::Sm)
                    .on_click(cx.listener(|this, _, _, cx| this.open_mixer(cx))),
                    cx,
                ),
                setting_row(
                    "空间音频",
                    Some("双耳空间化：拓宽、串扰、早期反射与房间混响"),
                    Switch::new("spatial-audio", settings.spatial_audio_enabled)
                        .name("空间音频")
                        .on_change(setting_switch_listener(cx, |this, enabled, _, cx| {
                            this.settings.spatial_audio_enabled = enabled;
                            let strength = this.settings.spatial_audio_strength;
                            this.player
                                .update(cx, |player, _| player.set_spatial(enabled, strength));
                            this.save(cx);
                            cx.notify();
                        })),
                    cx,
                ),
                setting_row(
                    "空间强度",
                    Some("0% 为原声；增加后增强声场拓宽、早期反射与房间混响"),
                    self.render_setting_slider(SettingSlider::SpatialStrength, cx),
                    cx,
                ),
            ],
            cx,
        );

        let offset_error = self.preferences.offset_error(cx);
        let offset_control = {
            let mut control = v_flex()
                .gap_1()
                .w_48()
                .child(Input::new(&self.preferences.offset_input).size(ControlSize::Sm));
            if let Some(error) = offset_error {
                control = control.child(div().text_sm().text_color(theme_danger).child(error));
            }
            control
        };
        let lyrics_section = setting_section(
            "歌词",
            None,
            vec![
                setting_row(
                    "桌面歌词",
                    Some("启动时自动显示置顶歌词窗口"),
                    Switch::new("lyrics-enabled", settings.lyrics_enabled)
                        .name("桌面歌词")
                        .on_change(setting_switch_listener(cx, |this, enabled, window, cx| {
                            this.set_lyrics_enabled(enabled, window, cx);
                        })),
                    cx,
                ),
                setting_row(
                    "桌面歌词窗口",
                    None,
                    Button::new(
                        "toggle-lyrics-window",
                        if settings.lyrics_enabled {
                            "隐藏"
                        } else {
                            "显示"
                        },
                    )
                    .variant(ButtonVariant::Outline)
                    .size(ControlSize::Sm)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.set_lyrics_enabled(!this.settings.lyrics_enabled, window, cx);
                    })),
                    cx,
                ),
                setting_row(
                    "显示翻译",
                    None,
                    Switch::new("lyrics-translation", lyrics.show_translation)
                        .name("显示翻译")
                        .on_change(setting_switch_listener(cx, |this, enabled, window, cx| {
                            this.settings.lyrics.show_translation = enabled;
                            this.persist_lyrics_preferences(window, cx);
                        })),
                    cx,
                ),
                setting_row(
                    "卡拉 OK 渐进高亮",
                    Some("高亮色随播放进度从左向右推进"),
                    Switch::new("lyrics-karaoke", lyrics.karaoke)
                        .name("卡拉 OK 渐进高亮")
                        .on_change(setting_switch_listener(cx, |this, enabled, window, cx| {
                            this.settings.lyrics.karaoke = enabled;
                            this.persist_lyrics_preferences(window, cx);
                        })),
                    cx,
                ),
                setting_row(
                    "单行模式",
                    Some("关闭后显示多行上下文，当前歌词居中滚动"),
                    Switch::new("lyrics-single-line", lyrics.single_line)
                        .name("单行模式")
                        .on_change(setting_switch_listener(cx, |this, enabled, window, cx| {
                            this.settings.lyrics.single_line = enabled;
                            this.persist_lyrics_preferences(window, cx);
                        })),
                    cx,
                ),
                setting_row(
                    "歌词窗口高度",
                    Some("增加高度可同时显示更多行歌词"),
                    self.render_setting_slider(SettingSlider::LyricsHeight, cx),
                    cx,
                ),
                setting_row(
                    "窗口置顶",
                    None,
                    Switch::new("lyrics-always-on-top", lyrics.always_on_top)
                        .name("窗口置顶")
                        .on_change(setting_switch_listener(cx, |this, enabled, window, cx| {
                            this.settings.lyrics.always_on_top = enabled;
                            this.persist_lyrics_preferences(window, cx);
                        })),
                    cx,
                ),
                setting_row(
                    "锁定鼠标穿透",
                    Some("右键播放器上的桌面歌词按钮可切换锁定；解锁后可拖动歌词窗口"),
                    Switch::new("lyrics-locked", lyrics.locked)
                        .name("锁定鼠标穿透")
                        .on_change(setting_switch_listener(cx, |this, enabled, window, cx| {
                            this.settings.lyrics.locked = enabled;
                            this.persist_lyrics_preferences(window, cx);
                        })),
                    cx,
                ),
                setting_row(
                    "对齐方式",
                    None,
                    Button::new(
                        "lyrics-alignment",
                        format!("{}  ·  更改", lyrics.alignment.label()),
                    )
                    .variant(ButtonVariant::Outline)
                    .size(ControlSize::Sm)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.settings.lyrics.alignment = this.settings.lyrics.alignment.next();
                        this.persist_lyrics_preferences(window, cx);
                    })),
                    cx,
                ),
                setting_row(
                    "切换动画",
                    Some("歌词换行缓动；选择无动画可停用"),
                    Button::new(
                        "lyrics-animation",
                        format!("{}  ·  更改", lyrics.animation.label()),
                    )
                    .variant(ButtonVariant::Outline)
                    .size(ControlSize::Sm)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.settings.lyrics.animation = this.settings.lyrics.animation.next();
                        this.persist_lyrics_preferences(window, cx);
                    })),
                    cx,
                ),
                setting_row(
                    "歌词延迟",
                    Some("毫秒；正值表示歌词提前。按 Enter 或离开输入框后应用"),
                    offset_control,
                    cx,
                ),
            ],
            cx,
        );

        let lyrics_appearance = setting_section(
            "歌词外观",
            Some("桌面歌词窗口与详情页共用这套外观"),
            vec![
                setting_row(
                    "字体",
                    None,
                    Button::new(
                        "lyrics-font-family",
                        format!("{}  ·  更改", lyrics.font_family),
                    )
                    .variant(ButtonVariant::Outline)
                    .size(ControlSize::Sm)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let current = this.settings.lyrics.font_family.as_str();
                        let index = FONT_FAMILIES
                            .iter()
                            .position(|font| *font == current)
                            .unwrap_or(0);
                        this.settings.lyrics.font_family =
                            FONT_FAMILIES[(index + 1) % FONT_FAMILIES.len()].to_owned();
                        this.persist_lyrics_preferences(window, cx);
                    })),
                    cx,
                ),
                setting_row(
                    "字重 / 字体形式",
                    Some("Thin、Regular、Bold 等形式；系统字体以已安装的字重为准"),
                    Button::new(
                        "lyrics-font-weight",
                        format!("{}  ·  更改", font_weight_label(lyrics.font_weight)),
                    )
                    .variant(ButtonVariant::Outline)
                    .size(ControlSize::Sm)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let index = FONT_WEIGHTS
                            .iter()
                            .position(|(weight, _)| {
                                (*weight - this.settings.lyrics.font_weight).abs() < 1.0
                            })
                            .unwrap_or(0);
                        this.settings.lyrics.font_weight =
                            FONT_WEIGHTS[(index + 1) % FONT_WEIGHTS.len()].0;
                        this.persist_lyrics_preferences(window, cx);
                    })),
                    cx,
                ),
                setting_row(
                    "字号",
                    None,
                    self.render_setting_slider(SettingSlider::LyricsFontSize, cx),
                    cx,
                ),
                setting_row(
                    "文字颜色",
                    None,
                    Button::new(
                        "lyrics-text-color",
                        format!("#{:06X}  ·  更改", lyrics.text_color & 0x00FF_FFFF),
                    )
                    .variant(ButtonVariant::Outline)
                    .size(ControlSize::Sm)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.settings.lyrics.text_color =
                            next_color(&TEXT_COLORS, this.settings.lyrics.text_color);
                        this.persist_lyrics_preferences(window, cx);
                    })),
                    cx,
                ),
                setting_row(
                    "高亮颜色",
                    None,
                    Button::new(
                        "lyrics-highlight-color",
                        format!("#{:06X}  ·  更改", lyrics.highlight_color & 0x00FF_FFFF),
                    )
                    .variant(ButtonVariant::Outline)
                    .size(ControlSize::Sm)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.settings.lyrics.highlight_color =
                            next_color(&HIGHLIGHT_COLORS, this.settings.lyrics.highlight_color);
                        this.persist_lyrics_preferences(window, cx);
                    })),
                    cx,
                ),
                setting_row(
                    "描边颜色",
                    None,
                    Button::new(
                        "lyrics-stroke-color",
                        format!("#{:06X}  ·  更改", lyrics.stroke_color & 0x00FF_FFFF),
                    )
                    .variant(ButtonVariant::Outline)
                    .size(ControlSize::Sm)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.settings.lyrics.stroke_color =
                            next_color(&STROKE_COLORS, this.settings.lyrics.stroke_color);
                        this.persist_lyrics_preferences(window, cx);
                    })),
                    cx,
                ),
                setting_row(
                    "描边粗细",
                    None,
                    self.render_setting_slider(SettingSlider::LyricsStrokeWidth, cx),
                    cx,
                ),
                setting_row(
                    "背景不透明度",
                    None,
                    self.render_setting_slider(SettingSlider::LyricsBackgroundOpacity, cx),
                    cx,
                ),
                setting_row(
                    "整体不透明度",
                    None,
                    self.render_setting_slider(SettingSlider::LyricsOpacity, cx),
                    cx,
                ),
            ],
            cx,
        );

        let mut hotkey_rows = Vec::with_capacity(self.preferences.hotkey_editors.len() + 3);
        hotkey_rows.push(setting_row(
            "启用全局快捷键",
            Some("关闭后不再占用其它程序的按键"),
            Switch::new("global-hotkeys-enabled", settings.hotkeys.enabled)
                .name("启用全局快捷键")
                .on_change(setting_switch_listener(cx, |this, enabled, _, cx| {
                    this.settings.hotkeys.enabled = enabled;
                    this.save(cx);
                    this.platform.apply_hotkeys();
                    cx.notify();
                })),
            cx,
        ));
        for editor in &self.preferences.hotkey_editors {
            let issue = hotkey_validation
                .iter()
                .find(|(action, _)| *action == editor.action)
                .map(|(_, message)| message.clone());
            let mut control = v_flex()
                .gap_1()
                .w_56()
                .child(Input::new(&editor.input).size(ControlSize::Sm));
            if let Some(message) = issue {
                control = control.child(div().text_sm().text_color(theme_danger).child(message));
            }
            hotkey_rows.push(setting_row(
                editor.action.label(),
                Some("格式示例：ctrl-alt-p；留空可停用此快捷键"),
                control,
                cx,
            ));
        }
        hotkey_rows.push(setting_row(
            "应用快捷键",
            if hotkey_validation.is_empty() {
                Some("只有格式正确且不与其它动作重复的设置会应用")
            } else {
                Some("请先修正标红的快捷键")
            },
            Button::new("apply-hotkeys", "应用")
                .variant(ButtonVariant::Outline)
                .size(ControlSize::Sm)
                .disabled(!hotkey_validation.is_empty())
                .on_click(cx.listener(|this, _, _, cx| {
                    let candidate = this
                        .preferences
                        .hotkey_candidate(&this.settings.hotkeys, cx);
                    this.apply_hotkey_preferences(candidate, cx);
                })),
            cx,
        ));
        hotkey_rows.push(setting_row(
            "恢复快捷键默认值",
            None,
            Button::new("reset-hotkeys", "恢复默认值")
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .on_click(cx.listener(|this, _, _, cx| {
                    let mut defaults = this.settings.hotkeys.clone();
                    defaults.restore_defaults();
                    if this.apply_hotkey_preferences(defaults.clone(), cx) {
                        this.replace_hotkey_drafts(&defaults, cx);
                    }
                })),
            cx,
        ));
        for (action, message) in active_hotkey_errors {
            hotkey_rows.push(setting_row(
                action.label(),
                None,
                v_flex()
                    .gap_1()
                    .child(div().text_base().text_color(theme_danger).child("注册失败"))
                    .child(div().text_sm().text_color(theme_danger).child(message)),
                cx,
            ));
        }
        let hotkeys = setting_section(
            "全局快捷键",
            Some("关闭后不再抢占其它程序的按键"),
            hotkey_rows,
            cx,
        );

        let network = setting_section(
            "网络",
            None,
            vec![setting_row(
                "使用系统代理",
                Some("读取 HTTP_PROXY / HTTPS_PROXY"),
                Switch::new("system-proxy", settings.use_network_proxy)
                    .name("使用系统代理")
                    .on_change(setting_switch_listener(cx, |this, enabled, _, cx| {
                        this.settings.use_network_proxy = enabled;
                        this.save(cx);
                        cx.notify();
                    })),
                cx,
            )],
            cx,
        );

        let lx_import = setting_section(
            "数据导入",
            Some("读取洛雪音乐 .lxmc 备份中的歌单与可对应的播放、歌词和外观设置"),
            vec![setting_row(
                "洛雪音乐备份",
                None,
                Button::new(
                    "import-lx-music-backup",
                    if self.lx_importing {
                        "正在导入…"
                    } else {
                        "选择 .lxmc 文件…"
                    },
                )
                .variant(ButtonVariant::Outline)
                .size(ControlSize::Sm)
                .disabled(self.lx_importing)
                .on_click(cx.listener(|this, _, _, cx| this.import_lx_music_backup(cx))),
                cx,
            )],
            cx,
        );

        let mut update_control = h_flex().gap_3().child(
            Button::new(
                "check-updates",
                if self.preferences.update_checking {
                    "检查中…"
                } else {
                    "检查更新"
                },
            )
            .variant(ButtonVariant::Outline)
            .size(ControlSize::Sm)
            .disabled(self.preferences.update_checking)
            .on_click(cx.listener(|this, _, _, cx| {
                if this.preferences.update_checking {
                    return;
                }
                this.preferences.update_checking = true;
                this.preferences.update_result = None;
                let use_proxy = this.settings.use_network_proxy;
                this.preferences._update_task = Some(cx.spawn(async move |this, cx| {
                    let result = cx
                        .background_spawn(async move {
                            crate::update::check_latest_release(super::VERSION, use_proxy)
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.preferences.update_result = Some(result);
                        this.preferences.update_checking = false;
                        cx.notify();
                    });
                }));
                cx.notify();
            })),
        );
        update_control = update_control.child(
            div()
                .text_base()
                .text_color(theme_muted_foreground)
                .child(format!("当前版本 {}", super::VERSION)),
        );
        let update_result = self.preferences.update_result.as_ref();
        if let Some(result) = update_result {
            update_control = update_control.child(
                div()
                    .text_base()
                    .text_color(theme_muted_foreground)
                    .child(result.summary()),
            );
            if let Some(url) = result.release_url.clone() {
                update_control = update_control.child(
                    Button::new("open-release-page", "打开发布页")
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm)
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                );
            }
        }
        let about = setting_section(
            "关于",
            None,
            vec![
                setting_row("版本更新", None, update_control, cx),
                setting_row(
                    "运行日志",
                    Some("在文件资源管理器中选中当前日志文件"),
                    Button::new("reveal-log", "日志")
                        .variant(ButtonVariant::Outline)
                        .size(ControlSize::Sm)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Err(error) = crate::diagnostics::reveal() {
                                this.status = Some(format!("打开日志失败：{error}"));
                                cx.notify();
                            }
                        })),
                    cx,
                ),
            ],
            cx,
        );

        ScrollArea::new("preferences-scroll")
            .vertical()
            .track_scroll(&self.preferences_scroll)
            .size_full()
            .bg(theme_background)
            .text_color(theme_foreground)
            .child(
                div()
                    .w_full()
                    .px_6()
                    .py_5()
                    .child(
                        v_flex()
                            .gap_1()
                            .mb_5()
                            .child(div().text_2xl().child("设置"))
                            .child(
                                div()
                                    .text_base()
                                    .text_color(theme_muted_foreground)
                                    .child("调整你的听歌习惯。更改后自动保存，无需额外确认。"),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_4()
                            .child(appearance)
                            .child(playback)
                            .child(lyrics_section)
                            .child(lyrics_appearance)
                            .child(hotkeys)
                            .child(network)
                            .child(lx_import)
                            .child(about),
                    ),
            )
    }
}

fn setting_switch_listener<F>(
    cx: &Context<Desktop>,
    handler: F,
) -> impl Fn(bool, &mut Window, &mut App) + use<F>
where
    F: Fn(&mut Desktop, bool, &mut Window, &mut Context<Desktop>) + 'static,
{
    let desktop = cx.entity().downgrade();
    move |checked, window, cx| {
        let _ = desktop.update(cx, |this, cx| handler(this, checked, window, cx));
    }
}

fn setting_section(title: &str, hint: Option<&str>, rows: Vec<AnyElement>, cx: &App) -> AnyElement {
    let mut heading = v_flex()
        .gap_1()
        .px_4()
        .py_3()
        .bg(cx.theme().colors.sunken)
        .child(div().text_base().child(title.to_owned()));
    if let Some(hint) = hint {
        heading = heading.child(
            div()
                .text_base()
                .text_color(cx.theme().colors.fg_muted)
                .child(hint.to_owned()),
        );
    }
    v_flex()
        .overflow_hidden()
        .border_1()
        .border_color(cx.theme().colors.border)
        .rounded(cx.theme().radius(Radius::Md))
        .child(heading)
        .child(v_flex().px_4().children(rows))
        .into_any_element()
}

fn setting_row(
    label: impl Into<SharedString>,
    hint: Option<&str>,
    control: impl IntoElement,
    cx: &App,
) -> AnyElement {
    let mut label_cell = v_flex()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(div().text_base().child(label.into()));
    if let Some(hint) = hint {
        label_cell = label_cell.child(
            div()
                .text_sm()
                .text_color(cx.theme().colors.fg_muted)
                .child(hint.to_owned()),
        );
    }
    h_flex()
        .justify_between()
        .gap_4()
        .py_3()
        .border_b_1()
        .border_color(cx.theme().colors.border)
        .child(label_cell)
        .child(div().flex_shrink_0().child(control))
        .into_any_element()
}

fn validate_hotkeys(hotkeys: &HotKeySettings) -> Vec<(HotKeyAction, String)> {
    let mut issues = Vec::new();
    let mut parsed_bindings: Vec<((u32, u32), HotKeyAction)> = Vec::new();
    for action in HotKeyAction::ALL {
        let binding = hotkeys.binding(action).trim();
        if binding.is_empty() {
            continue;
        }
        match crate::hotkey::binding_to_vk(binding) {
            Ok(parsed) => {
                if let Some((_, duplicate)) = parsed_bindings
                    .iter()
                    .find(|(existing, _)| *existing == parsed)
                {
                    issues.push((action, format!("与「{}」使用了相同按键", duplicate.label())));
                    issues.push((
                        *duplicate,
                        format!("与「{}」使用了相同按键", action.label()),
                    ));
                } else {
                    parsed_bindings.push((parsed, action));
                }
            }
            Err(message) => issues.push((action, message)),
        }
    }
    issues
}

fn next_color<const N: usize>(colors: &[u32; N], current: u32) -> u32 {
    let index = colors
        .iter()
        .position(|color| *color == current)
        .unwrap_or(0);
    colors[(index + 1) % colors.len()]
}

fn font_weight_label(weight: f32) -> &'static str {
    FONT_WEIGHTS
        .iter()
        .find(|(candidate, _)| (*candidate - weight).abs() < 1.0)
        .map(|(_, label)| *label)
        .unwrap_or("自定义")
}
