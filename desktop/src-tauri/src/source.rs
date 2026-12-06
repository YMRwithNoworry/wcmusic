//! 音源脚本：内置音源、导入的音源库、整曲地址解析。
//!
//! 内置音源随程序打包，导入的音源保存在用户配置目录中。

use std::path::{Path, PathBuf};

use wcmusic_core::{
    SourceEnvironment, TrackSource, resolve_source_url_with_proxy, validate_source_script,
};

/// 内置音源（应用内置的同一份脚本）。
pub fn built_in_script() -> &'static str {
    include_str!("../../../assets/sources/yuxi_final_source.js")
}

/// 额外打包的洛雪音源；播放时与原内置脚本一起参与“内部音乐”聚合。
const BUNDLED_SOURCES: [&str; 29] = [
    include_str!("../../../assets/sources/v261202/一般/非常刀 v5.js"),
    include_str!("../../../assets/sources/v261202/一般/幻音音源 v3.js"),
    include_str!("../../../assets/sources/v261202/一般/杰翔聚合音源V2.3.0（QQ用不了）.js"),
    include_str!("../../../assets/sources/v261202/一般/聚合API接口 (CF) v3.js"),
    include_str!("../../../assets/sources/v261202/一般/念心音源 v1.0.2.js"),
    include_str!(
        "../../../assets/sources/v261202/一般/轻量音源_多源并行（酷我哇网易云无损+其他mp3）.js"
    ),
    include_str!("../../../assets/sources/v261202/一般/全豆要-聚合音源-V4.1（酷狗挂了）.js"),
    include_str!("../../../assets/sources/v261202/一般/收集の聚合接口.js"),
    include_str!("../../../assets/sources/v261202/一般/溯音音源_v1.js"),
    include_str!("../../../assets/sources/v261202/一般/统一音乐源.js"),
    include_str!("../../../assets/sources/v261202/一般/稳定版音源 v1.0.3.js"),
    include_str!("../../../assets/sources/v261202/一般/西瓜聚合.js"),
    include_str!("../../../assets/sources/v261202/一般/屿溪终章修复V1.js"),
    include_str!("../../../assets/sources/v261202/一般/aya音源v1.0.2（QQ无法下载）.js"),
    include_str!("../../../assets/sources/v261202/一般/fish-music1.9.0.js"),
    include_str!("../../../assets/sources/v261202/一般/gdstudio音乐源 v1.0.1（仅支持网易）.js"),
    include_str!("../../../assets/sources/v261202/一般/Huibq v1.2.0.js"),
    include_str!("../../../assets/sources/v261202/一般/HYWmusic_公益版V1.2.0.js"),
    include_str!("../../../assets/sources/v261202/一般/lx-玉宁熙1.2.5.js"),
    include_str!("../../../assets/sources/v261202/一般/stellarwave-v0.0.14.js"),
    include_str!("../../../assets/sources/v261202/一般/stellarwave-v4.0.2.js"),
    include_str!("../../../assets/sources/v261202/优质/安妮独家音源 v5.js"),
    include_str!("../../../assets/sources/v261202/优质/独家音源-v8.js"),
    include_str!("../../../assets/sources/v261202/优质/回避聚合V0.0.1.js"),
    include_str!("../../../assets/sources/v261202/优质/裤佬SVIP音源(二改整合版) v3.1.0.js"),
    include_str!("../../../assets/sources/v261202/优质/墨澜音乐源v2.4.0.js"),
    include_str!("../../../assets/sources/v261202/优质/栖弦Dev1.1.2蛊.js"),
    include_str!("../../../assets/sources/v261202/优质/星海音乐源 v3.2.22.js"),
    include_str!("../../../assets/sources/v261202/优质/HelloWorld音源(中秋快乐).js"),
];

/// 平台代号：只有这四个平台能解析整曲地址。
pub fn source_key(source: TrackSource) -> Option<&'static str> {
    match source {
        TrackSource::Kw => Some("kw"),
        TrackSource::Kg => Some("kg"),
        TrackSource::Tx => Some("tx"),
        TrackSource::Wy => Some("wy"),
        _ => None,
    }
}

