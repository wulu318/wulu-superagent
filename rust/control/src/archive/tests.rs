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
