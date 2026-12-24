use super::*;

fn fixture(sql: &str) -> Archive {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE cowork_sessions(id TEXT,title,agent_id,pinned,pin_order,created_at,updated_at);
    CREATE TABLE cowork_messages(session_id TEXT COLLATE NOCASE,type TEXT COLLATE NOCASE,content,sequence,created_at);").unwrap();
    db.execute_batch(sql).unwrap();
    db.execute_batch("PRAGMA query_only=ON;PRAGMA trusted_schema=OFF;BEGIN")
        .unwrap();
    Archive::index(db).unwrap()
}

#[test]
fn search_before_limit_preserves_order_and_literals() {
    let db = fixture(
        "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<520)
     INSERT INTO cowork_sessions SELECT 's'||i, '工作 '||i, NULL,0,NULL,0,i FROM n;
     INSERT INTO cowork_sessions VALUES ('old',printf('%0110d',0)||'Deep %_',' ',0,NULL,0,-1),
     ('pin2','后置顶','main',1,2,1,2),('pin1','先置顶','main',1,1,1,1);",
    );
    assert_eq!(db.titles.len(), 500);
    assert_eq!(db.initial.total, 523);
    assert_eq!(&db.titles[..2], ["•  先置顶", "•  后置顶"]);
    let last = db.search(Filter::default(), 130).unwrap();
    assert_eq!(last.rows.last().unwrap().id, "old");
    assert_eq!(
        db.search(
            Filter {
                pinned: true,
                ..Default::default()
            },
            0
        )
        .unwrap()
        .total,
        2
    );
    let f = Filter {
        query: " deep %_ ".into(),
        ..Default::default()
    };
    assert_eq!(db.search(f, 0).unwrap().rows[0].id, "old");
    assert!(db.search(Filter::default(), usize::MAX).is_err());
}

#[test]
fn exact_roles_and_agent_boundaries() {
    let db = fixture(
        "INSERT INTO cowork_sessions VALUES
      ('x','A','main',0,NULL,0,0),('X','B',' editor ',0,NULL,0,0),
      ('dup','C','editor',0,NULL,0,0),('dup','D','main',0,NULL,0,0);
      INSERT INTO cowork_messages VALUES
      ('X','user','other',1,1),('x','USER','hidden',2,2),('x','tool','hidden',3,3),
      ('x','system','hidden',4,4),('dup','assistant','hidden',1,1),
      ('x','user','visible',5,5),('x','assistant','answer',6,6);",
    );
    assert_eq!(db.agents, ["main", "editor"]);
    assert_eq!(db.titles, ["A"]);
    assert_eq!(db.read(0).unwrap().lines.len(), 2);
    let search = |agent, s: &str| {
        db.search(
            Filter {
                agent,
                body: true,
                query: s.into(),
                ..Default::default()
            },
            0,
        )
    };
    for s in ["other", "hidden", "%", "_", "' OR 1=1 --"] {
        assert_eq!(search(0, s).unwrap().total, 0);
    }
    assert!(search(2, "").is_err());
    assert_eq!(search(1, "other").unwrap().rows[0].title, "B");
    let hits = search(0, "ANSWER").unwrap();
    assert_eq!(
        db.messages(&hits.rows[0], 0).unwrap().lines,
        [(false, "answer".into())]
    );
}

#[test]
fn pages_cover_every_row_even_when_byte_budget_wins() {
    let db=fixture("INSERT INTO cowork_sessions VALUES('x','A',NULL,0,NULL,0,0);
     WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<212)
     INSERT INTO cowork_messages SELECT 'x','assistant',i||':'||CASE WHEN i>204 THEN printf('%060000d',0) ELSE '' END,1,1 FROM n;");
    let item = &db.initial.rows[0];
    let mut seen = vec![];
    loop {
        let t = db.messages(item, seen.len()).unwrap();
        if seen.is_empty() {
            assert_eq!(t.lines.len(), 4)
        }
        assert!(!t.lines.is_empty());
        seen.extend(
            t.lines
                .iter()
                .rev()
                .map(|(_, s)| s.split(':').next().unwrap().parse::<usize>().unwrap()),
        );
        if !t.more {
            break;
        }
    }
    assert_eq!(seen, (1..=212).rev().collect::<Vec<_>>());
}

