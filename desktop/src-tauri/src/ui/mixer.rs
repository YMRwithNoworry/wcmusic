use super::*;
use crate::audio::multitrack::{Mix, PARTS};
use ely_core::{
    buttons::{Button as ActionButton, ButtonVariant},
    forms::Switch,
    overlays::Dialog,
};

const PRESETS: [(&str, [u8; 4], [i8; 4]); 3] = [
    ("人声突出", [120, 80, 85, 75], [0; 4]),
    ("节奏增强", [95, 125, 120, 90], [0; 4]),
    ("舞台感", [105, 105, 100, 100], [0, -28, 0, 32]),
];

impl Desktop {
    pub(super) fn open_mixer(&mut self, cx: &mut Context<Self>) {
        self.mixer_open = true;
        cx.notify();
    }

    fn change_mix(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Mix)) {
        let mix = &mut self.settings.multitrack;
        change(mix);
        self.state.with_playback(|p| p.set_mix(*mix));
        cx.notify();
    }

    fn preview_spatial(&mut self, enabled: bool, strength: u32, cx: &mut Context<Self>) {
        self.settings.spatial_audio_enabled = enabled;
        self.settings.spatial_audio_strength = strength;
        self.player.read(cx).set_spatial(enabled, strength);
        cx.notify();
    }

    pub(super) fn mixer_dialog(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        let toggle = owner.clone();
        let spatial_toggle = owner.clone();
        let spatial_slider = owner.clone();
        let strength = self.settings.spatial_audio_strength;
        let spatial = h_flex()
            .gap_3()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("空间音效"))
            .child(
                div().flex_1().min_w_0().child(
                    Slider::new("mix-spatial-strength", strength as f64)
                        .label("空间音效强度")
                        .range(0., 100.)
                        .step(5.)
                        .on_change(move |value, _, cx| {
                            let _ = spatial_slider.update(cx, |this, cx| {
                                this.preview_spatial(true, value.round() as u32, cx);
                            });
                        }),
                ),
            )
            .child(
                div()
                    .w(px(44.))
                    .text_sm()
                    .text_right()
                    .child(format!("{strength}%")),
            )
            .child(
                Switch::new("mix-spatial-enabled", self.settings.spatial_audio_enabled)
                    .name("启用空间音效")
                    .on_change(move |enabled, _, cx| {
                        let _ = spatial_toggle.update(cx, |this, cx| {
                            this.preview_spatial(enabled, this.settings.spatial_audio_strength, cx);
                        });
                    }),
            );
        let mix = self.settings.multitrack;
        let mut body =
            v_flex()
                .gap_3()
                .text_color(cx.theme().colors.fg)
                .child(spatial)
                .child(
                    h_flex()
                        .justify_between()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("启用多轨音效"),
                        )
                        .child(
                            Switch::new("mix-enabled", mix.enabled)
                                .name("启用多轨音效")
                                .on_change(move |v, _, cx| {
                                    let _ = toggle.update(cx, |this, cx| {
                                        this.change_mix(cx, |m| m.enabled = v)
                                    });
                                }),
                        ),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .children(PRESETS.into_iter().enumerate().map(
                            |(i, (label, levels, pan))| {
                                ActionButton::new(("preset", i), label)
                                    .size(ControlSize::Sm)
                                    .variant(
                                        if mix.enabled
                                            && mix.levels == levels
                                            && mix.pan == pan
                                            && mix.solo.is_none()
                                            && !mix.muted.contains(&true)
                                        {
                                            ButtonVariant::Primary
                                        } else {
                                            ButtonVariant::Outline
                                        },
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.change_mix(cx, |m| {
                                            *m = Mix {
                                                enabled: true,
                                                levels,
                                                pan,
                                                ..Default::default()
                                            }
                                        })
                                    }))
                            },
                        )),
                );
        for (i, name) in PARTS.into_iter().enumerate() {
            let solo = mix.solo == Some(i);
            let mute = mix.muted[i] && !solo;
            let header = h_flex()
                .justify_between()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            ActionButton::new(("mute", i), if mute { "取消静音" } else { "静音" })
                                .size(ControlSize::Sm)
                                .variant(if mute {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.change_mix(cx, |m| {
                                        m.enabled = true;
                                        if solo {
                                            m.solo = None;
                                        }
                                        m.muted[i] = !mute;
                                    })
                                })),
                        )
                        .child(
                            ActionButton::new(("solo", i), if solo { "取消独听" } else { "独听" })
                                .size(ControlSize::Sm)
                                .variant(if solo {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.change_mix(cx, |m| {
                                        m.enabled = true;
                                        m.solo = if solo { None } else { Some(i) };
                                    })
                                })),
                        ),
                );
            let sliders = h_flex()
                .gap_4()
                .children([false, true].into_iter().map(|pan| {
                    let value = if pan {
                        mix.pan[i] as i32
                    } else {
                        mix.levels[i] as i32
                    };
                    let label = if pan { "声像" } else { "音量" };
                    let display = if !pan {
                        format!("{value}%")
                    } else if value == 0 {
                        "居中".into()
                    } else {
                        format!("{} {}", if value < 0 { "左" } else { "右" }, value.abs())
                    };
                    let desktop = owner.clone();
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            h_flex()
                                .justify_between()
                                .text_sm()
                                .text_color(cx.theme().colors.fg_muted)
                                .child(label)
                                .child(display),
                        )
                        .child(
                            Slider::new((if pan { "pan" } else { "level" }, i), value as f64)
                                .range(if pan { -100. } else { 0. }, if pan { 100. } else { 150. })
                                .step(1.)
                                .label(format!("{name}{label}"))
                                .on_change(move |v, _, cx| {
                                    let _ = desktop.update(cx, |this, cx| {
                                        this.change_mix(cx, |m| {
                                            m.enabled = true;
                                            if pan {
                                                m.pan[i] = v.round() as i8;
                                            } else {
                                                m.levels[i] = v.round() as u8;
                                            }
                                        })
                                    });
                                }),
                        )
                }));
            body = body.child(
                v_flex()
                    .gap_1()
                    .pt_2()
                    .border_t_1()
                    .border_color(cx.theme().colors.border)
                    .child(header)
                    .child(sliders),
            );
        }
        let reset = owner.clone();
        Dialog::new("mix-dialog", "音效调节", move |_, cx| {
            let _ = owner.update(cx, |this, cx| {
                this.mixer_open = false;
                let mix = this.settings.multitrack;
                this.state.update_settings(|s| {
                    s.multitrack = mix;
                    s.spatial_audio_enabled = this.settings.spatial_audio_enabled;
                    s.spatial_audio_strength = this.settings.spatial_audio_strength;
                });
                cx.notify();
            });
        })
        .detail("拖动滑块即可试听，关闭面板自动保存。多轨音效实时估算声部，可能有串音。")
        .child(body)
        .action(move |_| {
            ActionButton::new("mix-reset", "恢复原声")
                .variant(ButtonVariant::Outline)
                .on_click(move |_, _, cx| {
                    let _ = reset.update(cx, |this, cx| {
                        this.preview_spatial(false, this.settings.spatial_audio_strength, cx);
                        this.change_mix(cx, |m| *m = Mix::default());
                    });
                })
        })
        .action(|close| {
            ActionButton::new("mix-done", "完成")
                .primary()
                .on_click(move |_, w, cx| close(w, cx))
        })
    }
}
