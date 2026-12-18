use cpui::{Align, CursorIcon, Ui};
use wcmusic_core::Track;

use crate::settings::SavedTrack;

const TRACK_INDEX_COLUMN_WIDTH: f32 = 28.0;
const TRACK_ALBUM_COLUMN_WIDTH: f32 = 160.0;
const TRACK_DURATION_COLUMN_WIDTH: f32 = 44.0;
const TRACK_ROW_HEIGHT: f32 = 52.0;
const PLAYLIST_FOLDERS: [&str; 4] = ["我的收藏", "试听列表", "最近播放", "通勤"];

pub(super) enum TrackAction {
    Play(usize),
    PlayNext(usize),
    ToggleFavorite(usize),
    AddToFolder(usize, String),
}

pub(super) fn render(
    ui: &mut Ui<'_>,
    tracks: &[Track],
    favorite_folder: &str,
    saved_tracks: &[SavedTrack],
) -> Option<TrackAction> {
    let theme = ui.theme();
    let mut action = None;

    ui.column().w_fill().h_fill().children(|ui| {
        ui.row()
            .w_fill()
            .h(30)
            .items_center()
            .gap(8)
            .px(4)
            .children(|ui| {
                ui.text("").w(TRACK_INDEX_COLUMN_WIDTH);
                ui.text("歌曲").w_fill().text_sm().muted();
                ui.text("专辑")
                    .w(TRACK_ALBUM_COLUMN_WIDTH)
                    .text_sm()
                    .muted();
                ui.text("时长")
                    .w(TRACK_DURATION_COLUMN_WIDTH)
                    .text_align(Align::End)
                    .text_sm()
                    .muted();
            });

        ui.row().w_fill().h(1).bg(theme.border).children(|_| {});

        ui.scroll().w_fill().h_fill().children(|ui| {
            for (index, track) in tracks.iter().enumerate() {
                let key = format!("{:?}-{}", track.source, track.id);
                let (_, response) = ui.key(key, |ui| {
                    ui.row()
                        .w_fill()
                        .h(TRACK_ROW_HEIGHT)
                        .items_center()
                        .gap(8)
                        .px(4)
                        .hover(|style| style.bg(theme.muted))
                        .children_with_response(|ui| {
                            ui.text(format_args!("{:02}", index + 1))
                                .w(TRACK_INDEX_COLUMN_WIDTH)
                                .text_sm()
                                .muted();

                            ui.column().w_fill().min_w(0).gap(1).children(|ui| {
                                ui.text(&track.title).w_fill().truncate();
                                ui.text(&track.artist).w_fill().truncate().text_sm().muted();
                            });

                            ui.text(&track.album)
                                .w(TRACK_ALBUM_COLUMN_WIDTH)
                                .truncate()
                                .text_sm()
                                .muted();

                            ui.text(format_time(track.duration_ms))
                                .w(TRACK_DURATION_COLUMN_WIDTH)
                                .text_align(Align::End)
                                .text_sm()
                                .muted();
                        })
                });

                if response.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if response.clicked() {
                    action = Some(TrackAction::Play(index));
                }

                let is_favorite = saved_tracks
                    .iter()
                    .any(|saved| saved.matches(favorite_folder, track));
                let menu_action = ui.context_menu(&response).children(|ui| {
                    if ui.menu_item("播放").clicked() {
                        return Some(TrackAction::Play(index));
                    }
                    if ui.menu_item("下一首播放").clicked() {
                        return Some(TrackAction::PlayNext(index));
                    }

                    if let Some(Some(folder)) = ui.submenu("添加到收藏夹…").children(|ui| {
                        for folder in PLAYLIST_FOLDERS {
                            let already_saved = saved_tracks
                                .iter()
                                .any(|saved| saved.matches(folder, track));
                            if ui.menu_item(folder).disabled(already_saved).clicked() {
                                return Some(folder.to_owned());
                            }
                        }
                        None
                    }) {
                        return Some(TrackAction::AddToFolder(index, folder));
                    }

                    ui.menu_separator();
                    if ui
                        .menu_item(if is_favorite {
                            "取消收藏"
                        } else {
                            "收藏到当前收藏夹"
                        })
                        .clicked()
                    {
                        return Some(TrackAction::ToggleFavorite(index));
                    }
                    if ui.menu_item("复制歌曲名").clicked() {
                        ui.copy_text(track.title.as_str());
                    }
                    None
                });
                if let Some(Some(menu_action)) = menu_action {
                    action = Some(menu_action);
                }

                ui.row().w_fill().h(1).bg(theme.border).children(|_| {});
            }
        });
    });

    action
}

fn format_time(milliseconds: u64) -> String {
    let total_seconds = milliseconds / 1000;
    format!("{}:{:02}", total_seconds / 60, total_seconds % 60)
}
