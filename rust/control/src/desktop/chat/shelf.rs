//! Explicit, immutable snapshots. Only completed turns enter the encrypted payload.
use super::*;
use rusqlite::{Connection, OpenFlags};
use windows_sys::Win32::Security::Cryptography::*;
use zeroize::{Zeroize, Zeroizing};
type Turns = Vec<(String, String)>;
const FAIL: &str = "无法访问加密对话 · 请检查 Windows 用户、磁盘和权限";
const INVALID: &str = "无法验证此对话 · 账号不匹配或数据已损坏";
const LIMIT: usize = 1024 * 1024;

fn crypt(input: &[u8], scope: &str, seal: bool) -> Result<Zeroizing<Vec<u8>>> {
    if input.is_empty() || input.len() > LIMIT {
        return Err(INVALID);
    }
    let blob = |b: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: b.len() as u32,
        pbData: b.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: input slices live across the synchronous call. Both APIs return
    // LocalAlloc buffers which we wipe and release before returning.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &blob(input),
                null(),
                &blob(scope.as_bytes()),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &blob(input),
                null_mut(),
                &blob(scope.as_bytes()),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(INVALID);
        }
        let bytes = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let result = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        LocalFree(out.pbData.cast());
        Ok(result)
    }
}
pub(super) struct Shelf {
    db: Connection,
    scope: String,
}
impl Shelf {
    pub(super) fn open(account: &str, demo: bool) -> Result<Self> {
        if account.is_empty() || account.len() > 80 {
            return Err("请先刷新模型以核对账号");
        }
        let key = account
            .as_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let root = if demo {
            std::env::temp_dir()
        } else {
            std::env::var_os("LOCALAPPDATA").ok_or(FAIL)?.into()
        };
        let dir = root.join(if demo {
            "WuluFixture-v1"
        } else {
            "WuluNative-v1"
        });
        if !dir.is_absolute()
            || !matches!(dir.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
        {
            return Err(FAIL);
        }
        std::fs::create_dir_all(&dir).map_err(|_| FAIL)?;
        use std::os::windows::fs::MetadataExt;
        for p in dir.ancestors() {
            if p.symlink_metadata().map_err(|_| FAIL)?.file_attributes() & 0x400 != 0 {
                return Err(FAIL);
            }
        }
        let path = dir.join(format!("chat-{key}.db"));
        let db = Connection::open_with_flags(
            path,
            OpenFlags::default() | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|_| FAIL)?;
        Self::init(db, format!("WULU.chat.v1/{demo}/{key}"))
    }
    fn init(db: Connection, scope: String) -> Result<Self> {
        db.busy_timeout(std::time::Duration::from_millis(120))
            .map_err(|_| FAIL)?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA secure_delete=ON; CREATE TABLE IF NOT EXISTS chats(id INTEGER PRIMARY KEY AUTOINCREMENT, saved INTEGER NOT NULL DEFAULT(unixepoch()), body BLOB NOT NULL) STRICT;").map_err(|_|FAIL)?;
        Ok(Self { db, scope })
    }
    fn scope(&self, id: i64) -> String {
        format!("{}/{id}", self.scope)
    }
    fn save(&self, turns: &Turns) -> Result<i64> {
        validate(turns)?;
        let data = Zeroizing::new(serde_json::to_vec(turns).map_err(|_| FAIL)?);
        let tx = self.db.unchecked_transaction().map_err(|_| FAIL)?;
        let count = tx
            .execute(
                "INSERT INTO chats(body) SELECT x'' WHERE (SELECT count(*) FROM chats)<30",
                [],
            )
            .map_err(|_| FAIL)?;
        if count != 1 {
            return Err("已保存 30 份，请先删除不需要的副本");
        }
        let id = tx.last_insert_rowid();
        let sealed = crypt(&data, &self.scope(id), true)?;
        tx.execute("UPDATE chats SET body=? WHERE id=?", (&sealed[..], id))
            .map_err(|_| FAIL)?;
        if self.load(id)? != *turns {
            return Err(INVALID);
        }
        tx.commit().map_err(|_| FAIL)?;
        Ok(id)
    }
    fn list(&self) -> Result<Vec<(i64, String)>> {
        let mut stmt=self.db.prepare("SELECT id,datetime(saved,'unixepoch','localtime') FROM chats ORDER BY id DESC LIMIT 30").map_err(|_|FAIL)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|_| FAIL)?;
        rows.collect::<rusqlite::Result<_>>().map_err(|_| FAIL)
    }
    fn load(&self, id: i64) -> Result<Turns> {
        let sealed: Vec<u8> = self
            .db
            .query_row(
                "SELECT body FROM chats WHERE id=? AND length(body) BETWEEN 1 AND ?",
                (id, LIMIT as i64),
                |r| r.get(0),
            )
            .map_err(|_| INVALID)?;
        let data = crypt(&sealed, &self.scope(id), false)?;
        let turns: Turns = serde_json::from_slice(&data).map_err(|_| INVALID)?;
        validate(&turns)?;
        Ok(turns)
    }
    fn delete(&self, id: i64) -> Result<()> {
        if self
            .db
            .execute("DELETE FROM chats WHERE id=?", [id])
            .map_err(|_| FAIL)?
            != 1
        {
            return Err(FAIL);
        }
        Ok(())
    }
}
fn validate(turns: &Turns) -> Result<()> {
    if turns.is_empty()
        || turns.len() > 20
        || turns.iter().any(|(q, a)| {
            q.is_empty()
                || q.len() > 12000
                || a.len() > 24000
                || q.contains('\0')
                || a.contains('\0')
        })
    {
        return Err(INVALID);
    }
    Ok(())
}
pub(super) unsafe fn action(h: HWND, id: i32) -> Result<()> {
    let (account, demo, ready) =
        UI.with_borrow(|u| (u.account.clone(), u.fixture, !u.models.is_empty()));
    if !ready {
        return Err("请先刷新模型以核对账号");
    }
    if id == SAVE {
        let turns = UI.with_borrow(|u| u.history.clone());
        if turns.is_empty() {
            return Err("还没有可保存的新消息");
        }
        if !confirm(h,&format!("将最近 {} 轮新消息（含已发送的引用）保存为独立副本？\n使用当前 Windows 用户加密。草稿和旧版历史不保存。退出账号后副本仍保留。",turns.len())){return Ok(())}
        let n = Shelf::open(&account, demo)?.save(&turns)?;
        status(h, &format!("已加密保存 #{n} · 后续消息需再次保存"));
        return Ok(());
    }
    let db = Shelf::open(&account, demo)?;
    let rows = db.list()?;
    if rows.is_empty() {
        return Err("本账号还没有保存的对话");
    }
    let index = if rows.len() == 1 {
        0
    } else {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return Err(FAIL);
        }
        for (i, (n, date)) in rows.iter().enumerate() {
            let title = format!("#{n}    {date}");
            if AppendMenuW(menu, MF_STRING, i + 1, wide(&title).as_ptr()) == 0 {
                DestroyMenu(menu);
                return Err(FAIL);
            }
        }
        let mut r = RECT::default();
        GetWindowRect(GetDlgItem(h, id), &mut r);
        let picked = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY,
            r.left,
            r.bottom,
            0,
            h,
            null(),
        );
        DestroyMenu(menu);
        if picked <= 0 {
            return Ok(());
        }
        picked as usize - 1
    };
    let (n, date) = rows.get(index).ok_or(FAIL)?;
    if id == ERASE {
        if confirm(
            h,
            &format!("永久删除本机副本 #{n}（{date}）？\n当前窗口中的消息和其他副本会保留。"),
        ) {
            db.delete(*n)?;
            status(h, "已删除所选副本 · 当前窗口不变")
        }
    } else if replace_ok(h) {
        let turns = db.load(*n)?;
        release(h);
        UI.with_borrow_mut(|u| u.history = turns);
        transcript::render(h, true);
        enable(h);
        status(h, &format!("已恢复 #{n} · 发送时将包含最近 6 轮以内的对话"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_restart() {
        let dir = std::env::temp_dir().join(format!("wulu-check-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("test.db");
        let open =
            |scope: &str| Shelf::init(Connection::open(&path).unwrap(), scope.into()).unwrap();
        let db = open("a");
        let data = vec![("SECRET_SAMPLE_我".into(), "答复".into())];
        let n = db.save(&data).unwrap();
        drop(db);
        assert!(!std::fs::read(&path)
            .unwrap()
            .windows(13)
            .any(|s| s == b"SECRET_SAMPLE"));
        assert!(open("b").load(n).is_err());
        let db = open("a");
        assert_eq!(db.load(n).unwrap(), data);
        let other = db.save(&data).unwrap();
        db.db
            .execute(
                "UPDATE chats SET body=(SELECT body FROM chats WHERE id=?) WHERE id=?",
                (n, other),
            )
            .unwrap();
        assert!(db.load(other).is_err());
        db.delete(n).unwrap();
        assert!(db.load(n).is_err());
        assert_eq!(db.list().unwrap().len(), 1);
        drop(db);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn bounds() {
        for data in [
            vec![],
            vec![("x".into(), "y".into()); 21],
            vec![("x".into(), "\0".into())],
            vec![("x".repeat(12001), "y".into())],
        ] {
            assert!(validate(&data).is_err())
        }
    }
}
