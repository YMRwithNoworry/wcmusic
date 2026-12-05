//! 音源脚本：内置音源、导入的音源库、整曲地址解析。
//!
//! 内置音源与导入的音源库：导入的音源放在内存里（重启即失）。

use wcmusic_core::{
    SourceEnvironment, TrackSource, resolve_source_url_with_proxy, validate_source_script,
};

/// 内置音源（应用内置的同一份脚本）。
pub fn built_in_script() -> &'static str {
    include_str!("../../../assets/sources/yuxi_final_source.js")
}

/// 额外打包的洛雪音源；列表和脚本都在编译时嵌入，不会在启动时执行或校验。
struct BundledSource {
    id: &'static str,
    category: &'static str,
    name: &'static str,
    script: &'static str,
}

const BUNDLED_SOURCES: [BundledSource; 29] = [
    BundledSource {
        id: "一般/非常刀 v5.js",
        category: "一般",
        name: "非常刀 v5",
        script: include_str!("../../../assets/sources/v261202/一般/非常刀 v5.js"),
    },
    BundledSource {
        id: "一般/幻音音源 v3.js",
        category: "一般",
        name: "幻音音源 v3",
        script: include_str!("../../../assets/sources/v261202/一般/幻音音源 v3.js"),
    },
    BundledSource {
        id: "一般/杰翔聚合音源V2.3.0（QQ用不了）.js",
        category: "一般",
        name: "杰翔聚合音源V2.3.0（QQ用不了）",
        script: include_str!(
            "../../../assets/sources/v261202/一般/杰翔聚合音源V2.3.0（QQ用不了）.js"
        ),
    },
    BundledSource {
        id: "一般/聚合API接口 (CF) v3.js",
        category: "一般",
        name: "聚合API接口 (CF) v3",
        script: include_str!("../../../assets/sources/v261202/一般/聚合API接口 (CF) v3.js"),
    },
    BundledSource {
        id: "一般/念心音源 v1.0.2.js",
        category: "一般",
        name: "念心音源 v1.0.2",
        script: include_str!("../../../assets/sources/v261202/一般/念心音源 v1.0.2.js"),
    },
    BundledSource {
        id: "一般/轻量音源_多源并行（酷我哇网易云无损+其他mp3）.js",
        category: "一般",
        name: "轻量音源_多源并行（酷我哇网易云无损+其他mp3）",
        script: include_str!(
            "../../../assets/sources/v261202/一般/轻量音源_多源并行（酷我哇网易云无损+其他mp3）.js"
        ),
    },
    BundledSource {
        id: "一般/全豆要-聚合音源-V4.1（酷狗挂了）.js",
        category: "一般",
        name: "全豆要-聚合音源-V4.1（酷狗挂了）",
        script: include_str!(
            "../../../assets/sources/v261202/一般/全豆要-聚合音源-V4.1（酷狗挂了）.js"
        ),
    },
    BundledSource {
        id: "一般/收集の聚合接口.js",
        category: "一般",
        name: "收集の聚合接口",
        script: include_str!("../../../assets/sources/v261202/一般/收集の聚合接口.js"),
    },
    BundledSource {
        id: "一般/溯音音源_v1.js",
        category: "一般",
        name: "溯音音源_v1",
        script: include_str!("../../../assets/sources/v261202/一般/溯音音源_v1.js"),
    },
    BundledSource {
        id: "一般/统一音乐源.js",
        category: "一般",
        name: "统一音乐源",
        script: include_str!("../../../assets/sources/v261202/一般/统一音乐源.js"),
    },
    BundledSource {
        id: "一般/稳定版音源 v1.0.3.js",
        category: "一般",
        name: "稳定版音源 v1.0.3",
        script: include_str!("../../../assets/sources/v261202/一般/稳定版音源 v1.0.3.js"),
    },
    BundledSource {
        id: "一般/西瓜聚合.js",
        category: "一般",
        name: "西瓜聚合",
        script: include_str!("../../../assets/sources/v261202/一般/西瓜聚合.js"),
    },
    BundledSource {
        id: "一般/屿溪终章修复V1.js",
        category: "一般",
        name: "屿溪终章修复V1",
        script: include_str!("../../../assets/sources/v261202/一般/屿溪终章修复V1.js"),
    },
    BundledSource {
        id: "一般/aya音源v1.0.2（QQ无法下载）.js",
        category: "一般",
        name: "aya音源v1.0.2（QQ无法下载）",
        script: include_str!("../../../assets/sources/v261202/一般/aya音源v1.0.2（QQ无法下载）.js"),
    },
    BundledSource {
        id: "一般/fish-music1.9.0.js",
        category: "一般",
        name: "fish-music1.9.0",
        script: include_str!("../../../assets/sources/v261202/一般/fish-music1.9.0.js"),
    },
    BundledSource {
        id: "一般/gdstudio音乐源 v1.0.1（仅支持网易）.js",
        category: "一般",
        name: "gdstudio音乐源 v1.0.1（仅支持网易）",
        script: include_str!(
            "../../../assets/sources/v261202/一般/gdstudio音乐源 v1.0.1（仅支持网易）.js"
        ),
    },
    BundledSource {
        id: "一般/Huibq v1.2.0.js",
        category: "一般",
        name: "Huibq v1.2.0",
        script: include_str!("../../../assets/sources/v261202/一般/Huibq v1.2.0.js"),
    },
    BundledSource {
        id: "一般/HYWmusic_公益版V1.2.0.js",
        category: "一般",
        name: "HYWmusic_公益版V1.2.0",
        script: include_str!("../../../assets/sources/v261202/一般/HYWmusic_公益版V1.2.0.js"),
    },
    BundledSource {
        id: "一般/lx-玉宁熙1.2.5.js",
        category: "一般",
        name: "lx-玉宁熙1.2.5",
        script: include_str!("../../../assets/sources/v261202/一般/lx-玉宁熙1.2.5.js"),
    },
    BundledSource {
        id: "一般/stellarwave-v0.0.14.js",
        category: "一般",
        name: "stellarwave-v0.0.14",
        script: include_str!("../../../assets/sources/v261202/一般/stellarwave-v0.0.14.js"),
    },
    BundledSource {
        id: "一般/stellarwave-v4.0.2.js",
        category: "一般",
        name: "stellarwave-v4.0.2",
        script: include_str!("../../../assets/sources/v261202/一般/stellarwave-v4.0.2.js"),
    },
    BundledSource {
        id: "优质/安妮独家音源 v5.js",
        category: "优质",
        name: "安妮独家音源 v5",
        script: include_str!("../../../assets/sources/v261202/优质/安妮独家音源 v5.js"),
    },
    BundledSource {
        id: "优质/独家音源-v8.js",
        category: "优质",
        name: "独家音源-v8",
        script: include_str!("../../../assets/sources/v261202/优质/独家音源-v8.js"),
    },
    BundledSource {
        id: "优质/回避聚合V0.0.1.js",
        category: "优质",
        name: "回避聚合V0.0.1",
        script: include_str!("../../../assets/sources/v261202/优质/回避聚合V0.0.1.js"),
    },
    BundledSource {
        id: "优质/裤佬SVIP音源(二改整合版) v3.1.0.js",
        category: "优质",
        name: "裤佬SVIP音源(二改整合版) v3.1.0",
        script: include_str!(
            "../../../assets/sources/v261202/优质/裤佬SVIP音源(二改整合版) v3.1.0.js"
        ),
    },
    BundledSource {
        id: "优质/墨澜音乐源v2.4.0.js",
        category: "优质",
        name: "墨澜音乐源v2.4.0",
        script: include_str!("../../../assets/sources/v261202/优质/墨澜音乐源v2.4.0.js"),
    },
    BundledSource {
        id: "优质/栖弦Dev1.1.2蛊.js",
        category: "优质",
        name: "栖弦Dev1.1.2蛊",
        script: include_str!("../../../assets/sources/v261202/优质/栖弦Dev1.1.2蛊.js"),
    },
    BundledSource {
        id: "优质/星海音乐源 v3.2.22.js",
        category: "优质",
        name: "星海音乐源 v3.2.22",
        script: include_str!("../../../assets/sources/v261202/优质/星海音乐源 v3.2.22.js"),
    },
    BundledSource {
        id: "优质/HelloWorld音源(中秋快乐).js",
        category: "优质",
        name: "HelloWorld音源(中秋快乐)",
        script: include_str!("../../../assets/sources/v261202/优质/HelloWorld音源(中秋快乐).js"),
    },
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub enum SourceId {
    /// 原有的屿溪默认音源。
    #[default]
    Default,
    /// 编译进应用的脚本，以相对路径区分。
    Bundled(&'static str),
    /// 本次运行期间导入的脚本。
    Imported(u64),
}

impl SourceId {
    pub fn is_removable(self) -> bool {
        matches!(self, Self::Imported(_))
    }

    pub fn ui_key(self) -> String {
        match self {
            Self::Default => "default".to_owned(),
            Self::Bundled(path) => format!("bundled-{path}"),
            Self::Imported(id) => format!("imported-{id}"),
        }
    }
}

/// 一个已导入的音源。
#[derive(Clone, serde::Serialize)]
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

/// 音源库：内置音源 + 导入的音源，记录当前生效的那一个。
///
/// 音源库：导入的音源只放内存，重启即失。
#[derive(Default)]
pub struct SourceStore {
    imported: Vec<ImportedSource>,
    next_imported_id: u64,
    active: SourceId,
}

impl SourceStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// 当前生效的脚本。
    pub fn active_script(&self) -> &str {
        match self.active {
            SourceId::Default => built_in_script(),
            SourceId::Bundled(id) => bundled_source(id)
                .map(|source| source.script)
                .unwrap_or_else(built_in_script),
            SourceId::Imported(id) => match self.imported.iter().find(|source| source.id == id) {
                Some(source) => source.script.as_str(),
                None => built_in_script(),
            },
        }
    }

    /// 返回当前音源库的脚本快照，供后台并发解析使用。
    ///
    /// 脚本会被复制到拥有所有权的 `String` 中，异步任务因此不需要持有音源库锁。
    pub fn scripts(&self) -> Vec<String> {
        let mut scripts = Vec::with_capacity(BUNDLED_SOURCES.len() + self.imported.len() + 1);
        scripts.push(built_in_script().to_owned());
        scripts.extend(
            BUNDLED_SOURCES
                .iter()
                .map(|source| source.script.to_owned()),
        );
        scripts.extend(self.imported.iter().map(|source| source.script.clone()));
        scripts
    }

    /// 列表：原有默认音源、打包音源、用户导入音源。
    pub fn list(&self) -> Vec<SourceView> {
        let mut views = vec![SourceView {
            id: SourceId::Default,
            category: Some("默认".to_owned()),
            name: "内置音源（屿溪-终章）".to_owned(),
            active: self.active == SourceId::Default,
            capabilities: Vec::new(),
        }];
        for source in &BUNDLED_SOURCES {
            let id = SourceId::Bundled(source.id);
            views.push(SourceView {
                id,
                category: Some(source.category.to_owned()),
                name: source.name.to_owned(),
                active: self.active == id,
                capabilities: Vec::new(),
            });
        }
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
        self.next_imported_id = id
            .checked_add(1)
            .ok_or_else(|| "导入音源数量已达到上限".to_owned())?;
        self.imported.push(ImportedSource {
            id,
            name: name.clone(),
            script,
            capabilities: capabilities.clone(),
        });
        self.active = SourceId::Imported(id);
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
        self.imported.remove(index);
        if self.active == id {
            self.active = SourceId::Default;
        }
        Ok(())
    }

    /// 切换当前音源。
    pub fn select(&mut self, id: SourceId) -> Result<(), String> {
        let exists = match id {
            SourceId::Default => true,
            SourceId::Bundled(id) => bundled_source(id).is_some(),
            SourceId::Imported(id) => self.imported.iter().any(|source| source.id == id),
        };
        if !exists {
            return Err("音源不存在".to_owned());
        }
        self.active = id;
        Ok(())
    }
}

fn bundled_source(id: &str) -> Option<&'static BundledSource> {
    BUNDLED_SOURCES.iter().find(|source| source.id == id)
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
    fn the_built_in_script_is_active_by_default() {
        let store = SourceStore::new();
        assert_eq!(store.active_script(), built_in_script());
        assert_eq!(store.scripts().len(), BUNDLED_SOURCES.len() + 1);
        let list = store.list();
        assert_eq!(list.len(), BUNDLED_SOURCES.len() + 1);
        assert!(list[0].active);
        assert_eq!(list[0].id, SourceId::Default);
    }

    #[test]
    fn all_bundled_scripts_are_available_and_selectable() {
        let mut store = SourceStore::new();
        let list = store.list();

        assert_eq!(BUNDLED_SOURCES.len(), 29);
        assert_eq!(list.len(), 30);
        assert_eq!(
            list.iter()
                .filter(|source| source.category.as_deref() == Some("一般"))
                .count(),
            21
        );
        assert_eq!(
            list.iter()
                .filter(|source| source.category.as_deref() == Some("优质"))
                .count(),
            8
        );

        for source in &BUNDLED_SOURCES {
            assert!(
                !source.script.is_empty(),
                "{} should be embedded",
                source.id
            );
            let id = SourceId::Bundled(source.id);
            store.select(id).expect("打包音源应当可选");
            assert_eq!(store.active_script(), source.script);
        }
    }

    #[test]
    fn bundled_sources_cannot_be_removed() {
        let mut store = SourceStore::new();
        assert!(store.remove(SourceId::Default).is_err());
        assert!(
            store
                .remove(SourceId::Bundled(BUNDLED_SOURCES[0].id))
                .is_err()
        );
        assert_eq!(store.list().len(), 30);
    }

    #[test]
    fn importing_a_script_activates_it_and_removing_falls_back() {
        let mut store = SourceStore::new();
        let view = store
            .import("测试音源".to_owned(), built_in_script().to_owned())
            .expect("内置脚本应当能通过校验");
        let id = view.id;
        assert!(view.active);
        assert_eq!(store.list().len(), 31);
        assert!(store.list().last().unwrap().active, "导入后应当切到新音源");

        store.select(SourceId::Default).expect("切回默认音源");
        assert!(store.list()[0].active);
        store.select(id).expect("切回导入的音源");
        assert!(store.list().last().unwrap().active);

        store.remove(id).expect("删除导入的音源");
        assert_eq!(store.list().len(), 30);
        assert!(store.list()[0].active, "删掉当前音源后退回内置");
    }

    #[test]
    fn selecting_a_missing_source_is_rejected() {
        let mut store = SourceStore::new();
        assert!(store.select(SourceId::Bundled("missing.js")).is_err());
        assert!(store.select(SourceId::Imported(u64::MAX)).is_err());
        assert!(store.remove(SourceId::Imported(u64::MAX)).is_err());
    }
}
