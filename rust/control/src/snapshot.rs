//! Offline migration rehearsal. Never start, deserialize or display legacy tools.
#![forbid(unsafe_code)]
mod inventory;
use rusqlite::{
    backup::{Backup, StepResult},
    Connection, OpenFlags,
};
use serde_json::{json, Value};
use std::{fs, path::Path};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const TABLES: &[&str] = &[
    "kv",
    "cowork_sessions",
    "cowork_messages",
    "cowork_session_capsules",
    "cowork_config",
    "agents",
    "mcp_servers",
    "mcp_launch_resolutions",
    "user_plugins",
    "user_memories",
    "user_memory_sources",
    "subagent_runs",
    "subagent_messages",
    "im_config",
    "im_session_mappings",
    "scheduled_task_meta",
    "scheduled_tasks",
    "scheduled_task_runs",
];
fn report(db: &Connection) -> Result<Value> {
    let ok: String = db.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    if ok != "ok" {
        return Err("integrity".into());
    }
    let mut counts = json!({});
    for name in TABLES {
        let table:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_list WHERE schema='main' AND name=? AND type='table')",[name],|r|r.get(0))?;
        counts[*name] = if table {
            // Only static names from TABLES. No execution of stored statements.
            let n: i64 = db.query_row(&format!("SELECT count(*) FROM main.{name}"), [], |r| {
                r.get(0)
            })?;
            json!(n)
        } else {
            Value::Null
        };
    }
    if counts["cowork_sessions"].is_null()
        || counts["cowork_messages"].is_null()
        || counts["kv"].is_null()
    {
        return Err("not a desktop database".into());
    }
    let skills: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM kv WHERE key='skills_state')",
        [],
        |r| r.get(0),
    )?;
    let violations: i64 =
        db.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })?;
    let inventory = inventory::inspect(db, &counts)?;
    Ok(
        json!({"inventory":inventory,"counts":counts,"skillsStatePresent":skills,"foreignKeyViolations":violations}),
    )
}
pub fn snapshot(src: &Path, dest: Option<&Path>) -> Result<Value> {
    if !src.is_file() {
        return Err("source".into());
    }
    let mut input = Connection::open_with_flags(src, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    input.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; PRAGMA busy_timeout=1000;",
    )?;
    let tx = input.transaction()?;
    let original = report(&tx)?;
    if let Some(dir) = dest {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(false).create(dir)?;
        let file = dir.join("WULU.sqlite");
        fs::File::create_new(&file)?;
        let mut copy = Connection::open_with_flags(&file, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        copy.execute_batch("PRAGMA trusted_schema=OFF;")?;
        {
            let backup = Backup::new(&tx, &mut copy)?;
            loop {
                match backup.step(256)? {
                    StepResult::Done => break,
                    StepResult::More => continue,
                    _ => return Err("locked".into()),
                }
            }
        }
        // A source in WAL mode can leave empty WAL/SHM files on a read-only
        // verification open. Make only this new copy a standalone snapshot.
        let journal: String = copy.query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))?;
        if journal != "delete" {
            return Err("standalone snapshot unavailable".into());
        }
        copy.close().map_err(|(_, e)| e)?;
        let check = Connection::open_with_flags(&file, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        check.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
        if report(&check)? != original {
            return Err("mismatch".into());
        }
    }
    tx.commit()?;
    Ok(original)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn consistent_wal_copy_and_no_overwrite() {
        let dir = std::env::temp_dir().join(format!(
            "wulu-snapshot-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("test.db");
        let target = dir.join("copy");
        assert!(snapshot(&file, None).is_err());
        assert!(!file.exists());
        let db = Connection::open(&file).unwrap();
        db.execute_batch("PRAGMA journal_mode=WAL;CREATE TABLE kv(key,value);INSERT INTO kv VALUES('skills_state','PRIVATE'),('auth_tokens','SECRET');
        CREATE TABLE cowork_sessions(id TEXT PRIMARY KEY,title,agent_id,pinned,pin_order,created_at,updated_at);
        CREATE TABLE cowork_messages(id,session_id,type,content,sequence,created_at);
        INSERT INTO cowork_sessions VALUES('a','Project','main',0,NULL,1,2);
        INSERT INTO cowork_messages VALUES(1,'a','user','hello',1,2);
        CREATE TABLE custom_v2(text);INSERT INTO custom_v2 VALUES('preserve');").unwrap();
        for t in &TABLES[3..] {
            db.execute_batch(&format!("CREATE TABLE {t}(id);INSERT INTO {t} VALUES(1)"))
                .unwrap()
        }
        let result = snapshot(&file, Some(&target)).unwrap();
        assert!(!result.to_string().contains("SECRET") && !result.to_string().contains("PRIVATE"));
        for t in &TABLES[3..] {
            assert_eq!(result["counts"][*t], 1)
        }
        assert!(snapshot(&file, Some(&target)).is_err());
        assert_eq!(
            db.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "wal"
        );
        let archive = crate::archive::Archive::open(&target.join("WULU.sqlite")).unwrap();
        assert_eq!(archive.read(0).unwrap().lines, [(true, "hello".into())]);
        drop(archive);
        assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
        let copy = Connection::open(target.join("WULU.sqlite")).unwrap();
        assert_eq!(
            copy.query_row("SELECT text FROM custom_v2", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "preserve"
        );
        assert_eq!(snapshot(&file, None).unwrap(), result);
        drop(copy);
        drop(db);
        fs::remove_dir_all(dir).unwrap();
    }
}
