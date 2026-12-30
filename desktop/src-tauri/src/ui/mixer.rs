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

    pub(super) fn mixer_dialog(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        let toggle = owner.clone();
        let mix = self.settings.multitrack;
        let mut body =
            v_flex()
                .gap_3()
                .text_color(cx.theme().colors.fg)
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
        Dialog::new("mix-dialog", "多轨音效", move |_, cx| {
            let _ = owner.update(cx, |this, cx| {
                this.mixer_open = false;
                let mix = this.settings.multitrack;
                this.state.update_settings(|s| s.multitrack = mix);
                cx.notify();
            });
        })
        .detail("从单声道或立体声实时估算声部，可能有串音。调整即试听，关闭面板后自动保存。")
        .child(body)
        .action(move |_| {
            ActionButton::new("mix-reset", "恢复原声")
                .variant(ButtonVariant::Outline)
                .on_click(move |_, _, cx| {
                    let _ =
                        reset.update(cx, |this, cx| this.change_mix(cx, |m| *m = Mix::default()));
                })
        })
        .action(|close| {
            ActionButton::new("mix-done", "完成")
                .primary()
                .on_click(move |_, w, cx| close(w, cx))
        })
    }
}
