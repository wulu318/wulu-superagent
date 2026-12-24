//! Read-only projection of an explicitly selected legacy snapshot. No tools,
//! provider settings, auth records, system prompts, or message metadata.
use rusqlite::{Connection, Error, OpenFlags, Result};
use std::path::Path;

pub struct Archive {
    db: Connection,
    pub titles: Vec<String>,
    ids: Vec<String>,
}
pub struct Transcript {
    pub lines: Vec<(bool, String)>,
    pub shortened: bool,
}

fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| {
            (!c.is_control() || matches!(c, '\n' | '\t'))
                && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .collect()
}
impl Archive {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.execute_batch("PRAGMA query_only=ON;PRAGMA trusted_schema=OFF;PRAGMA busy_timeout=500;PRAGMA temp_store=MEMORY; BEGIN")?;
        Self::index(db)
    }
    fn index(db: Connection) -> Result<Self> {
        let mut ids = Vec::new();
        let mut titles = Vec::new();
        for t in ["cowork_sessions", "cowork_messages"] {
            let valid:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_list WHERE schema='main' AND type='table' AND name=? AND wr=0)",[t],|r|r.get(0))?;
            if !valid {
                return Err(Error::InvalidQuery);
            }
        }
        // Match coworkStore's default agent, pin ordering and recent sessions.
        let mut stmt = db.prepare(
            "SELECT id,substr(title,1,96),pinned FROM cowork_sessions
 WHERE COALESCE(NULLIF(TRIM(agent_id),''),'main')='main'
 AND typeof(id)='text' AND length(CAST(id AS BLOB)) BETWEEN 1 AND 256
 AND typeof(title)='text' AND length(CAST(title AS BLOB))<=8192
 AND (SELECT count(*) FROM cowork_sessions x WHERE x.id=cowork_sessions.id)=1
 ORDER BY pinned DESC,CASE WHEN pinned=1 THEN COALESCE(pin_order,updated_at,created_at) END ASC,
 CASE WHEN pinned=0 THEN updated_at END DESC,updated_at DESC,id LIMIT 500",
        )?;
        for row in stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })? {
            let (id, title, pinned) = row?;
            let title = clean(&title).replace(['\n', '\t'], " ");
            let title = if title.trim().is_empty() {
                "未命名对话"
            } else {
                title.trim()
            };
            ids.push(id);
            titles.push(if pinned {
                format!("•  {title}")
            } else {
                title.into()
            });
        }
        drop(stmt);
        Ok(Self { db, titles, ids })
    }
    pub fn read(&self, index: usize) -> Result<Transcript> {
        let id = self.ids.get(index).ok_or(Error::InvalidQuery)?;
        let mut stmt=self.db.prepare("SELECT type, CASE WHEN length(CAST(content AS BLOB))<=65536 THEN content END
 FROM cowork_messages WHERE session_id=? COLLATE BINARY AND type IN ('user','assistant') AND typeof(content)='text'
 ORDER BY COALESCE(sequence,created_at) DESC,created_at DESC,ROWID DESC LIMIT 101")?;
        let mut lines = vec![];
        let mut size = 0;
        let mut shortened = false;
        for row in stmt.query_map([id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })? {
            let (role, text) = row?;
            if lines.len() == 100 {
                shortened = true;
                break;
            }
            let text = if let Some(s) = text {
                clean(&s)
            } else {
                shortened = true;
                "[单条消息过长，未显示]".into()
            };
            size += text.len();
            if size > 256 * 1024 {
                shortened = true;
                break;
            }
            lines.push((role == "user", text));
        }
        lines.reverse();
        Ok(Transcript { lines, shortened })
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub(crate) fn example() -> Result<Self> {
        let db = Connection::open_in_memory()?;
        db.execute_batch("CREATE TABLE cowork_sessions(id TEXT PRIMARY KEY,title,agent_id,pinned,pin_order,created_at,updated_at);
 CREATE TABLE cowork_messages(session_id,type,content,sequence,created_at);
 INSERT INTO cowork_sessions VALUES('a','工作室开放日','main',1,1,1,2),('b','春季刊 · 封面构思','main',0,NULL,1,3),('c','本周项目回顾','main',0,NULL,1,2);
 INSERT INTO cowork_messages VALUES('a','user','帮我安排周六的工作室开放日，给大家留一点自由交流的时间。',1,1),
 ('a','assistant','可以从一杯咖啡开始。上午看作品，下午一起动手。\n\n10:00    签到与自由参观\n10:30    创作者分享与问答\n13:30    小组工作坊\n15:00    自由交流与合影',2,2),
 ('b','user','这次封面想以海为主题。',1,1),('c','user','整理这一周完成的工作。',1,1);")?;
        Self::index(db)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay() {
        let p = std::env::temp_dir().join(format!(
            "wulu-history-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::File::create_new(&p).unwrap();
        let db = Connection::open(&p).unwrap();
        db.execute_batch("CREATE TABLE cowork_sessions(id TEXT PRIMARY KEY,title,agent_id,pinned,pin_order,created_at,updated_at);
 CREATE TABLE cowork_messages(session_id,type,content,sequence,created_at);
 INSERT INTO cowork_sessions VALUES('a','first','main',1,1,1,1),('b','second',NULL,0,NULL,1,5),('x','secret','other',1,0,1,1);
 INSERT INTO cowork_messages VALUES('a','assistant','答',2,1),('a','user','问',1,2),('a','tool','SECRET',3,3),('a','system','SECRET',4,4),('x','user','SECRET',5,5),('b','assistant',printf('%070000d',1),1,1);").unwrap();
        drop(db);
        let before = std::fs::read(&p).unwrap();
        let a = Archive::open(&p).unwrap();
        assert_eq!(a.titles, ["•  first", "second"]);
        assert_eq!(
            a.read(0).unwrap().lines,
            [(true, "问".to_string()), (false, "答".to_string())]
        );
        assert!(a.read(1).unwrap().shortened);
        assert!(a.read(2).is_err());
        assert!(a.db.execute("DELETE FROM cowork_sessions", []).is_err());
        drop(a);
        assert_eq!(before, std::fs::read(&p).unwrap());
        std::fs::remove_file(p).unwrap()
    }
    #[test]
    fn reject_view() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE VIEW cowork_sessions AS SELECT 1; CREATE TABLE cowork_messages(id);",
        )
        .unwrap();
        assert!(Archive::index(db).is_err())
    }
}
