//! Read-only WebDAV. Persist decoded relative paths, never authorization headers.
use crate::{Track, TrackSource};
use base64::{Engine, engine::general_purpose::STANDARD};
use lofty::{prelude::*, probe::Probe};
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::{Cursor, Read},
    path::Path,
    sync::{Arc, LazyLock},
    time::Duration,
};
use url::Url;
use uuid::Uuid;
type Result<T> = std::result::Result<T, String>;
#[derive(Clone, Serialize, Deserialize)]
pub struct Mount {
    pub id: String,
    pub name: String,
    pub server: String,
    pub user: String,
    pub root: String,
    pub openlist: bool,
    pub enrich: bool,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Entry {
    pub path: String,
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub modified: String,
    pub etag: String,
    pub track: Option<Track>,
}
fn parts(path: &str) -> Result<Vec<&str>> {
    let p: Vec<_> = path.split('/').filter(|s| !s.is_empty()).collect();
    if p.iter()
        .any(|s| matches!(*s, "." | "..") || s.contains(['\\', '\0']))
    {
        return Err("目录路径无效".into());
    }
    Ok(p)
}
impl Mount {
    fn url(&self, path: &str, dir: bool) -> Result<Url> {
        let mut url =
            Url::parse(self.server.trim()).map_err(|_| "请输入含 https:// 的服务器地址")?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("服务器地址无效，请单独填写账号和密码".into());
        }
        let dav = self.openlist && !url.path().trim_end_matches('/').ends_with("/dav");
        {
            let mut seg = url.path_segments_mut().map_err(|_| "地址无效")?;
            seg.pop_if_empty();
            if dav {
                seg.push("dav");
            }
            seg.extend(parts(&self.root)?).extend(parts(path)?);
            if dir {
                seg.push("");
            }
        }
        Ok(url)
    }
    fn track(&self, path: &str) -> Track {
        let file = Path::new(path)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        let (artist, title) = file.split_once(" - ").unwrap_or(("", &file));
        let mut t = Track::local(format!("dav:{}:{path}", self.id), title, path);
        t.artist = artist.into();
        t.source = TrackSource::WebDav;
        t.source_id = Some(self.id.clone());
        t
    }
}
fn parse(m: &Mount, path: &str, xml: &str) -> Result<Vec<Entry>> {
    let base = m.url(path, true)?;
    let doc = roxmltree::Document::parse(xml).map_err(|_| "无法解析 WebDAV 响应")?;
    if !doc.root_element().has_tag_name("multistatus") {
        return Err("请检查 WebDAV 入口".into());
    }
    let mut seen = HashSet::new();
    let mut out = vec![];
    for r in doc.descendants().filter(|n| n.has_tag_name("response")) {
        let get = |key: &str| {
            r.descendants()
                .find(|n| n.has_tag_name(key))
                .and_then(|n| n.text())
                .unwrap_or("")
                .trim()
        };
        let Ok(u) = base.join(get("href")) else {
            continue;
        };
        let decode = |s: &str| {
            percent_encoding::percent_decode_str(s)
                .decode_utf8()
                .ok()
                .map(|v| v.into_owned())
        };
        let (Some(full), Some(prefix)) = (decode(u.path()), decode(base.path())) else {
            continue;
        };
        let Some(name) = full.trim_end_matches('/').strip_prefix(&prefix) else {
            continue;
        };
        if name.is_empty()
            || name.contains('/')
            || parts(name).is_err()
            || !seen.insert(name.to_owned())
        {
            continue;
        }
        let relative = format!("{}/{}", path.trim_matches('/'), name)
            .trim_start_matches('/')
            .to_string();
        let dir = r.descendants().any(|n| n.has_tag_name("collection")) || u.path().ends_with('/');
        let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
        let track = (!dir
            && matches!(
                ext.as_str(),
                "mp3" | "flac" | "wav" | "ogg" | "m4a" | "aac" | "opus" | "ape" | "alac"
            ))
        .then(|| m.track(&relative));
        out.push(Entry {
            path: relative,
            name: name.into(),
            dir,
            size: get("getcontentlength").parse().unwrap_or(0),
            modified: get("getlastmodified").into(),
            etag: get("getetag").into(),
            track,
        });
    }
    out.sort_by(|a, b| b.dir.cmp(&a.dir).then(a.name.cmp(&b.name)));
    Ok(out)
}
static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(18))
        .build()
});
#[derive(Clone)]
struct Client {
    mount: Mount,
    password: String,
}
impl Client {
    fn request(&self, path: &str, list: bool, range: Option<&str>) -> Result<ureq::Response> {
        let mut url = self.mount.url(path, list)?;
        let origin = url.origin();
        for _ in 0..5 {
            let mut req = AGENT
                .request(if list { "PROPFIND" } else { "GET" }, url.as_str())
                .set("Accept-Encoding", "identity");
            if origin == url.origin() && !self.mount.user.is_empty() {
                req = req.set(
                    "Authorization",
                    &format!(
                        "Basic {}",
                        STANDARD.encode(format!("{}:{}", self.mount.user, self.password))
                    ),
                )
            }
            if let Some(range) = range {
                req = req.set("Range", range)
            }
            let mut response = None;
            for _ in 0..2 {
                match if list {
                    req.clone().set("Depth","1").set("Content-Type","application/xml").send_string(r#"<propfind xmlns="DAV:"><prop><resourcetype/><getcontentlength/><getlastmodified/><getetag/></prop></propfind>"#)
                } else {
                    req.clone().call()
                } {
                    Ok(r) => {
                        response = Some(r);
                        break;
                    }
                    Err(ureq::Error::Status(n, _)) if n < 500 => {
                        return Err(format!("WebDAV HTTP {n}，请检查路径、账号和权限"));
                    }
                    _ => {}
                }
            }
            let r = response.ok_or("网络曲库连接失败，请检查网络和服务器")?;
            if !(300..400).contains(&r.status()) {
                return Ok(r);
            }
            let next = url
                .join(r.header("Location").ok_or("重定向无效")?)
                .map_err(|_| "重定向无效")?;
            if !matches!(next.scheme(), "http" | "https")
                || url.scheme() == "https" && next.scheme() != "https"
                || list && next.origin() != origin
            {
                return Err("不安全的重定向".into());
            }
            url = next;
        }
        Err("重定向次数过多".into())
    }
    fn bytes(&self, path: &str, list: bool, max: u64) -> Result<Vec<u8>> {
        let range = format!("bytes=0-{}", max - 1);
        let mut data = vec![];
        self.request(path, list, (!list).then_some(range.as_str()))?
            .into_reader()
            .take(max)
            .read_to_end(&mut data)
            .map_err(|_| "网络读取失败")?;
        Ok(data)
    }
    fn entries(&self, path: &str) -> Result<Vec<Entry>> {
        parse(
            &self.mount,
            path,
            std::str::from_utf8(&self.bytes(path, true, 64 << 20)?).map_err(|_| "目录编码错误")?,
        )
    }
    fn metadata(&self, t: &mut Track, siblings: &HashMap<String, String>, cache: &Path) -> String {
        let mut lyrics = String::new();
        let mut cover = None;
        if let Ok(data) = self.bytes(&t.uri, false, 512 << 10)
            && let Ok(probe) = Probe::new(Cursor::new(data)).guess_file_type()
            && let Ok(file) = probe.read()
        {
            t.duration_ms = file.properties().duration().as_millis() as u64;
            if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
                if let Some(v) = tag.title() {
                    t.title = v.to_string()
                }
                if let Some(v) = tag.artist() {
                    t.artist = v.to_string()
                }
                if let Some(v) = tag.album() {
                    t.album = v.to_string()
                }
                lyrics = tag.get_string(&ItemKey::Lyrics).unwrap_or("").into();
                cover = tag.pictures().first().map(|p| p.data().to_vec());
            }
        }
        let stem = Path::new(&t.uri)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        if lyrics.is_empty()
            && let Some(path) = siblings
                .get(&format!("{stem}.lrc"))
                .or_else(|| siblings.get(&format!("{stem}.krc")))
            && let Ok(data) = self.bytes(path, false, 1 << 20)
        {
            lyrics = String::from_utf8_lossy(&data).into_owned()
        }
        if cover.is_none() {
            for name in [
                format!("{stem}.jpg"),
                "cover.jpg".into(),
                "folder.jpg".into(),
                "cover.png".into(),
                "folder.png".into(),
            ] {
                if let Some(path) = siblings.get(&name) {
                    cover = self.bytes(path, false, 4 << 20).ok();
                    break;
                }
            }
        }
        if let Some(bytes) = cover {
            use std::hash::{Hash, Hasher};
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            bytes.hash(&mut hash);
            let path = cache.join(format!("{}-{:016x}.jpg", self.mount.id, hash.finish()));
            if path.is_file() || std::fs::write(&path, bytes).is_ok() {
                t.artwork_uri = Some(path.to_string_lossy().into_owned())
            }
        }
        if self.mount.enrich
            && (t.artist.is_empty() || t.album.is_empty() || t.artwork_uri.is_none())
            && let Ok(results) = crate::search_online(
                &format!("{} {}", t.artist, t.title),
                crate::OnlineSearchChannel::Netease,
                5,
            )
            && let Some(hit) = results
                .into_iter()
                .find(|h| h.title == t.title && (t.artist.is_empty() || h.artist == t.artist))
        {
            if t.artist.is_empty() {
                t.artist = hit.artist
            }
            if t.album.is_empty() {
                t.album = hit.album
            }
            if t.artwork_uri.is_none() {
                t.artwork_uri = hit.artwork_uri
            }
        }
        lyrics
    }
}

