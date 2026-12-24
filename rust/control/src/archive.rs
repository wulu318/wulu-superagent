//! Read-only projection of an explicitly selected legacy snapshot. No tools,
//! provider settings, auth records, system prompts, or message metadata.
use rusqlite::{Connection, Error, OpenFlags, Result};
use std::path::Path;
pub mod context;
pub mod runs;

pub struct Archive {
    db: Connection,
    pub titles: Vec<String>,
    pub initial: Catalog,
    recent: Vec<Entry>,
    pub agents: Vec<String>,
    pub more_agents: bool,
}
pub const PAGE_SIZE: usize = 4;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub agent: usize,
    pub pinned: bool,
    pub query: String,
    pub body: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub filter: Filter,
    pub page: usize,
    pub total: usize,
    pub rows: Vec<Entry>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    id: String,
    pub title: String,
    needle: String,
}
impl Entry {
    pub fn matches_only(&self) -> bool {
        !self.needle.is_empty()
    }
}
pub struct Transcript {
    pub lines: Vec<(bool, String)>,
    pub shortened: bool,
    pub more: bool,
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
    fn has_field(&self, table: &str, col: &str) -> Result<bool> {
        self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_xinfo(?,'main') WHERE name=? AND hidden=0)",
            [table, col],
            |r| r.get(0),
        )
    }

    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.execute_batch("PRAGMA query_only=ON;PRAGMA trusted_schema=OFF;PRAGMA busy_timeout=500;PRAGMA temp_store=MEMORY; BEGIN")?;
        Self::index(db)
    }
    fn index(db: Connection) -> Result<Self> {
        for t in ["cowork_sessions", "cowork_messages"] {
            let valid:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_list WHERE schema='main' AND type='table' AND name=? AND wr=0)",[t],|r|r.get(0))?;
            if !valid {
                return Err(Error::InvalidQuery);
            }
        }
        let mut agents = vec!["main".to_string()];
        let mut stmt = db.prepare(
            "SELECT DISTINCT TRIM(agent_id) COLLATE BINARY AS agent FROM cowork_sessions
          WHERE typeof(agent_id)='text' AND length(CAST(agent_id AS BLOB)) BETWEEN 1 AND 256
          AND TRIM(agent_id) COLLATE BINARY NOT IN ('','main') ORDER BY agent LIMIT 128",
        )?;
        for row in stmt.query_map([], |r| r.get::<_, String>(0))? {
            let id = row?;
            if !id.chars().any(char::is_control) && clean(&id) == id {
                agents.push(id)
            }
        }
        drop(stmt);
        let more_agents = agents.len() > 128;
        agents.truncate(128);
        let mut archive = Self {
            db,
            titles: vec![],
            initial: Catalog::default(),
            recent: vec![],
            agents,
            more_agents,
        };
        archive.initial = archive.query(Filter::default(), 0, 500)?;
        archive.recent = archive.initial.rows.clone();
        archive.initial.rows.truncate(PAGE_SIZE);
        archive.titles = archive.recent.iter().map(|e| e.title.clone()).collect();
        Ok(archive)
    }
    /// Always filter before LIMIT. The pinned order matches coworkStore.ts.
    pub fn search(&self, filter: Filter, page: usize) -> Result<Catalog> {
        self.query(filter, page, PAGE_SIZE)
    }
    fn query(&self, mut filter: Filter, page: usize, limit: usize) -> Result<Catalog> {
        let agent = self.agents.get(filter.agent).ok_or(Error::InvalidQuery)?;
        filter.query = filter.query.trim().to_owned();
        if filter.query.len() > 384 || filter.query.contains('\0') {
            return Err(Error::InvalidQuery);
        }
        let offset = i64::try_from(page)
            .ok()
            .and_then(|p| p.checked_mul(PAGE_SIZE as i64))
            .ok_or(Error::InvalidQuery)?;
        let mut stmt=self.db.prepare(
        "SELECT id,substr(title,1,96),pinned,count(*) OVER () FROM cowork_sessions
         WHERE COALESCE(NULLIF(TRIM(agent_id),''),'main') COLLATE BINARY=?1
         AND typeof(id)='text' AND length(CAST(id AS BLOB)) BETWEEN 1 AND 256
         AND typeof(title)='text' AND length(CAST(title AS BLOB))<=8192
         AND (?2=0 OR pinned=1)
         AND id COLLATE BINARY NOT IN (SELECT id FROM cowork_sessions WHERE id IS NOT NULL GROUP BY id COLLATE BINARY HAVING count(*)>1)
         AND (?3='' OR (?4=0 AND instr(lower(title),lower(?3))>0)
           OR (?4=1 AND id COLLATE BINARY IN (SELECT session_id FROM cowork_messages
             WHERE type COLLATE BINARY IN ('user','assistant') AND typeof(content)='text'
             AND length(CAST(content AS BLOB))<=65536 AND instr(lower(content),lower(?3))>0)))
         ORDER BY pinned DESC,CASE WHEN pinned=1 THEN COALESCE(pin_order,updated_at,created_at) END ASC,
         CASE WHEN pinned=0 THEN updated_at END DESC,updated_at DESC,id COLLATE BINARY LIMIT ?5 OFFSET ?6")?;
        let mut result = Catalog {
            filter,
            page,
            ..Default::default()
        };
        let f = &result.filter;
        let needle = if f.body {
            f.query.clone()
        } else {
            String::new()
        };
        let mut rows = stmt.query((agent, f.pinned, &f.query, f.body, limit as i64, offset))?;
        while let Some(r) = rows.next()? {
            let title = clean(&r.get::<_, String>(1)?).replace(['\n', '\t'], " ");
            let title = if title.trim().is_empty() {
                "未命名对话"
            } else {
                title.trim()
            };
            result.total = r.get::<_, i64>(3)? as usize;
            result.rows.push(Entry {
                id: r.get(0)?,
                title: if r.get::<_, bool>(2)? {
                    format!("•  {title}")
                } else {
                    title.into()
                },
                needle: needle.clone(),
            });
        }
        drop(rows);
        if page > 0 && result.rows.is_empty() {
            return Err(Error::InvalidQuery);
        }
        Ok(result)
    }
    pub fn read(&self, index: usize) -> Result<Transcript> {
        let item = self.recent.get(index).ok_or(Error::InvalidQuery)?;
        self.messages(item, 0)
    }
    /// Offset counts only rows represented on preceding pages, even when
    /// the byte budget cut a page short before the 100-message limit.
    pub fn messages(&self, item: &Entry, offset: usize) -> Result<Transcript> {
        self.read_lines(&item.id, &item.needle, offset, false)
    }
    fn read_lines(&self, id: &str, needle: &str, offset: usize, run: bool) -> Result<Transcript> {
        let offset = i64::try_from(offset).map_err(|_| Error::InvalidQuery)?;
        let (table, key) = if run {
            ("subagent_messages", "run_id")
        } else {
            ("cowork_messages", "session_id")
        };
        let mut stmt=self.db.prepare(&format!("SELECT type,CASE WHEN length(CAST(content AS BLOB))<=65536 THEN content END
         FROM {table} WHERE {key}=?1 COLLATE BINARY AND type COLLATE BINARY IN ('user','assistant') AND typeof(content)='text'
         AND (?2='' OR (length(CAST(content AS BLOB))<=65536 AND instr(lower(content),lower(?2))>0))
         ORDER BY COALESCE(sequence,created_at) DESC,created_at DESC,ROWID DESC LIMIT 101 OFFSET ?3"))?;
        let mut more = false;
        let mut lines = vec![];
        let mut size = 0;
        let mut shortened = false;
        for row in stmt.query_map((id, needle, offset), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })? {
            let (role, text) = row?;
            if lines.len() == 100 {
                more = true;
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
                more = true;
                break;
            }
            lines.push((role == "user", text));
        }
        lines.reverse();
        Ok(Transcript {
            lines,
            shortened,
            more,
        })
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub(crate) fn example() -> Result<Self> {
        let db = Connection::open_in_memory()?;
        db.execute_batch("CREATE TABLE cowork_sessions(id TEXT PRIMARY KEY,title,agent_id,pinned,pin_order,created_at,updated_at);
 CREATE TABLE cowork_messages(session_id,type,content,sequence,created_at);
 INSERT INTO cowork_sessions VALUES('a','工作室开放日','main',1,1,1,2),('b','春季刊 · 封面构思','main',0,NULL,1,3),('c','本周项目回顾','main',0,NULL,1,2);
 INSERT INTO cowork_messages VALUES('a','user','帮我安排周六的工作室开放日，给大家留一点自由交流的时间。',1,1),
 ('a','assistant','可以从一杯咖啡开始。上午看作品，下午一起动手。\n\n10:00    签到与自由参观\n10:30    创作者分享与问答\n13:30    小组工作坊\n15:00    自由交流与合影',2,2),
 ('b','user','这次封面想以海为主题。',1,1),('c','user','整理这一周完成的工作。',1,1);
 INSERT INTO cowork_sessions VALUES('d','长对话 · 产品访谈','main',0,NULL,1,1),('e','每周读书会','main',0,NULL,1,0),('f','选题整理','editor',0,NULL,1,1);
 INSERT INTO cowork_messages VALUES('f','user','编辑专用笔记',1,1),('d','tool','隐藏工具内容',0,0);
 WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<102) INSERT INTO cowork_messages SELECT 'd','user','访谈记录 '||i,i,i FROM n;
 CREATE TABLE subagent_runs(id,parent_session_id,agent_id,label,task,status,created_at,messages_persisted);
 CREATE TABLE subagent_messages(run_id,type,content,sequence,created_at);
 INSERT INTO subagent_runs VALUES('r1','a','editor','展签校对','为开放日展览校对展签。','done',1,1),('r2','a','review','清单复核','核对现场物料。','error',2,0);
 INSERT INTO subagent_messages VALUES('r1','assistant','已完成开放日展签校对。',2,2),('r1','user','检查展签',1,1),('r1','tool','PRIVATE',3,3),('r2','user','UNCOMMITTED',1,1);")?;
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

#[cfg(test)]
#[path = "archive/tests.rs"]
mod browsing;