/// 三档音质对应的解析参数。
pub const QUALITIES: [&str; 3] = ["128k", "320k", "flac"];

/// 用音源脚本解析整曲地址。
pub fn resolve_url(
    script: &str,
    source_key: &str,
    song_id: &str,
    quality: &str,
    use_proxy: bool,
) -> Result<String, String> {
    resolve_source_url_with_proxy(
        script,
        SourceEnvironment::Desktop,
        source_key,
        song_id,
        quality,
        use_proxy,
    )
    .map_err(|error| error.to_string())
}

/// 音源的稳定标识。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SourceId {
    /// 原有的屿溪默认音源。
    #[default]
    Default,
    /// 已导入的脚本。
    Imported(u64),
}

impl SourceId {
    pub fn is_removable(self) -> bool {
        matches!(self, Self::Imported(_))
    }

    pub fn ui_key(self) -> String {
        match self {
            Self::Default => "default".to_owned(),
            Self::Imported(id) => format!("imported-{id}"),
        }
    }
}

/// 一个已导入的音源。
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct ImportedSource {
    pub id: u64,
    pub name: String,
    pub script: String,
    /// 脚本声明的平台能力（导入时校验得到）。
    pub capabilities: Vec<String>,
}

/// 音源列表里的一项（给前端渲染）。
#[derive(serde::Serialize)]
pub struct SourceView {
    pub id: SourceId,
    pub category: Option<String>,
    pub name: String,
    pub active: bool,
    /// 脚本声明的平台能力（内置音源没有 manifest，留空）。
    pub capabilities: Vec<String>,
}

/// 音源库：内置音源 + 持久化导入的音源，记录当前生效的那一个。
pub struct SourceStore {
    imported: Vec<ImportedSource>,
    next_imported_id: u64,
    active: SourceId,
    storage_path: Option<PathBuf>,
}