#[test]
fn benchmark_archive_search() {
    let db = fixture(
        "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<1000)
     INSERT INTO cowork_sessions SELECT 's'||i,'项目 '||i,'main',0,NULL,1,i FROM n;
     WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<100000)
     INSERT INTO cowork_messages SELECT 's'||(1+i%1000),'user','示例正文 '||i,i,i FROM n;",
    );
    for (body, query) in [(false, "项目 10"), (true, "示例正文 100000")] {
        let mut samples = vec![];
        for _ in 0..5 {
            let start = std::time::Instant::now();
            let results = db
                .search(
                    Filter {
                        body,
                        query: query.into(),
                        ..Default::default()
                    },
                    0,
                )
                .unwrap();
            samples.push(start.elapsed().as_micros());
            assert_eq!(results.total, if body { 1 } else { 12 });
        }
        samples.sort_unstable();
        println!(
            "archive 1000 sessions, 100000 messages, body={body}, median_us={}",
            samples[2]
        );
    }
}

const RUN_SCHEMA:&str="
ALTER TABLE cowork_sessions ADD COLUMN parent_session_id;
ALTER TABLE cowork_sessions ADD COLUMN claude_session_id;
INSERT INTO cowork_sessions VALUES('p','Parent','main',1,1,0,0,NULL,NULL),('c','Child','editor',0,0,1,1,'p','key');
INSERT INTO cowork_messages VALUES('c','assistant','child copy',1,1);
CREATE TABLE subagent_runs(id TEXT COLLATE NOCASE,parent_session_id TEXT COLLATE NOCASE,agent_id,label,task,status,created_at,messages_persisted,child_cowork_session_id,session_key);
CREATE TABLE subagent_messages(run_id TEXT COLLATE NOCASE,type TEXT COLLATE NOCASE,content,sequence,created_at);
INSERT INTO subagent_runs VALUES ('r','p','editor','Review','task','done',1,1,'c','key');
";
#[test]
fn persisted_only_once_and_exact_roles() {
    let db=fixture(&format!("{RUN_SCHEMA}
      INSERT INTO subagent_messages VALUES ('r','assistant','ok',2,0),('r','user','go',1,1),('r','tool','hidden',3,1),('R','user','other',1,1),('r','USER','invalid',2,1);"));
    let list = db.runs(&db.initial.rows[0], 0, false).unwrap();
    let (source, t) = db.run_messages(&list.rows[0], 0).unwrap();
    assert_eq!(source, runs::Source::Persisted);
    assert_eq!(t.lines, [(true, "go".into()), (false, "ok".into())]);
}
#[test]
fn materialized_child_requires_all_links() {
    for change in [
        "",
        "UPDATE cowork_sessions SET parent_session_id='P' WHERE id='c'",
        "UPDATE cowork_sessions SET agent_id='other' WHERE id='c'",
        "UPDATE subagent_runs SET session_key='wrong'",
        "INSERT INTO subagent_runs SELECT 's','p','editor','second','task','done',2,0,'c','key'",
        "INSERT INTO cowork_sessions SELECT * FROM cowork_sessions WHERE id='c'",
    ] {
        let db=fixture(&format!("{RUN_SCHEMA} UPDATE subagent_runs SET messages_persisted=0; INSERT INTO subagent_messages VALUES('r','assistant','uncommitted',1,1);{change};"));
        let list = db.runs(&db.initial.rows[0], 0, false).unwrap();
        let (source, t) = db.run_messages(&list.rows[0], 0).unwrap();
        if change.is_empty() {
            assert_eq!(source, runs::Source::Child);
            assert_eq!(t.lines, [(false, "child copy".into())]);
        } else {
            assert_eq!(source, runs::Source::Unavailable);
            assert!(t.lines.is_empty());
        }
    }
}
#[test]
fn scope_order_filter_and_pages() {
    let db=fixture(&format!("{RUN_SCHEMA}
      INSERT INTO subagent_runs(id,parent_session_id,label,task,status,created_at) VALUES
      ('dup','p','bad','x','error',2),('dup','other','bad','x','error',2),('x','P','bad','x','error',0),
      ('b','p','one','x','running',2),('e','p','five','x','error',5),('d','p','four','x','done',4),('c','p','three','x','error',3);
      WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<102)
      INSERT INTO subagent_messages SELECT 'r','user','row '||i,i,i FROM n;"));
    let parent = &db.initial.rows[0];
    let first = db.runs(parent, 0, false).unwrap();
    assert_eq!(first.total, 5);
    assert_eq!(first.rows[1].status, "当时运行中");
    assert_eq!(db.runs(parent, 1, false).unwrap().rows[0].title, "five");
    assert_eq!(db.runs(parent, 0, true).unwrap().total, 2);
    assert!(db.runs(parent, usize::MAX, false).is_err());
    assert!(db.run_messages(&first.rows[0], 0).unwrap().1.more);
    assert_eq!(
        db.run_messages(&first.rows[0], 100).unwrap().1.lines.len(),
        2
    );
}
#[test]
fn missing_optional_tables_and_views() {
    let db=fixture("INSERT INTO cowork_sessions VALUES('p','test',NULL,0,NULL,1,1); CREATE VIEW subagent_runs AS SELECT 'x' AS id;");
    assert_eq!(db.runs(&db.initial.rows[0], 0, false).unwrap().total, 0);
    let db=fixture(&format!("{RUN_SCHEMA} DROP TABLE subagent_messages; ALTER TABLE subagent_runs DROP COLUMN messages_persisted; ALTER TABLE subagent_runs DROP COLUMN child_cowork_session_id;"));
    let list = db.runs(&db.initial.rows[0], 0, false).unwrap();
    assert_eq!(
        db.run_messages(&list.rows[0], 0).unwrap().0,
        runs::Source::Unavailable
    );
}

const FORKS: &str = r#"
ALTER TABLE cowork_sessions ADD COLUMN goal_json;
ALTER TABLE cowork_sessions ADD COLUMN fork_mode;
ALTER TABLE cowork_sessions ADD COLUMN parent_session_id;
INSERT INTO cowork_sessions VALUES('p','Parent','main',1,1,0,0,'{"id":"g","objective":"Ship","status":"paused","createdAt":1,"updatedAt":3,"tokensUsed":325.9,"tokenBudget":1000,"continuationTurns":2,"lastStatusNote":"Waiting","extra":"SECRET"}',NULL,NULL),
('c','Child',NULL,0,NULL,1,1,'bad','conversation','p'),('wrong','Other','editor',0,NULL,2,2,NULL,'worktree','p'),
('task','Agent','main',0,NULL,3,3,NULL,'none','p'),('dup','Dup','main',0,NULL,4,4,NULL,'worktree','p'),('dup','Dup2','main',0,NULL,4,4,NULL,'worktree','p');
"#;
#[test]
fn goals_and_fork_boundaries() {
    use super::context::GoalRead;
    let db = fixture(FORKS);
    let root = db.context(&db.initial.rows[0], 0).unwrap();
    assert_eq!(root.branches.len(), 1);
    let summary = root.summary();
    assert!(
        summary.contains("325 / 1000")
            && summary.contains("Waiting")
            && !summary.contains("SECRET")
    );
    let child = db.context(&root.branches[0], 0).unwrap();
    assert_eq!(child.goal, GoalRead::Invalid);
    assert_eq!(child.mode, "会话分叉");
    assert_eq!(child.parent.unwrap().id, "p");
}
#[test]
fn goal_variants_and_legacy_optional_columns() {
    use super::context::GoalRead;
    let db = fixture("INSERT INTO cowork_sessions VALUES('a','Legacy',NULL,0,NULL,1,1);");
    assert_eq!(
        db.context(&db.initial.rows[0], 0).unwrap().goal,
        GoalRead::Absent
    );
    for state in [
        "active",
        "paused",
        "blocked",
        "budget_limited",
        "usage_limited",
        "complete",
        "fake",
    ] {
        let db = fixture(&FORKS.replace("paused", state).replace("325.9", "-2"));
        let ctx = db.context(&db.initial.rows[0], 0).unwrap();
        if state == "fake" {
            assert_eq!(ctx.goal, GoalRead::Invalid)
        } else {
            assert!(ctx.summary().contains(" 0 / 1000"))
        }
    }
}
#[test]
fn worktree_links_page_without_using_paths() {
    let db=fixture(&format!("{FORKS} WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<15)
      INSERT INTO cowork_sessions SELECT 'f'||i,'Task '||i,'main',0,NULL,1,i,NULL,'worktree','p' FROM n;"));
    let root = &db.initial.rows[0];
    let a = db.context(root, 0).unwrap();
    let b = db.context(root, 1).unwrap();
    assert!(a.more && !b.more);
    assert_eq!(a.branches.len() + b.branches.len(), 16);
    assert_eq!(db.context(&a.branches[0], 0).unwrap().mode, "工作树分叉");
    assert!(db.context(root, usize::MAX).is_err());
}
