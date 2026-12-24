//! Project only goal fields and same-agent fork edges. Never expose workspace
//! paths, Git refs, system prompts, credentials, or arbitrary JSON fields.
use super::*;
use serde_json::Value;

#[derive(Debug, PartialEq)]
pub struct Goal {
    pub objective: String,
    pub state: &'static str,
    pub used: u64,
    pub budget: Option<u64>,
    pub turns: Option<u64>,
    pub note: Option<String>,
}
#[derive(Debug, PartialEq)]
pub enum GoalRead {
    Absent,
    Invalid,
    Valid(Goal),
}
#[derive(Debug)]
pub struct Context {
    pub goal: GoalRead,
    pub parent: Option<Entry>,
    pub mode: &'static str,
    pub branches: Vec<Entry>,
    pub more: bool,
    pub page: usize,
}
fn required(v: &Value, key: &str) -> Option<String> {
    let s = clean(v.get(key)?.as_str()?);
    (!s.trim().is_empty()).then_some(s)
}
fn parse(raw: &str) -> Option<Goal> {
    let v: Value = serde_json::from_str(raw).ok()?;
    required(&v, "id")?;
    v["createdAt"].as_f64()?;
    v["updatedAt"].as_f64()?;
    let state = match v["status"].as_str()? {
        "active" => "当时进行中",
        "paused" => "已暂停",
        "blocked" => "受阻",
        "usage_limited" => "用量受限",
        "budget_limited" => "预算受限",
        "complete" => "已完成",
        _ => return None,
    };
    let n = |k: &str| v[k].as_f64().map(|x| x.max(0.).floor() as u64);
    Some(Goal {
        objective: required(&v, "objective")?,
        state,
        used: n("tokensUsed").unwrap_or(0),
        budget: n("tokenBudget"),
        turns: n("continuationTurns"),
        note: required(&v, "lastStatusNote"),
    })
}
fn snippet(s: &str) -> String {
    let mut out = s.chars().take(800).collect::<String>();
    if out.len() < s.len() {
        out.push('…')
    }
    out
}
impl Context {
    pub fn summary(&self) -> String {
        let goal = match &self.goal {
            GoalRead::Absent => "未记录目标".into(),
            GoalRead::Invalid => "目标字段损坏或过大，未展示".into(),
            GoalRead::Valid(g) => {
                let budget = g.budget.map_or(String::new(), |n| format!(" / {n}"));
                let turns = g
                    .turns
                    .map_or(String::new(), |n| format!("    ·    续行 {n} 轮"));
                let note = g.note.as_ref().map_or(String::new(), |s| {
                    format!("\r\n\r\n状态说明\r\n{}", snippet(s))
                });
                format!(
                    "{}    ·    {}{} tokens{turns}\r\n\r\n{}{note}",
                    g.state,
                    g.used,
                    budget,
                    snippet(&g.objective)
                )
            }
        };
        let origin = self
            .parent
            .as_ref()
            .map_or("无可核验的同智能体来源", |e| e.title.as_str());
        format!("{goal}\r\n\r\n{}    ·    {origin}", self.mode)
    }
}
pub const BRANCH_PAGE: usize = 12;
impl Archive {
    pub fn context(&self, item: &Entry, page: usize) -> Result<Context> {
        let has = |key| self.has_field("cowork_sessions", key);
        let goal = if has("goal_json")? {
            let raw:Option<String>=self.db.query_row("SELECT CASE WHEN goal_json IS NULL THEN NULL WHEN typeof(goal_json)='text' AND length(CAST(goal_json AS BLOB))<=65536 THEN goal_json ELSE '' END FROM cowork_sessions WHERE id COLLATE BINARY=?",[&item.id],|r|r.get(0))?;
            raw.map_or(GoalRead::Absent, |v| {
                parse(&v).map_or(GoalRead::Invalid, GoalRead::Valid)
            })
        } else {
            GoalRead::Absent
        };
        let mut result = Context {
            goal,
            parent: None,
            mode: "原始或旧版会话",
            branches: vec![],
            more: false,
            page,
        };
        if !has("fork_mode")? || !has("parent_session_id")? {
            return Ok(result);
        }
        let mode: Option<String> = self.db.query_row(
            "SELECT substr(fork_mode,1,20) FROM cowork_sessions WHERE id COLLATE BINARY=?",
            [&item.id],
            |r| r.get(0),
        )?;
        result.mode = match mode.as_deref() {
            Some("conversation") => "会话分叉",
            Some("worktree") => "工作树分叉",
            _ => "普通会话",
        };
        let offset = i64::try_from(page)
            .ok()
            .and_then(|p| p.checked_mul(BRANCH_PAGE as i64))
            .ok_or(Error::InvalidQuery)?;
        let edges = |up: bool| -> Result<Vec<Entry>> {
            let relation = if up {
                "s.parent_session_id COLLATE BINARY=t.id AND s.fork_mode COLLATE BINARY IN ('conversation','worktree')"
            } else {
                "t.parent_session_id COLLATE BINARY=s.id AND t.fork_mode COLLATE BINARY IN ('conversation','worktree')"
            };
            let mut stmt=self.db.prepare(&format!("SELECT t.id,substr(t.title,1,96) FROM cowork_sessions s JOIN cowork_sessions t ON {relation}
              WHERE s.id COLLATE BINARY=?1 AND s.id COLLATE BINARY<>t.id
              AND coalesce(nullif(trim(s.agent_id),''),'main') COLLATE BINARY=coalesce(nullif(trim(t.agent_id),''),'main')
              AND typeof(t.id)='text' AND length(CAST(t.id AS BLOB)) BETWEEN 1 AND 256
              AND typeof(t.title)='text' AND length(CAST(t.title AS BLOB))<=8192
              AND t.id COLLATE BINARY NOT IN (SELECT id FROM cowork_sessions WHERE id IS NOT NULL GROUP BY id COLLATE BINARY HAVING count(*)>1)
              ORDER BY t.updated_at DESC,t.id COLLATE BINARY LIMIT ?2 OFFSET ?3"))?;
            let rows = stmt.query_map(
                (
                    &item.id,
                    (BRANCH_PAGE + 1) as i64,
                    if up { 0 } else { offset },
                ),
                |r| {
                    let title = clean(&r.get::<_, String>(1)?).replace(['\n', '\t'], " ");
                    Ok(Entry {
                        id: r.get(0)?,
                        title: if title.trim().is_empty() {
                            "未命名对话".into()
                        } else {
                            title
                        },
                        needle: String::new(),
                    })
                },
            )?;
            rows.collect()
        };
        result.parent = edges(true)?.into_iter().next();
        result.branches = edges(false)?;
        result.more = result.branches.len() > BRANCH_PAGE;
        result.branches.truncate(BRANCH_PAGE);
        Ok(result)
    }
}