#[derive(Default)]
struct Job {
    count: usize,
    cancel: bool,
}
static JOBS: LazyLock<Mutex<HashMap<String, Arc<Mutex<Job>>>>> = LazyLock::new(Default::default);
fn db_err(e: rusqlite::Error) -> String {
    format!("曲库数据库错误 {e}")
}
fn scan(
    db: &mut Connection,
    c: &Client,
    path: &str,
    cache: &Path,
    job: &Mutex<Job>,
) -> Result<Value> {
    let id = &c.mount.id;
    let mut todo = vec![path.to_string()];
    let mut tracks = vec![];
    let mut old = HashMap::new();
    let prefix = if path.is_empty() {
        String::new()
    } else {
        format!("{path}/")
    };
    {
        let mut query = db
            .prepare("SELECT path,stamp,data FROM songs WHERE mount=?1 AND instr(path,?2)=1")
            .map_err(db_err)?;
        for row in query
            .query_map(params![id, prefix], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (r.get::<_, String>(1)?, r.get::<_, String>(2)?),
                ))
            })
            .map_err(db_err)?
        {
            let (p, data) = row.map_err(db_err)?;
            old.insert(p, data);
        }
    }
    let mut changes = vec![];
    while let Some(dir) = todo.pop() {
        if job.lock().cancel {
            return Err("已取消扫描".into());
        }
        if dir.matches('/').count() > 96 {
            return Err("目录嵌套过深".into());
        }
        let files = c.entries(&dir)?;
        let siblings = files
            .iter()
            .map(|e| (e.name.to_lowercase(), e.path.clone()))
            .collect();
        let side = files
            .iter()
            .filter(|e| !e.dir && e.track.is_none())
            .map(|e| format!("{}{}{}{}", e.name, e.modified, e.etag, e.size))
            .collect::<String>();
        let mut side_hash = std::collections::hash_map::DefaultHasher::new();
        use std::hash::{Hash, Hasher};
        side.hash(&mut side_hash);
        for e in files {
            if job.lock().cancel {
                return Err("已取消扫描".into());
            }
            if e.dir {
                todo.push(e.path);
                continue;
            }
            let Some(mut t) = e.track else { continue };
            let stamp = format!(
                "{}:{}:{}:{}:{}",
                e.size,
                e.modified,
                e.etag,
                side_hash.finish(),
                c.mount.enrich
            );
            if let Some((s, data)) = old.remove(&e.path)
                && s == stamp
                && let Ok(saved) = serde_json::from_str::<Track>(&data)
            {
                t = saved
            } else {
                let lyrics = c.metadata(&mut t, &siblings, cache);
                changes.push((e.path, stamp, json!(t).to_string(), lyrics));
            }
            tracks.push(t);
            job.lock().count += 1;
        }
    }
    if job.lock().cancel {
        return Err("已取消扫描".into());
    }
    let tx = db.transaction().map_err(db_err)?;
    for p in old.keys() {
        tx.execute("DELETE FROM songs WHERE mount=? AND path=?", params![id, p])
            .map_err(db_err)?;
    }
    for (p, s, t, l) in changes {
        tx.execute(
            "INSERT OR REPLACE INTO songs VALUES(?,?,?,?,?)",
            params![id, p, s, t, l],
        )
        .map_err(db_err)?;
    }
    tx.commit().map_err(db_err)?;
    Ok(json!(tracks))
}
// A single short-lived capability keeps credentials out of media players and redirects.
type Stream = (String, Client, String);
static ACTIVE: Mutex<Option<Stream>> = Mutex::new(None);
static PORT: LazyLock<Result<u16>> = LazyLock::new(|| {
    let server = tiny_http::Server::http("127.0.0.1:0").map_err(|_| "无法启动本地播放服务")?;
    let port = server.server_addr().to_ip().ok_or("监听失败")?.port();
    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            let current = ACTIVE
                .lock()
                .as_ref()
                .filter(|(key, _, _)| {
                    req.url() == key
                        && matches!(
                            req.method(),
                            tiny_http::Method::Get | tiny_http::Method::Head
                        )
                })
                .cloned();
            if let Some((_, c, path)) = current {
                std::thread::spawn(move || {
                    let range = req
                        .headers()
                        .iter()
                        .find(|h| h.field.equiv("Range"))
                        .map(|h| h.value.as_str())
                        .unwrap_or("bytes=0-");
                    let Ok(r) = c.request(&path, false, Some(range)) else {
                        let _ = req.respond(tiny_http::Response::empty(502));
                        return;
                    };
                    let headers = ["Content-Type", "Content-Range", "Accept-Ranges"]
                        .iter()
                        .filter_map(|&k| tiny_http::Header::from_bytes(k, r.header(k)?).ok())
                        .collect();
                    let len = r
                        .header("Content-Length")
                        .and_then(|v| v.parse::<usize>().ok());
                    let status = r.status();
                    let offset = if status == 206 {
                        r.header("Content-Range")
                            .and_then(|s| s.strip_prefix("bytes ")?.split('-').next()?.parse().ok())
                            .unwrap_or(0)
                    } else {
                        0
                    };
                    let body = Resume {
                        client: c,
                        path,
                        inner: r.into_reader(),
                        pos: offset,
                        end: len.map(|v| offset + v as u64),
                        retries: 2,
                    };
                    let _ = req.respond(tiny_http::Response::new(
                        tiny_http::StatusCode(status),
                        headers,
                        body,
                        len,
                        None,
                    ));
                });
            } else {
                let _ = req.respond(tiny_http::Response::empty(404));
            }
        }
    });
    Ok(port)
});
struct Resume {
    client: Client,
    path: String,
    inner: Box<dyn Read + Send + Sync>,
    pos: u64,
    end: Option<u64>,
    retries: u8,
}
impl Read for Resume {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let result = self.inner.read(buf);
            if let Ok(n) = result
                && (n > 0 || buf.is_empty() || self.end.is_none_or(|end| self.pos >= end))
            {
                self.pos += n as u64;
                return Ok(n);
            }
            if self.retries == 0 {
                return result;
            }
            self.retries -= 1;
            let r = self
                .client
                .request(&self.path, false, Some(&format!("bytes={}-", self.pos)))
                .map_err(std::io::Error::other)?;
            if r.status() != 206
                || !r
                    .header("Content-Range")
                    .is_some_and(|s| s.starts_with(&format!("bytes {}-", self.pos)))
            {
                return result;
            }
            self.inner = r.into_reader();
        }
    }
}
pub fn command(folder: &Path, req: Value) -> Result<Value> {
    let op = req["op"].as_str().unwrap_or("");
    let id = req["id"].as_str().unwrap_or("");
    if op == "new" {
        return Ok(json!(Uuid::new_v4().to_string()));
    }
    Uuid::parse_str(id)
        .map_err(|_| "挂载编号无效")
        .or_else(|e| {
            if op == "mounts" {
                Ok(Uuid::nil())
            } else {
                Err(e)
            }
        })?;
    if matches!(op, "progress" | "cancel") {
        let jobs = JOBS.lock();
        if let Some(j) = jobs.get(id) {
            let mut j = j.lock();
            if op == "cancel" {
                j.cancel = true
            }
            return Ok(json!(j.count));
        }
        return Ok(json!(0));
    }
    std::fs::create_dir_all(folder).map_err(|_| "无法创建曲库目录")?;
    let mut db = Connection::open(folder.join("dav.sqlite")).map_err(db_err)?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS mounts(id TEXT PRIMARY KEY,data TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS songs(mount TEXT REFERENCES mounts(id) ON DELETE CASCADE,path TEXT,stamp TEXT,data TEXT,lyrics TEXT,PRIMARY KEY(mount,path));PRAGMA foreign_keys=ON;").map_err(db_err)?;
    let path = req["path"].as_str().unwrap_or("");
    parts(path)?;
    match op {
        "mounts" | "tracks" => {
            let mut q = db
                .prepare(if op == "mounts" {
                    "SELECT data FROM mounts WHERE ?1 IS NOT NULL ORDER BY rowid"
                } else {
                    "SELECT data FROM songs WHERE mount=?1 ORDER BY path"
                })
                .map_err(db_err)?;
            let mut rows = vec![];
            for row in q
                .query_map([id], |r| r.get::<_, String>(0))
                .map_err(db_err)?
            {
                rows.push(
                    serde_json::from_str::<Value>(&row.map_err(db_err)?).map_err(|_| "索引损坏")?,
                )
            }
            return Ok(json!(rows));
        }
        "lyrics" => {
            return Ok(json!(
                db.query_row(
                    "SELECT lyrics FROM songs WHERE mount=? AND path=?",
                    params![id, path],
                    |r| r.get::<_, String>(0)
                )
                .optional()
                .map_err(db_err)?
                .unwrap_or_default()
            ));
        }
        "delete" => {
            if JOBS.lock().contains_key(id) {
                return Err("请先取消扫描".into());
            }
            db.execute("DELETE FROM mounts WHERE id=?", [id])
                .map_err(db_err)?;
            if let Ok(files) = std::fs::read_dir(folder) {
                for file in files.flatten() {
                    let name = file.file_name();
                    let name = name.to_string_lossy();
                    if name.starts_with(&format!("{id}-")) && name.ends_with(".jpg") {
                        let _ = std::fs::remove_file(file.path());
                    }
                }
            }
            let mut active = ACTIVE.lock();
            if active.as_ref().is_some_and(|(_, c, _)| c.mount.id == id) {
                *active = None
            }
            return Ok(Value::Null);
        }
        _ => {}
    }
    let mount: Mount = if matches!(op, "save" | "test") {
        serde_json::from_value(req["mount"].clone()).map_err(|_| "请填写挂载信息")?
    } else {
        let data: String = db
            .query_row("SELECT data FROM mounts WHERE id=?", [id], |r| r.get(0))
            .map_err(|_| "挂载不存在")?;
        serde_json::from_str(&data).map_err(|_| "配置损坏")?
    };
    if mount.id != id || mount.name.trim().is_empty() {
        return Err("请填写名称".into());
    }
    mount.url("", true)?;
    let c = Client {
        mount,
        password: req["password"].as_str().unwrap_or("").into(),
    };
    match op {
        "save" => {
            if JOBS.lock().contains_key(id) {
                return Err("请先取消扫描".into());
            }
            let tx = db.transaction().map_err(db_err)?;
            if let Some(data) = tx
                .query_row("SELECT data FROM mounts WHERE id=?", [id], |r| {
                    r.get::<_, String>(0)
                })
                .optional()
                .map_err(db_err)?
                && let Ok(old) = serde_json::from_str::<Mount>(&data)
                && (old.url("", true)? != c.mount.url("", true)? || old.user != c.mount.user)
            {
                tx.execute("DELETE FROM songs WHERE mount=?", [id])
                    .map_err(db_err)?;
            }
            tx.execute(
                "INSERT INTO mounts VALUES(?,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
                params![id, json!(c.mount).to_string()],
            )
            .map_err(db_err)?;
            tx.commit().map_err(db_err)?;
            Ok(Value::Null)
        }
        "test" => c.entries("").map(|_| Value::Null),
        "list" => {
            let mut files = c.entries(path)?;
            let mut query = db
                .prepare("SELECT data FROM songs WHERE mount=? AND path=?")
                .map_err(db_err)?;
            for entry in &mut files {
                if entry.track.is_some()
                    && let Some(data) = query
                        .query_row(params![id, entry.path], |row| row.get::<_, String>(0))
                        .optional()
                        .map_err(db_err)?
                    && let Ok(track) = serde_json::from_str(&data)
                {
                    entry.track = Some(track);
                }
            }
            Ok(json!(files))
        }
        "scan" => {
            let job = Arc::new(Mutex::new(Job::default()));
            {
                let mut jobs = JOBS.lock();
                if jobs.contains_key(id) {
                    return Err("正在扫描".into());
                }
                jobs.insert(id.into(), job.clone());
            }
            let result = scan(&mut db, &c, path, folder, &job);
            JOBS.lock().remove(id);
            result
        }
        "play" => {
            let port = PORT.clone()?;
            let key = format!("/{}", Uuid::new_v4());
            *ACTIVE.lock() = Some((key.clone(), c, path.into()));
            Ok(json!(format!("http://127.0.0.1:{port}{key}")))
        }
        _ => Err("不支持的曲库操作".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    fn mount() -> Mount {
        Mount {
            id: Uuid::new_v4().to_string(),
            name: "NAS".into(),
            server: "https://example.invalid".into(),
            root: "/音乐/".into(),
            openlist: true,
            enrich: false,
            user: "user".into(),
        }
    }
    #[test]
    fn paths_and_dav_prefix() {
        let mut m = mount();
        let p = m.url("A #1/100%?.flac", false).unwrap();
        assert_eq!(p.path(), "/dav/%E9%9F%B3%E4%B9%90/A%20%231/100%25%3F.flac");
        m.server.push_str("/dav/");
        assert_eq!(m.url("A #1/100%?.flac", false).unwrap(), p);
        assert!(m.url("../escape", false).is_err());
        let xml = format!(
            "<d:multistatus xmlns:d='DAV:'><d:response><d:href>{p}</d:href></d:response><d:response><d:href>/elsewhere</d:href></d:response></d:multistatus>"
        );
        let files = parse(&m, "A #1", &xml).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "A #1/100%?.flac");
        assert_eq!(
            files[0].track.as_ref().unwrap().id,
            m.track("A #1/100%?.flac").id
        );
    }
    #[test]
    fn large_flat_library() {
        let mut m = mount();
        m.root.clear();
        m.openlist = false;
        let mut xml = String::from("<multistatus xmlns='DAV:'>");
        for i in 0..5000 {
            xml.push_str(&format!("<response><href>/{i}.wav</href></response>"))
        }
        xml.push_str("</multistatus>");
        assert_eq!(parse(&m, "", &xml).unwrap().len(), 5000);
    }
    #[test]
    fn authenticated_scan_range_repeat_and_cleanup() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let mut m = mount();
        m.server = format!("http://{}", server.server_addr());
        m.root.clear();
        let folder = tempfile::tempdir().unwrap();
        let reads = Arc::new(AtomicUsize::new(0));
        let count = reads.clone();
        let worker = std::thread::spawn(move || {
            while let Ok(Some(req)) = server.recv_timeout(Duration::from_secs(3)) {
                let auth = req.headers().iter().any(|h| {
                    h.field.equiv("Authorization") && h.value.as_str() == "Basic dXNlcjpwYXNz"
                });
                if !auth {
                    req.respond(tiny_http::Response::empty(401)).unwrap();
                    continue;
                }
                match req.method().as_str() {
                    "PROPFIND" => {
                        assert!(
                            req.headers()
                                .iter()
                                .any(|h| h.field.equiv("Depth") && h.value.as_str() == "1")
                        );
                        let body = match req.url() {
                            "/dav/" => {
                                "<response><href>/dav/dir/</href><propstat><prop><resourcetype><collection/></resourcetype></prop></propstat></response>"
                            }
                            "/dav/dir/" => {
                                "<response><href>/dav/dir/test.mp3</href><getcontentlength>6</getcontentlength><getetag>v1</getetag></response><response><href>/dav/dir/test.lrc</href></response>"
                            }
                            _ => panic!("unexpected URL"),
                        };
                        req.respond(
                            tiny_http::Response::from_string(format!(
                                "<multistatus xmlns='DAV:'>{body}</multistatus>"
                            ))
                            .with_status_code(207),
                        )
                        .unwrap();
                    }
                    "GET" => {
                        count.fetch_add(1, Ordering::SeqCst);
                        let range = req
                            .headers()
                            .iter()
                            .find(|h| h.field.equiv("Range"))
                            .unwrap()
                            .value
                            .as_str();
                        if range == "bytes=2-" {
                            req.respond(
                                tiny_http::Response::from_string("cdef")
                                    .with_status_code(206)
                                    .with_header(
                                        "Content-Range: bytes 2-5/6"
                                            .parse::<tiny_http::Header>()
                                            .unwrap(),
                                    ),
                            )
                            .unwrap();
                            break;
                        }
                        let lyric = req.url().ends_with(".lrc");
                        req.respond(tiny_http::Response::from_string(if lyric {
                            "[00:00]test"
                        } else {
                            "abcdef"
                        }))
                        .unwrap();
                    }
                    _ => panic!("unexpected write"),
                }
            }
        });
        let run = |op: &str| {
            command(
                folder.path(),
                json!({"op":op,"id":m.id,"mount":m,"password":"pass"}),
            )
        };
        run("save").unwrap();
        assert!(
            command(
                folder.path(),
                json!({"op":"test","id":m.id,"mount":m,"password":"wrong"})
            )
            .unwrap_err()
            .contains("401")
        );
        let songs = run("scan").unwrap();
        assert_eq!(songs[0]["uri"], "dir/test.mp3");
        assert_eq!(run("scan").unwrap(), songs);
        assert_eq!(reads.load(Ordering::SeqCst), 2);
        let file = |op: &str| {
            command(
                folder.path(),
                json!({"op":op,"id":m.id,"password":"pass","path":"dir/test.mp3"}),
            )
            .unwrap()
        };
        assert_eq!(file("lyrics"), "[00:00]test");
        let url = file("play");
        let r = ureq::get(url.as_str().unwrap())
            .set("Range", "bytes=2-")
            .call()
            .unwrap();
        assert_eq!(r.status(), 206);
        assert_eq!(r.into_string().unwrap(), "cdef");
        worker.join().unwrap();
        let mut db = Connection::open(folder.path().join("dav.sqlite")).unwrap();
        let c = Client {
            mount: m.clone(),
            password: String::new(),
        };
        assert!(
            scan(
                &mut db,
                &c,
                "",
                folder.path(),
                &Mutex::new(Job {
                    cancel: true,
                    count: 0
                })
            )
            .unwrap_err()
            .contains("取消")
        );
        assert_eq!(run("tracks").unwrap(), songs);
        assert!(!run("mounts").unwrap().to_string().contains("pass"));
        run("delete").unwrap();
        assert_eq!(run("tracks").unwrap(), json!([]));
    }
}
