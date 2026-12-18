use cpui::Ui;

use crate::playback::PlaybackSnapshot;
use crate::settings::PlaybackMode;

pub(super) enum PlayerAction {
    Toggle,
    Previous,
    Next,
    Seek(u64),
    Volume(f32),
    OpenDetails,
    ToggleFavorite,
    CyclePlaybackMode,
    ToggleLyrics,
    ToggleLyricsLock,
}

pub(super) fn render(
    ui: &mut Ui<'_>,
    snapshot: &PlaybackSnapshot,
    volume: &mut f32,
    favorite: bool,
    playback_mode: PlaybackMode,
    lyrics_enabled: bool,
    lyrics_locked: bool,
) -> Option<PlayerAction> {
    let mut action = None;
    let track = snapshot.current.as_ref();
    let duration_ms = track.map_or(0, |track| track.duration_ms);
    let duration_seconds = duration_ms as f32 / 1_000.0;
    let mut position_seconds = snapshot.position_ms.min(duration_ms) as f32 / 1_000.0;
    let seek_enabled = track.is_some() && duration_ms > 0;
    let elapsed = format_time(snapshot.position_ms.min(duration_ms));
    let duration = format_time(duration_ms);

    ui.row()
        .w_fill()
        .h(92)
        .px(22)
        .gap(24)
        .items_center()
        .bg_surface()
        .bordered()
        .children(|ui| {
            ui.column().w(220).gap(4).children(|ui| {
                if let Some(track) = track {
                    ui.text(track.title.as_str()).text_size(15).truncate();
                    ui.text(track.artist.as_str()).text_sm().muted().truncate();
                } else {
                    ui.text("未播放歌曲").text_size(15).truncate();
                    ui.text("从列表中选择歌曲开始播放")
                        .text_sm()
                        .muted()
                        .truncate();
                }

                ui.row().gap(4).children(|ui| {
                    let disabled = track.is_none();
                    if ui
                        .button("详情")
                        .small()
                        .ghost()
                        .aria_label("打开歌曲详情")
                        .disabled(disabled)
                        .clicked()
                        && action.is_none()
                    {
                        action = Some(PlayerAction::OpenDetails);
                    }

                    if ui
                        .button(if favorite { "♥" } else { "♡" })
                        .small()
                        .when(favorite, |button| button.primary())
                        .when(!favorite, |button| button.ghost())
                        .aria_label(if favorite {
                            "取消收藏"
                        } else {
                            "收藏到当前收藏夹"
                        })
                        .disabled(disabled)
                        .clicked()
                        && action.is_none()
                    {
                        action = Some(PlayerAction::ToggleFavorite);
                    }
                });
            });

            ui.column().w_fill().gap(4).children(|ui| {
                ui.row().w_fill().justify_center().gap(10).children(|ui| {
                    let disabled = track.is_none();
                    if ui
                        .button("⏮")
                        .ghost()
                        .aria_label("上一首")
                        .disabled(disabled)
                        .clicked()
                        && action.is_none()
                    {
                        action = Some(PlayerAction::Previous);
                    }

                    let toggle_label = if snapshot.loading {
                        "…"
                    } else if snapshot.playing {
                        "⏸"
                    } else {
                        "▶"
                    };
                    if ui
                        .button(toggle_label)
                        .primary()
                        .large()
                        .aria_label("播放或暂停")
                        .disabled(disabled || snapshot.loading)
                        .clicked()
                        && action.is_none()
                    {
                        action = Some(PlayerAction::Toggle);
                    }

                    if ui
                        .button("⏭")
                        .ghost()
                        .aria_label("下一首")
                        .disabled(disabled)
                        .clicked()
                        && action.is_none()
                    {
                        action = Some(PlayerAction::Next);
                    }
                });

                ui.row()
                    .w_fill()
                    .items_center()
                    .gap(8)
                    .tabular_nums(true)
                    .children(|ui| {
                        ui.text(elapsed.as_str()).w(40).text_sm().muted();
                        if ui
                            .slider(&mut position_seconds, 0.0..=duration_seconds.max(1.0))
                            .w_fill()
                            .aria_label("播放进度")
                            .disabled(!seek_enabled)
                            .changed()
                            && action.is_none()
                        {
                            action = Some(PlayerAction::Seek(
                                (position_seconds * 1_000.0).round() as u64
                            ));
                        }
                        ui.text(duration.as_str()).w(40).text_sm().muted();
                    });
            });

            ui.column().w(208).gap(4).children(|ui| {
                ui.row().w_fill().justify_between().gap(4).children(|ui| {
                    let mode_label = match playback_mode {
                        PlaybackMode::Sequence => "顺序",
                        PlaybackMode::ListLoop => "列表循环",
                        PlaybackMode::Shuffle => "随机",
                        PlaybackMode::SingleLoop => "单曲循环",
                    };
                    if ui
                        .button(mode_label)
                        .small()
                        .ghost()
                        .aria_label(format!("播放模式：{}，点击切换", playback_mode.label()))
                        .clicked()
                        && action.is_none()
                    {
                        action = Some(PlayerAction::CyclePlaybackMode);
                    }

                    let lyrics_response = ui
                        .button(if lyrics_enabled {
                            if lyrics_locked {
                                "桌面歌词 🔒"
                            } else {
                                "桌面歌词 ↔"
                            }
                        } else {
                            "桌面歌词"
                        })
                        .small()
                        .when(lyrics_enabled && lyrics_locked, |button| button.primary())
                        .when(!lyrics_enabled || !lyrics_locked, |button| button.ghost())
                        .aria_label(match (lyrics_enabled, lyrics_locked) {
                            (true, true) => "桌面歌词已锁定，左键开关，右键解锁",
                            (true, false) => "桌面歌词可移动，左键开关，右键锁定",
                            (false, _) => "开启桌面歌词，右键切换锁定状态",
                        })
                        .response();
                    if lyrics_response.secondary_clicked() && action.is_none() {
                        action = Some(PlayerAction::ToggleLyricsLock);
                    } else if lyrics_response.clicked() && action.is_none() {
                        action = Some(PlayerAction::ToggleLyrics);
                    }
                });

                ui.row().gap(8).items_center().children(|ui| {
                    ui.text("音量").text_sm().muted();
                    if ui
                        .slider(volume, 0.0..=1.0)
                        .w_fill()
                        .aria_label("音量")
                        .changed()
                        && action.is_none()
                    {
                        action = Some(PlayerAction::Volume(*volume));
                    }
                });
            });
        });

    action
}

fn format_time(milliseconds: u64) -> String {
    let seconds = milliseconds / 1_000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
