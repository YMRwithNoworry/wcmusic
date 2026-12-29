use super::*;
use crate::network::call;
use serde_json::{Value, json};
use wcmusic_core::dav::{Entry, Mount};

pub(super) struct Library {
    mounts: Vec<Mount>,
    inputs: Vec<Entity<TextInput>>,
    edit: Option<String>,
    openlist: bool,
    enrich: bool,
    selected: String,
    path: String,
    files: Vec<Entry>,
    tracks: Vec<Track>,
    index: bool,
    query: String,
    busy: bool,
    scanning: bool,
    message: String,
    confirm: bool,
}
impl Library {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Desktop>) -> Self {
        let inputs = [
            "名称",
            "服务器地址 https://…",
            "用户名",
            "密码（编辑时请重新输入）",
            "根目录 /",
            "搜索标题、歌手或专辑",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, h)| {
            cx.new(|cx| {
                let input = TextInput::new(window, cx).placeholder(h);
                if i == 3 { input.masked() } else { input }
            })
        })
        .collect();
        let mounts = call(json!({"op":"mounts"}))
            .ok()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        Self {
            mounts,
            inputs,
            edit: None,
            openlist: false,
            enrich: false,
            selected: String::new(),
            path: String::new(),
            files: vec![],
            tracks: vec![],
            index: false,
            query: String::new(),
            busy: false,
            scanning: false,
            message: String::new(),
            confirm: false,
        }
    }
}
impl Desktop {
    fn dav_edit(&mut self, m: Option<Mount>, cx: &mut Context<Self>) {
        let d = &mut self.dav;
        let Some(id) = m
            .as_ref()
            .map(|m| m.id.clone())
            .or_else(|| call(json!({"op":"new"})).ok()?.as_str().map(str::to_owned))
        else {
            return;
        };
        d.edit = Some(id);
        d.openlist = m.as_ref().is_some_and(|m| m.openlist);
        d.enrich = m.as_ref().is_some_and(|m| m.enrich);
        let fields = m
            .map(|m| [m.name, m.server, m.user, String::new(), m.root])
            .unwrap_or_default();
        for (i, value) in fields.into_iter().enumerate() {
            d.inputs[i].update(cx, |v, cx| v.set_text(value, cx));
        }
        d.confirm = false;
        d.message.clear();
        cx.notify();
    }
    fn dav_run(&mut self, op: &'static str, id: String, path: String, cx: &mut Context<Self>) {
        let d = &mut self.dav;
        if d.busy {
            return;
        }
        let mut req = json!({"op":op,"id":id,"path":path});
        if matches!(op, "save" | "test") {
            let val = |i: usize| d.inputs[i].read(cx).text().to_owned();
            req["mount"] = json!({"id":id,"name":val(0),"server":val(1),"user":val(2),"root":val(4),"openlist":d.openlist,"enrich":d.enrich});
            req["password"] = json!(val(3));
        }
        d.busy = true;
        d.message = "连接中…".into();
        d.scanning = op == "scan";
        if d.scanning {
            let mount = id.clone();
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(400))
                        .await;
                    if !this
                        .update(cx, |this, cx| {
                            if !this.dav.scanning {
                                return false;
                            }
                            if let Ok(count) = call(json!({"op":"progress","id":mount})) {
                                this.dav.message = format!("已扫描 {count} 首");
                                cx.notify();
                            }
                            true
                        })
                        .unwrap_or(false)
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        cx.spawn(async move |this, cx| {
            let key = id.clone();
            let result = cx
                .background_spawn(async move {
                    let data = call(req)?;
                    match op {
                        "save" | "delete" => call(json!({"op":"mounts"})),
                        "scan" => call(json!({"op":"tracks","id":key})),
                        _ => Ok::<Value, String>(data),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let d = &mut this.dav;
                d.busy = false;
                d.scanning = false;
                d.message.clear();
                match result {
                    Err(e) => d.message = e,
                    Ok(data) => match op {
                        "test" => d.message = "连接成功".into(),
                        "save" | "delete" => {
                            d.edit = None;
                            d.mounts = serde_json::from_value(data).unwrap_or_default();
                            d.inputs[3].update(cx, |v, cx| v.set_text("", cx));
                            d.files.clear();
                            d.tracks.clear();
                            d.selected.clear();
                        }
                        "list" => {
                            d.selected = id;
                            d.path = path;
                            d.index = false;
                            d.files = serde_json::from_value(data).unwrap_or_default();
                        }
                        _ => {
                            d.selected = id;
                            d.index = true;
                            d.tracks = serde_json::from_value(data).unwrap_or_default();
                            d.message = format!("已入库 {} 首", d.tracks.len());
                        }
                    },
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn render_network(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let d = &self.dav;
        let id = d.selected.clone();
        let action =
            |label: &'static str,
             op: &'static str,
             id: String,
             path: String,
             cx: &mut Context<Self>| {
                Button::new(format!("dav-{op}-{id}-{path}-{label}"))
                    .label(label)
                    .disabled(d.busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.dav_run(op, id.clone(), path.clone(), cx)
                    }))
            };
        let mut view = v_flex().gap_3().child(
            h_flex()
                .gap_3()
                .child(div().text_lg().child("网络曲库"))
                .child(d.message.clone()),
        );
        let back = Button::new("dav-back")
            .label("返回挂载列表")
            .disabled(d.busy)
            .on_click(cx.listener(|this, _, _, cx| {
                let d = &mut this.dav;
                d.selected.clear();
                d.edit = None;
                d.message.clear();
                d.inputs[3].update(cx, |v, cx| v.set_text("", cx));
                cx.notify();
            }));
        if let Some(key) = &d.edit {
            view = view
                .children(d.inputs.iter().take(5).map(Input::new))
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("dav-open")
                                .label(if d.openlist {
                                    "OpenList / AList · /dav"
                                } else {
                                    "标准 WebDAV / NAS"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.dav.openlist = !this.dav.openlist;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("dav-enrich")
                                .label(if d.enrich {
                                    "在线补全歌曲信息 · 开"
                                } else {
                                    "在线补全歌曲信息 · 关"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.dav.enrich = !this.dav.enrich;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(back)
                        .child(action("测试连接", "test", key.clone(), String::new(), cx))
                        .child(action("保存", "save", key.clone(), String::new(), cx)),
                );
            if d.mounts.iter().any(|m| &m.id == key) {
                view =
                    if d.confirm {
                        view.child(action(
                            "确认移除本地索引与凭据",
                            "delete",
                            key.clone(),
                            String::new(),
                            cx,
                        ))
                    } else {
                        view.child(Button::new("dav-delete").label("移除挂载").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.dav.confirm = true;
                                cx.notify();
                            }),
                        ))
                    };
            }
        } else if id.is_empty() {
            view = view.child(
                Button::new("dav-add")
                    .label("添加 WebDAV / OpenList")
                    .on_click(cx.listener(|this, _, _, cx| this.dav_edit(None, cx))),
            );
            for m in &d.mounts {
                let m = m.clone();
                view = view.child(
                    h_flex()
                        .gap_3()
                        .child(div().flex_1().child(m.name.clone()))
                        .child(action("浏览", "list", m.id.clone(), String::new(), cx))
                        .child(action("已入库", "tracks", m.id.clone(), String::new(), cx))
                        .child(
                            Button::new(format!("dav-edit-{}", m.id))
                                .label("编辑")
                                .disabled(d.busy)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.dav_edit(Some(m.clone()), cx)
                                })),
                        ),
                );
            }
        } else {
            let mut bar = h_flex().gap_2().child(back).child(action(
                "刷新",
                "list",
                id.clone(),
                d.path.clone(),
                cx,
            ));
            if d.scanning {
                bar = bar.child(
                    Button::new("dav-cancel")
                        .label("取消扫描")
                        .on_click(cx.listener(|this, _, _, _| {
                            let _ = call(json!({"op":"cancel","id":this.dav.selected}));
                        })),
                )
            } else if !d.index {
                bar = bar
                    .child(action("扫描此目录", "scan", id.clone(), d.path.clone(), cx))
                    .child(action("已入库", "tracks", id.clone(), String::new(), cx));
                if !d.path.is_empty() {
                    bar = bar.child(action(
                        "上级",
                        "list",
                        id.clone(),
                        d.path.rsplit_once('/').map_or("", |x| x.0).into(),
                        cx,
                    ));
                }
            }
            view = view.child(bar);
            if d.index {
                view = view.child(
                    h_flex()
                        .gap_2()
                        .child(div().flex_1().child(Input::new(&d.inputs[5])))
                        .child(
                            Button::new("dav-search")
                                .label("搜索")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.dav.query =
                                        this.dav.inputs[5].read(cx).text().to_lowercase();
                                    cx.notify();
                                })),
                        ),
                );
                let tracks = d
                    .tracks
                    .iter()
                    .filter(|t| {
                        format!("{} {} {}", t.title, t.artist, t.album)
                            .to_lowercase()
                            .contains(&d.query)
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                view = view.children(self.track_rows(&tracks, "dav-index", cx));
            } else {
                view = view.child(format!("/{}", d.path));
                let queue: Arc<[Track]> = d.files.iter().filter_map(|e| e.track.clone()).collect();
                let mut index = 0;
                for f in &d.files {
                    let mut row = h_flex()
                        .gap_2()
                        .child(div().flex_1().truncate().child(f.name.clone()));
                    if f.dir {
                        row = row.child(action("打开", "list", id.clone(), f.path.clone(), cx))
                    } else {
                        row = row.child(div().text_sm().child(format!(
                            "{} · {} B · {}",
                            f.name.rsplit('.').next().unwrap_or(""),
                            f.size,
                            f.modified
                        )));
                        if f.track.is_some() {
                            let q = queue.clone();
                            let i = index;
                            index += 1;
                            row = row.child(
                                Button::new(format!("dav-play-{i}")).label("播放").on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.play_tracks(q.clone(), i, cx)
                                    }),
                                ),
                            );
                        }
                    }
                    view = view.child(row);
                }
            }
        }
        view
    }
}
