//! Read-only delegation history. A run is scoped to one unambiguous parent.
//! No execution, metadata deserialization, or implicit promotion to chat.
use super::*;

#[derive(Clone, Debug)]
pub struct Run {
    id: String,
    parent: String,
    pub title: String,
    pub agent: String,
    pub status: &'static str,
    pub task: String,
}
pub struct RunList {
    pub rows: Vec<Run>,
    pub total: usize,
    pub page: usize,
    pub failed_only: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Persisted,
    Child,
    Unavailable,
}

impl Archive {
    fn plain_table(&self, name: &str) -> Result<bool> {
        self.db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_list WHERE schema='main' AND name=? AND type='table' AND wr=0)",[name],|r|r.get(0))
    }
    fn has_field(&self, table: &str, col: &str) -> Result<bool> {
        self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_xinfo(?,'main') WHERE name=? AND hidden=0)",
            [table, col],
            |r| r.get(0),
        )
    }
    pub fn runs(&self, parent: &Entry, page: usize, failed_only: bool) -> Result<RunList> {
        let mut result = RunList {
            rows: vec![],
            total: 0,
            page,
            failed_only,
        };
        if !self.plain_table("subagent_runs")? {
            return Ok(result);
        }
        let offset = i64::try_from(page)
            .ok()
            .and_then(|p| p.checked_mul(PAGE_SIZE as i64))
            .ok_or(Error::InvalidQuery)?;
        let mut stmt=self.db.prepare(
        "SELECT id,substr(coalesce(nullif(trim(label),''),nullif(trim(task),''),'未命名任务'),1,80),
        substr(coalesce(nullif(trim(agent_id),''),'main'),1,80),substr(status,1,16),substr(coalesce(task,''),1,2048),count(*) OVER()
        FROM subagent_runs WHERE parent_session_id COLLATE BINARY=?1 AND (?2=0 OR status COLLATE BINARY='error')
        AND typeof(id)='text' AND length(CAST(id AS BLOB)) BETWEEN 1 AND 256
        AND id COLLATE BINARY NOT IN (SELECT id FROM subagent_runs WHERE id IS NOT NULL GROUP BY id COLLATE BINARY HAVING count(*)>1)
        ORDER BY created_at ASC,id COLLATE BINARY LIMIT ?3 OFFSET ?4")?;
        let mut rows = stmt.query((&parent.id, failed_only, PAGE_SIZE as i64, offset))?;
        while let Some(row) = rows.next()? {
            let one_line = |i| -> Result<String> {
                Ok(clean(&row.get::<_, String>(i)?).replace(['\n', '\t'], " "))
            };
            result.total = row.get::<_, i64>(5)? as usize;
            result.rows.push(Run {
                id: row.get(0)?,
                parent: parent.id.clone(),
                title: one_line(1)?,
                agent: one_line(2)?,
                status: match row.get::<_, Option<String>>(3)?.as_deref() {
                    Some("done") => "完成",
                    Some("error") => "失败",
                    Some("running") => "当时运行中",
                    _ => "未知",
                },
                task: clean(&row.get::<_, String>(4)?),
            });
        }
        if page != 0 && result.rows.is_empty() {
            return Err(Error::InvalidQuery);
        }
        Ok(result)
    }
    pub fn run_messages(&self, run: &Run, offset: usize) -> Result<(Source, Transcript)> {
        if !self.plain_table("subagent_runs")? {
            return Err(Error::InvalidQuery);
        }
        let unique:bool=self.db.query_row("SELECT count(*)=1 AND count(*) FILTER(WHERE parent_session_id COLLATE BINARY=?2)=1 FROM subagent_runs WHERE id COLLATE BINARY=?1",(&run.id,&run.parent),|r|r.get(0))?;
        if !unique {
            return Err(Error::InvalidQuery);
        }
        if self.has_field("subagent_runs", "messages_persisted")?
            && self.plain_table("subagent_messages")?
        {
            let stored:bool=self.db.query_row(
                "SELECT messages_persisted IS 1 AND EXISTS(SELECT 1 FROM subagent_messages WHERE run_id COLLATE BINARY=?1) FROM subagent_runs WHERE id COLLATE BINARY=?1",
                [&run.id],|r|r.get(0))?;
            if stored {
                return Ok((
                    Source::Persisted,
                    self.read_lines(&run.id, "", offset, true)?,
                ));
            }
        }
        if self.has_field("subagent_runs", "child_cowork_session_id")?
            && self.has_field("subagent_runs", "session_key")?
            && self.has_field("cowork_sessions", "parent_session_id")?
            && self.has_field("cowork_sessions", "claude_session_id")?
        {
            let child:Option<String>=self.db.query_row(
                "SELECT min(c.id) FROM subagent_runs r JOIN cowork_sessions c ON c.id COLLATE BINARY=r.child_cowork_session_id
                WHERE r.id COLLATE BINARY=?1 AND c.id COLLATE BINARY<>?2
                AND typeof(c.id)='text' AND length(CAST(c.id AS BLOB)) BETWEEN 1 AND 256
                AND c.parent_session_id COLLATE BINARY=?2
                AND coalesce(nullif(trim(r.agent_id),''),'main') COLLATE BINARY=coalesce(nullif(trim(c.agent_id),''),'main')
                AND typeof(r.session_key)='text' AND length(trim(r.session_key))>0
                AND c.claude_session_id COLLATE BINARY=r.session_key
                AND (SELECT count(*) FROM cowork_sessions d WHERE d.id COLLATE BINARY=c.id)=1
                AND (SELECT count(*) FROM subagent_runs d WHERE d.child_cowork_session_id COLLATE BINARY=c.id)=1",
                (&run.id,&run.parent),|r|r.get(0))?;
            if let Some(id) = child {
                return Ok((Source::Child, self.read_lines(&id, "", offset, false)?));
            }
        }
        Ok((
            Source::Unavailable,
            Transcript {
                lines: vec![],
                more: false,
                shortened: false,
            },
        ))
    }
}