impl Default for SourceStore {
    fn default() -> Self {
        Self {
            imported: Vec::new(),
            next_imported_id: 0,
            active: SourceId::Default,
            storage_path: None,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct PersistedSourceStore {
    imported: Vec<PersistedImportedSource>,
    next_imported_id: u64,
}

impl Default for PersistedSourceStore {
    fn default() -> Self {
        Self {
            imported: Vec::new(),
            next_imported_id: 0,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PersistedImportedSource {
    id: u64,
    name: String,
    script: String,
}

impl SourceStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// 启动时恢复导入音源，默认使用内部音乐。
    pub fn load() -> Self {
        let Some(path) = persisted_path() else {
            eprintln!("无法确定音源保存目录，导入音源不会跨重启保留");
            return Self::new();
        };
        Self::load_from(path)
    }

    fn load_from(path: PathBuf) -> Self {
        let mut store = Self {
            storage_path: Some(path.clone()),
            ..Self::new()
        };
        let data = match std::fs::read_to_string(&path) {
            Ok(data) => data,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return store,
            Err(error) => {
                eprintln!("读取已导入音源失败：{error}");
                return store;
            }
        };
        let persisted: PersistedSourceStore = match serde_json::from_str(&data) {
            Ok(persisted) => persisted,
            Err(error) => {
                eprintln!("解析已导入音源失败：{error}");
                return store;
            }
        };

        let mut seen_ids = std::collections::HashSet::new();
        for source in persisted.imported {
            if !seen_ids.insert(source.id) {
                eprintln!("忽略重复的导入音源 ID：{}", source.id);
                continue;
            }
            let Ok(manifest) = validate_source_script(&source.script, SourceEnvironment::Desktop)
            else {
                eprintln!("忽略无法验证的已导入音源：{}", source.name);
                continue;
            };
            let capabilities = manifest
                .sources
                .iter()
                .map(|source| source.name.clone())
                .collect();
            store.imported.push(ImportedSource {
                id: source.id,
                name: source.name,
                script: source.script,
                capabilities,
            });
        }
        store.next_imported_id = persisted.next_imported_id.max(
            store
                .imported
                .iter()
                .map(|source| source.id.saturating_add(1))
                .max()
                .unwrap_or(0),
        );
        store
    }

    fn save(&self) -> Result<(), String> {
        let Some(path) = &self.storage_path else {
            return Ok(());
        };
        let parent = path.parent().ok_or_else(|| "音源保存路径无效".to_owned())?;
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("创建音源保存目录失败：{error}"))?;
        let persisted = PersistedSourceStore {
            imported: self
                .imported
                .iter()
                .map(|source| PersistedImportedSource {
                    id: source.id,
                    name: source.name.clone(),
                    script: source.script.clone(),
                })
                .collect(),
            next_imported_id: self.next_imported_id,
        };
        let json = serde_json::to_vec_pretty(&persisted)
            .map_err(|error| format!("序列化导入音源失败：{error}"))?;
        let temporary_path = path.with_extension(format!("json.tmp-{}", std::process::id()));
        std::fs::write(&temporary_path, json)
            .map_err(|error| format!("写入导入音源失败：{error}"))?;
        if let Err(error) = replace_file(&temporary_path, path) {
            let _ = std::fs::remove_file(&temporary_path);
            return Err(format!("保存导入音源失败：{error}"));
        }
        Ok(())
    }

    /// 返回当前音源库的脚本快照，供后台并发解析使用。
    ///
    /// 脚本会被复制到拥有所有权的 `String` 中，异步任务因此不需要持有音源库锁。
    pub fn scripts(&self) -> Vec<String> {
        let mut scripts = self.built_in_scripts();
        scripts.extend(self.imported.iter().map(|source| source.script.clone()));
        scripts
    }

    /// 根据当前选择生成播放脚本快照及是否并发聚合。
    ///
    /// 选择“内部音乐”时只聚合随软件打包的脚本。全局聚合开关会额外纳入导入音源。
    pub fn playback_sources(&self, aggregate_sources: bool) -> (Vec<String>, bool) {
        if aggregate_sources {
            return (self.scripts(), true);
        }

        match self.active {
            SourceId::Default => (self.built_in_scripts(), true),
            SourceId::Imported(id) => {
                let script = self
                    .imported
                    .iter()
                    .find(|source| source.id == id)
                    .map(|source| source.script.clone())
                    .unwrap_or_else(|| built_in_script().to_owned());
                (vec![script], false)
            }
        }
    }

    fn built_in_scripts(&self) -> Vec<String> {
        let mut scripts = Vec::with_capacity(BUNDLED_SOURCES.len() + 1);
        scripts.push(built_in_script().to_owned());
        scripts.extend(BUNDLED_SOURCES.iter().map(|script| (*script).to_owned()));
        scripts
    }

    /// 列表：一个合并的内置音源和用户导入音源。
    pub fn list(&self) -> Vec<SourceView> {
        let mut views = vec![SourceView {
            id: SourceId::Default,
            category: None,
            name: "内部音乐".to_owned(),
            active: self.active == SourceId::Default,
            capabilities: Vec::new(),
        }];
        for source in &self.imported {
            let id = SourceId::Imported(source.id);
            views.push(SourceView {
                id,
                category: Some("导入".to_owned()),
                name: source.name.clone(),
                active: self.active == id,
                capabilities: source.capabilities.clone(),
            });
        }
        views
    }

    /// 导入并校验一个音源脚本；校验通过就存下并设为当前音源。
    pub fn import(&mut self, name: String, script: String) -> Result<SourceView, String> {
        let manifest = validate_source_script(&script, SourceEnvironment::Desktop)
            .map_err(|error| error.to_string())?;
        let capabilities = manifest
            .sources
            .iter()
            .map(|source| source.name.clone())
            .collect::<Vec<_>>();
        // 脚本自己声明的名字优先，没有就用文件名。
        let name = if manifest.metadata.name.trim().is_empty() {
            name
        } else {
            manifest.metadata.name.clone()
        };
        let id = self.next_imported_id;
        let next_imported_id = id
            .checked_add(1)
            .ok_or_else(|| "导入音源数量已达到上限".to_owned())?;
        self.imported.push(ImportedSource {
            id,
            name: name.clone(),
            script,
            capabilities: capabilities.clone(),
        });
        let previous_active = self.active;
        self.next_imported_id = next_imported_id;
        self.active = SourceId::Imported(id);
        if let Err(error) = self.save() {
            self.imported.pop();
            self.next_imported_id = id;
            self.active = previous_active;
            return Err(error);
        }
        Ok(SourceView {
            id: SourceId::Imported(id),
            category: Some("导入".to_owned()),
            name,
            active: true,
            capabilities,
        })
    }

    /// 删除一个导入的音源；内置音源不能删除。
    pub fn remove(&mut self, id: SourceId) -> Result<(), String> {
        let SourceId::Imported(imported_id) = id else {
            return Err("内置音源不可删除".to_owned());
        };
        let Some(index) = self
            .imported
            .iter()
            .position(|source| source.id == imported_id)
        else {
            return Err("音源不存在".to_owned());
        };
        let removed = self.imported.remove(index);
        let previous_active = self.active;
        if self.active == id {
            self.active = SourceId::Default;
        }
        if let Err(error) = self.save() {
            self.imported.insert(index, removed);
            self.active = previous_active;
            return Err(error);
        }
        Ok(())
    }

    /// 切换当前音源。
    pub fn select(&mut self, id: SourceId) -> Result<(), String> {
        let exists = match id {
            SourceId::Default => true,
            SourceId::Imported(id) => self.imported.iter().any(|source| source.id == id),
        };
        if !exists {
            return Err("音源不存在".to_owned());
        }
        let previous_active = self.active;
        self.active = id;
        if let Err(error) = self.save() {
            self.active = previous_active;
            return Err(error);
        }
        Ok(())
    }
}

fn persisted_path() -> Option<PathBuf> {
    #[cfg(windows)]
    let config_dir = std::env::var_os("APPDATA").map(PathBuf::from);

    #[cfg(not(windows))]
    let config_dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));

    config_dir.map(|dir| dir.join("wcmusic").join("sources.json"))
}

#[cfg(windows)]
fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };

