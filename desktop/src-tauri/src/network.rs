use crate::settings::AppSettings;
use serde_json::{Value, json};
use wcmusic_core::{Track, dav};

#[cfg(windows)]
fn vault(id: &str, op: &str, password: &str) -> Result<String, String> {
    use windows_sys::Win32::Security::Credentials::*;
    let mut name = format!("WCMusic/WebDAV/{id}\0")
        .encode_utf16()
        .collect::<Vec<_>>();
    // All buffers live across the synchronous Win32 call. CredReadW owns its
    // returned blob until CredFree, including when conversion fails.
    unsafe {
        match op {
            "save" => {
                let mut cred: CREDENTIALW = std::mem::zeroed();
                cred.Type = CRED_TYPE_GENERIC;
                cred.TargetName = name.as_mut_ptr();
                cred.Persist = CRED_PERSIST_LOCAL_MACHINE;
                cred.CredentialBlob = password.as_ptr().cast_mut();
                cred.CredentialBlobSize = password.len() as u32;
                if CredWriteW(&cred, 0) != 0 {
                    return Ok(String::new());
                }
            }
            "delete" => {
                if CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) != 0 {
                    return Ok(String::new());
                }
            }
            _ => {
                let mut ptr = std::ptr::null_mut();
                if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) != 0 {
                    let size = (*ptr).CredentialBlobSize as usize;
                    let s = if size == 0 {
                        String::new()
                    } else {
                        String::from_utf8_lossy(std::slice::from_raw_parts(
                            (*ptr).CredentialBlob,
                            size,
                        ))
                        .into_owned()
                    };
                    CredFree(ptr.cast());
                    return Ok(s);
                }
            }
        }
        if std::io::Error::last_os_error().raw_os_error() == Some(1168) && op != "save" {
            return Ok(String::new());
        }
    }
    Err("无法访问 Windows 凭据管理器".into())
}
#[cfg(not(windows))]
fn vault(_: &str, _: &str, _: &str) -> Result<String, String> {
    Err("仅支持 Windows 凭据管理器".into())
}
pub fn call(mut req: Value) -> Result<Value, String> {
    let folder = AppSettings::path()
        .ok_or("找不到应用目录")?
        .with_file_name("dav");
    let op = req["op"].as_str().unwrap_or("").to_owned();
    let id = req["id"].as_str().unwrap_or("").to_owned();
    if matches!(op.as_str(), "list" | "play" | "scan") {
        req["password"] = json!(vault(&id, "read", "")?)
    }
    let password = req["password"].as_str().unwrap_or("").to_string();
    if matches!(op.as_str(), "save" | "delete") {
        let previous = vault(&id, "read", "")?;
        vault(&id, &op, &password)?;
        let result = dav::command(&folder, req);
        if result.is_err() {
            vault(
                &id,
                if previous.is_empty() {
                    "delete"
                } else {
                    "save"
                },
                &previous,
            )?;
        }
        return result;
    }
    dav::command(&folder, req)
}
pub fn media(t: &Track, op: &str) -> Result<String, String> {
    call(json!({"op":op,"id":t.source_id,"path":t.uri}))?
        .as_str()
        .map(str::to_owned)
        .ok_or("网络曲库不可用".into())
}
