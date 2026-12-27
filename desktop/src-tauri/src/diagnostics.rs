use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use crate::settings::AppSettings;

const MAX_BYTES: u64 = 512 * 1024;
static WRITE_LOCK: Mutex<()> = Mutex::new(());

fn path() -> io::Result<PathBuf> {
    AppSettings::path()
        .map(|p| p.with_file_name("logs").join("WCMusic.log"))
        .ok_or_else(|| io::Error::other("找不到本机日志目录"))
}

fn append(path: &Path, event: &str) -> io::Result<()> {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    fs::create_dir_all(path.parent().unwrap())?;
    if fs::metadata(path).is_ok_and(|m| m.len() >= MAX_BYTES) {
        fs::rename(path, path.with_extension("previous.log"))?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    writeln!(file, "{now} [{}] {event}", crate::VERSION)
}

// 只记录操作阶段和状态，避免写入歌曲地址、脚本及用户输入。
pub fn record(event: &str) {
    if let Err(error) = path().and_then(|path| append(&path, event)) {
        eprintln!("写入日志失败：{error}");
    }
}

pub fn reveal() -> io::Result<()> {
    let path = path()?;
    append(&path, "打开日志目录")?;
    Command::new("explorer.exe")
        .arg("/select,")
        .arg(path)
        .spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_and_keeps_the_current_file_selectable() {
        let dir = std::env::temp_dir().join(format!("wc logs {}", fastrand::u64(..)));
        let path = dir.join("WCMusic.log");
        append(&path, "启动").unwrap();
        for event in ["首次轮转", "再次轮转"] {
            OpenOptions::new()
                .write(true)
                .open(&path)
                .unwrap()
                .set_len(MAX_BYTES)
                .unwrap();
            append(&path, event).unwrap();
            assert!(fs::read_to_string(&path).unwrap().contains(event));
            assert_eq!(
                fs::metadata(path.with_extension("previous.log"))
                    .unwrap()
                    .len(),
                MAX_BYTES
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