    let source = source
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let destination = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let result = unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if result == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::rename(source, destination)
}

/// 从文件导入：读文本 → 校验 → 存下并设为当前音源。
pub fn import_from_path(store: &mut SourceStore, path: &str) -> Result<SourceView, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("读取音源文件失败：{error}"))?;
    let name = std::path::Path::new(path)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "导入的音源".to_owned());
    store.import(name, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_music_is_the_default_and_aggregates_embedded_scripts() {
        let store = SourceStore::new();
        let (scripts, aggregate) = store.playback_sources(false);
        assert!(aggregate);
        assert_eq!(scripts.len(), BUNDLED_SOURCES.len() + 1);
        assert_eq!(scripts[0], built_in_script());
        let list = store.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "内部音乐");
        assert!(list[0].active);
        assert_eq!(list[0].id, SourceId::Default);
    }

    #[test]
    fn all_bundled_scripts_are_included_in_internal_music() {
        let store = SourceStore::new();
        let (scripts, aggregate) = store.playback_sources(false);
        let list = store.list();

        assert_eq!(BUNDLED_SOURCES.len(), 29);
        assert_eq!(list.len(), 1);
        assert!(aggregate);
        assert_eq!(scripts.len(), 30);

        for script in BUNDLED_SOURCES {
            assert!(!script.is_empty(), "bundled script should be embedded");
            assert!(scripts.iter().any(|candidate| candidate == script));
        }
    }

    #[test]
    fn imported_sources_remain_individually_selectable() {
        let mut store = SourceStore::new();
        let imported = store
            .import("测试音源".to_owned(), built_in_script().to_owned())
            .expect("内置脚本应当能通过校验");

        store.select(SourceId::Default).expect("选择内部音乐");
        let (scripts, aggregate) = store.playback_sources(false);
        assert!(aggregate);
        assert_eq!(scripts.len(), 30);

        store.select(imported.id).expect("选择导入音源");
        let (scripts, aggregate) = store.playback_sources(false);
        assert!(!aggregate);
        assert_eq!(scripts, vec![built_in_script().to_owned()]);
    }

    #[test]
    fn aggregate_mode_includes_imported_sources_with_internal_music() {
        let mut store = SourceStore::new();
        store
            .import("测试音源".to_owned(), built_in_script().to_owned())
            .expect("内置脚本应当能通过校验");

        let (scripts, aggregate) = store.playback_sources(true);
        assert!(aggregate);
        assert_eq!(scripts.len(), 31);
    }

    #[test]
    fn internal_music_cannot_be_removed() {
        let mut store = SourceStore::new();
        assert!(store.remove(SourceId::Default).is_err());
        assert_eq!(store.list().len(), 1);
    }

    #[test]
    fn importing_a_script_activates_it_and_removing_falls_back() {
        let mut store = SourceStore::new();
        let view = store
            .import("测试音源".to_owned(), built_in_script().to_owned())
            .expect("内置脚本应当能通过校验");
        let id = view.id;
        assert!(view.active);
        assert_eq!(store.list().len(), 2);
        assert!(store.list().last().unwrap().active, "导入后应当切到新音源");

        store.select(SourceId::Default).expect("切回默认音源");
        assert!(store.list()[0].active);
        store.select(id).expect("切回导入的音源");
        assert!(store.list().last().unwrap().active);

        store.remove(id).expect("删除导入的音源");
        assert_eq!(store.list().len(), 1);
        assert!(store.list()[0].active, "删掉当前音源后退回内置");
    }

    #[test]
    fn selecting_a_missing_source_is_rejected() {
        let mut store = SourceStore::new();
        assert!(store.select(SourceId::Imported(u64::MAX)).is_err());
        assert!(store.remove(SourceId::Imported(u64::MAX)).is_err());
    }

    #[test]
    fn imported_sources_survive_reload_and_default_to_internal_music() {
        let directory = std::env::temp_dir().join(format!(
            "wcmusic-source-store-test-{}-{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        let path = directory.join("sources.json");
        let mut store = SourceStore {
            storage_path: Some(path.clone()),
            ..SourceStore::new()
        };
        let imported = store
            .import("测试音源".to_owned(), built_in_script().to_owned())
            .expect("音源应导入并保存");
        assert_eq!(store.active, imported.id);

        let persisted_json = std::fs::read_to_string(&path).expect("读取已保存音源");
        let mut persisted: serde_json::Value =
            serde_json::from_str(&persisted_json).expect("保存文件应是有效 JSON");
        assert!(persisted.get("active").is_none());
        persisted["active"] = serde_json::json!({"Imported": imported.id});
        std::fs::write(
            &path,
            serde_json::to_vec_pretty(&persisted).expect("序列化旧格式音源数据"),
        )
        .expect("写入旧格式音源数据");

        let loaded = SourceStore::load_from(path);
        let sources = loaded.list();
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[1].id, imported.id);
        assert_eq!(sources[1].name, imported.name);
        assert!(sources[0].active);
        assert!(!sources[1].active);
        assert_eq!(loaded.next_imported_id, 1);

        let (playback_scripts, aggregate) = loaded.playback_sources(false);
        assert!(aggregate);
        assert_eq!(playback_scripts.len(), BUNDLED_SOURCES.len() + 1);

        std::fs::remove_dir_all(directory).expect("清理测试目录");
    }

    #[test]
    fn removal_is_persisted_and_does_not_reuse_removed_ids() {
        let directory = std::env::temp_dir().join(format!(
            "wcmusic-source-remove-test-{}-{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        let path = directory.join("sources.json");
        let mut store = SourceStore {
            storage_path: Some(path.clone()),
            ..SourceStore::new()
        };
        let imported = store
            .import("测试音源".to_owned(), built_in_script().to_owned())
            .expect("音源应导入并保存");
        store.remove(imported.id).expect("删除应保存");

        let mut loaded = SourceStore::load_from(path);
        assert_eq!(loaded.list().len(), 1);
        let next = loaded
            .import("再次导入".to_owned(), built_in_script().to_owned())
            .expect("再次导入应成功");
        assert_eq!(next.id, SourceId::Imported(1));

        std::fs::remove_dir_all(directory).expect("清理测试目录");
    }
}
