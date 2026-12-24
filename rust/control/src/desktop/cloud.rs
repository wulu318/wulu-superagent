//! Synchronous WinHTTP on workers only. Fixed origin, routes and no redirects.
//! Only an opaque, server-revocable chat session enters Credential Manager.
use super::gui::wide;
use crate::agent::{Provider, Result};
use serde_json::Value;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{Foundation::*, Networking::WinHttp::*, Security::Credentials::*};
use zeroize::{Zeroize, Zeroizing};
const TARGET: &str = "WULU.Native.v1/ai.005656.xyz";
const NET: &str = "连接失败，请检查网络和服务状态";
const VAULT: &str = "无法访问凭据，请先登录或检查 Windows 凭据管理器";
pub struct Session(Zeroizing<String>);
fn valid(s: &str) -> bool {
    s.len() == 68 && s.starts_with("wn1_") && s.as_bytes()[4..].iter().all(u8::is_ascii_hexdigit)
}
fn save(target: &str, secret: &mut [u8], persist: u32) -> Result<()> {
    let mut target = wide(target);
    let mut user = wide("WULU native chat");
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        UserName: user.as_mut_ptr(),
        CredentialBlobSize: secret.len() as u32,
        CredentialBlob: secret.as_mut_ptr(),
        Persist: persist,
        ..Default::default()
    };
    // SAFETY: all referenced buffers live through the synchronous copy.
    if unsafe { CredWriteW(&credential, 0) } == 0 {
        return Err(VAULT);
    }
    Ok(())
}
fn load(target: &str) -> Result<Session> {
    let mut raw = null_mut();
    // SAFETY: CredRead owns this allocation until CredFree. Validate size before copying.
    unsafe {
        if CredReadW(wide(target).as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) == 0 {
            return Err(VAULT);
        }
        let mut buf = Zeroizing::new([0u8; 68]);
        if (*raw).CredentialBlobSize == 68 && !(*raw).CredentialBlob.is_null() {
            let slice = std::slice::from_raw_parts_mut((*raw).CredentialBlob, 68);
            buf.copy_from_slice(slice);
            slice.zeroize()
        }
        CredFree(raw.cast());
        let token = std::str::from_utf8(buf.as_ref()).map_err(|_| VAULT)?;
        if !valid(token) {
            return Err(VAULT);
        }
        Ok(Session(Zeroizing::new(token.to_owned())))
    }
}
fn delete(target: &str) -> Result<()> {
    if unsafe { CredDeleteW(wide(target).as_ptr(), CRED_TYPE_GENERIC, 0) } == 0
        && unsafe { GetLastError() } != ERROR_NOT_FOUND
    {
        return Err(VAULT);
    }
    Ok(())
}
pub fn session() -> Result<Session> {
    load(TARGET)
}
pub fn forget() -> Result<()> {
    let prior = session();
    delete(TARGET)?;
    let prior = prior.map_err(|_| "本地已清除，未找到可撤销的令牌")?;
    if request(Route::Logout, Some(&prior), b"{}").is_ok_and(|r| r["revoked"] == true) {
        Ok(())
    } else {
        Err("已删除本地凭据，服务端撤销未确认")
    }
}
#[derive(serde::Serialize)]
pub struct Login {
    client: &'static str,
    email: String,
    #[serde(serialize_with = "write_password")]
    password: Zeroizing<String>,
}
fn write_password<S: serde::Serializer>(
    s: &Zeroizing<String>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_str(s)
}
pub unsafe fn prompt(h: HWND) -> Result<Login> {
    let mut user = [0u16; 256];
    let mut password = Zeroizing::new([0u16; 256]);
    let title = wide("伍陆 · 登录");
    let msg = wide(
        "输入伍陆邮箱和密码。只发送至 https://ai.005656.xyz 登录。系统凭据库仅保存 7 天聊天令牌。",
    );
    let info = CREDUI_INFOW {
        cbSize: std::mem::size_of::<CREDUI_INFOW>() as u32,
        hwndParent: h,
        pszCaptionText: title.as_ptr(),
        pszMessageText: msg.as_ptr(),
        ..Default::default()
    };
    let mut persist = 0;
    if CredUIPromptForCredentialsW(
        &info,
        wide(TARGET).as_ptr(),
        null(),
        0,
        user.as_mut_ptr(),
        256,
        password.as_mut_ptr(),
        256,
        &mut persist,
        CREDUI_FLAGS_ALWAYS_SHOW_UI
            | CREDUI_FLAGS_GENERIC_CREDENTIALS
            | CREDUI_FLAGS_DO_NOT_PERSIST,
    ) != 0
    {
        return Err("登录已取消或系统凭据框不可用");
    }
    let read = |v: &[u16]| {
        String::from_utf16(&v[..v.iter().position(|c| *c == 0).ok_or("输入过长")?])
            .map_err(|_| "输入无效")
    };
    Ok(Login {
        client: "wulu-native-v1",
        email: read(&user)?,
        password: Zeroizing::new(read(password.as_ref())?),
    })
}
pub fn login(form: Login) -> Result<()> {
    let mut buf = Zeroizing::new(Vec::with_capacity(8192));
    serde_json::to_writer(&mut *buf, &form).map_err(|_| "输入无效")?;
    drop(form);
    let mut reply = request(Route::Login, None, &buf)?;
    buf.zeroize();
    let Value::String(token) = reply["token"].take() else {
        return Err("登录失败");
    };
    let token = Zeroizing::new(token);
    if reply["scope"] != "native-chat-v1" || !valid(&token) {
        return Err("后台尚未支持受限会话");
    }
    let mut bytes = Zeroizing::new(token.as_bytes().to_owned());
    save(TARGET, &mut bytes, CRED_PERSIST_LOCAL_MACHINE)
}
enum Route {
    Login,
    Logout,
    Catalog,
    Chat,
}
impl Provider for Session {
    fn catalog(&mut self) -> Result<Value> {
        request(Route::Catalog, Some(self), &[])
    }
    fn complete(&mut self, body: &Value) -> Result<Value> {
        let buf = Zeroizing::new(serde_json::to_vec(body).map_err(|_| NET)?);
        request(Route::Chat, Some(self), &buf)
    }
}
struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn handle(p: *mut c_void) -> Result<Handle> {
    if p.is_null() {
        Err(NET)
    } else {
        Ok(Handle(p))
    }
}
fn request(route: Route, auth: Option<&Session>, body: &[u8]) -> Result<Value> {
    let (method, path) = match route {
        Route::Login => ("POST", "/api/auth/login"),
        Route::Logout => ("POST", "/api/auth/logout"),
        Route::Catalog => ("GET", "/api/models/available"),
        Route::Chat => ("POST", "/api/v1/chat/completions"),
    };
    if matches!(route, Route::Login) != auth.is_none() {
        return Err("会话范围不匹配");
    }
    // SAFETY: synchronous request, no callbacks. Buffers and parent handles remain
    // alive until reads finish. TLS validation stays enabled.
    unsafe {
        let session = handle(WinHttpOpen(
            wide("WULU/1").as_ptr(),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 5000, 5000, 10000, 30000) == 0 {
            return Err(NET);
        }
        let conn = handle(WinHttpConnect(
            session.0,
            wide("ai.005656.xyz").as_ptr(),
            443,
            0,
        ))?;
        let req = handle(WinHttpOpenRequest(
            conn.0,
            wide(method).as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        for (opt, v) in [
            (
                WINHTTP_OPTION_REDIRECT_POLICY,
                WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
            ),
            (
                WINHTTP_OPTION_DISABLE_FEATURE,
                WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION,
            ),
        ] {
            if WinHttpSetOption(req.0, opt, (&v as *const u32).cast(), 4) == 0 {
                return Err(NET);
            }
        }
        let mut headers = Zeroizing::new(Vec::<u16>::with_capacity(256));
        headers
            .extend("Content-Type: application/json\r\nCache-Control: no-store\r\n".encode_utf16());
        if let Some(s) = auth {
            headers.extend("Authorization: Bearer ".encode_utf16());
            headers.extend(s.0.encode_utf16());
            headers.extend("\r\n".encode_utf16())
        }
        let n = body.len() as u32;
        if WinHttpSendRequest(
            req.0,
            headers.as_ptr(),
            headers.len() as u32,
            if n == 0 { null() } else { body.as_ptr().cast() },
            n,
            n,
            0,
        ) == 0
            || WinHttpReceiveResponse(req.0, null_mut()) == 0
        {
            return Err(NET);
        }
        let mut status = 0u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut 4,
            null_mut(),
        ) == 0
        {
            return Err(NET);
        }
        match status {
            200 => {}
            401 | 403 => return Err("登录或授权失效"),
            429 => return Err("额度不足或请求过快"),
            _ => return Err("服务未返回成功状态"),
        }
        let mut data = Zeroizing::new(Vec::with_capacity(512 * 1024));
        let mut chunk = Zeroizing::new([0u8; 8192]);
        loop {
            let mut n = 0;
            if WinHttpReadData(req.0, chunk.as_mut_ptr().cast(), 8192, &mut n) == 0 {
                return Err(NET);
            }
            if n == 0 {
                break;
            }
            if data.len() + n as usize > 512 * 1024 {
                return Err("响应超限");
            }
            data.extend_from_slice(&chunk[..n as usize])
        }
        serde_json::from_slice(&data).map_err(|_| "服务响应无效")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_token() {
        assert!(!valid("wn1_bad\r\n"));
        assert!(!valid("jwt"))
    }
    #[test]
    #[ignore = "interactive Windows user vault required"]
    fn disposable_session() {
        let name = format!(
            "WULU.Test.{}.{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let mut tmp = format!("wn1_{}", "7".repeat(64)).into_bytes();
        save(&name, &mut tmp, CRED_PERSIST_SESSION).unwrap();
        let got = load(&name);
        delete(&name).unwrap();
        assert!(got.is_ok_and(|s| s.0.as_bytes() == tmp));
        assert!(load(&name).is_err())
    }
}
