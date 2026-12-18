//! WCMusic 原生 Windows 客户端。CPUI 界面直接调用 Rust 服务。

mod audio;
mod cpui_frontend;
mod hotkey;
mod lyrics;
mod online;
mod playback;
mod settings;
mod source;
mod state;
mod update;

pub(crate) const VERSION: &str = env!("WCMUSIC_VERSION");

pub fn run() {
    cpui_frontend::run(std::sync::Arc::new(state::AppState::load()));
}
