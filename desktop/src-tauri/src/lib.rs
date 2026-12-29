//! WCMusic 原生 Windows 客户端。Ely GPUI 界面直接调用 Rust 服务。

mod audio;
mod network;
mod diagnostics;
mod hotkey;
mod local_music;
mod lyrics;
mod online;
mod playback;
mod settings;
mod source;
mod state;
mod ui;
mod update;

pub(crate) const VERSION: &str = env!("WCMUSIC_VERSION");

pub fn run() {
    use std::borrow::Cow;

    use ely_core::theme::Mode;
    use gpui::*;
    diagnostics::record("Windows 客户端启动");
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(location) = info.location() {
            let file = std::path::Path::new(location.file())
                .file_name()
                .unwrap_or_default();
            diagnostics::record(&format!(
                "异常退出或线程错误：{}:{}",
                file.to_string_lossy(),
                location.line()
            ));
        }
        previous_hook(info);
    }));
    // 让曲库和设置的读取与图形系统、字体初始化并行。
    let startup = std::thread::spawn(state::AppState::load);
    gpui_platform::application()
        .with_assets(ely_core::Assets)
        .run(move |cx| {
            ely_core::init(cx).expect("Ely 组件初始化失败");
            if let Err(error) = cx.text_system().add_fonts(vec![
                Cow::Borrowed(include_bytes!("../../../assets/fonts/MiSans-Regular.ttf")),
                Cow::Borrowed(include_bytes!("../../../assets/fonts/MiSans-Medium.ttf")),
                Cow::Borrowed(include_bytes!("../../../assets/fonts/MiSans-Semibold.ttf")),
                Cow::Borrowed(include_bytes!("../../../assets/fonts/MiSans-Bold.ttf")),
            ]) {
                eprintln!("注册 MiSans 字体失败：{error}");
            }
            cx.set_app_identity("com.wcmusic.desktop", "WCMusic");
            let state = std::sync::Arc::new(startup.join().expect("加载应用状态失败"));
            let settings = state.settings();
            let theme = if settings.dark_theme {
                Mode::Dark
            } else {
                Mode::Light
            };
            ui::apply_brand_theme(theme, cx);
            let mut options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("WCMusic".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                ..Default::default()
            };
            options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1180.), px(760.)),
                cx,
            )));
            options.window_min_size = Some(size(px(880.), px(560.)));
            cx.open_window(options, move |window, cx| {
                window.set_rem_size(px(16.));
                let platform = ui::Platform::new(state.clone(), window, cx);
                cx.new(|cx| ui::Desktop::new(state, settings, platform, window, cx))
            })
            .expect("WCMusic 主窗口创建失败");
            cx.activate(true);
            diagnostics::record("主窗口已创建");
        });
}
