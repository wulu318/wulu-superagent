//! Offline inventory only. Column names and relationship names in the
//! report come from this allowlist. Never output arbitrary schema or values.
use super::*;
const SHAPES: &[(&str, &str)] = &[
    ("kv", "key value"),
    (
        "cowork_sessions",
        "id title agent_id pinned pin_order created_at updated_at",
    ),
    (
        "cowork_messages",
        "session_id type content sequence created_at",
    ),
    (
        "cowork_session_capsules",
        "session_id version revision capsule_json",
    ),
    ("cowork_config", "key value"),
    ("agents", "id name enabled skill_ids"),
    ("mcp_servers", "id enabled transport_type config_json"),
    ("mcp_launch_resolutions", "server_id status resolver_kind"),
    ("user_plugins", "plugin_id source version enabled"),
    ("user_memories", "id text confidence status"),
    ("user_memory_sources", "id memory_id role is_active"),
    ("subagent_runs", "id parent_session_id agent_id status"),
    ("subagent_messages", "id run_id type content sequence"),
    ("im_config", "key value"),
    (
        "im_session_mappings",
        "im_conversation_id platform cowork_session_id agent_id",
    ),
    ("scheduled_task_meta", "task_id origin binding"),
    ("scheduled_tasks", "id name"),
    ("scheduled_task_runs", "id task_id"),
];
const LINKS: &[(&str, &str, &str)] = &[
    ("cowork_messages", "session_id", "cowork_sessions"),
    ("cowork_session_capsules", "session_id", "cowork_sessions"),
    ("mcp_launch_resolutions", "server_id", "mcp_servers"),
    ("user_memory_sources", "memory_id", "user_memories"),
    ("subagent_runs", "parent_session_id", "cowork_sessions"),
    ("subagent_messages", "run_id", "subagent_runs"),
    (
        "im_session_mappings",
        "cowork_session_id",
        "cowork_sessions",
    ),
    ("scheduled_task_runs", "task_id", "scheduled_tasks"),
];

pub(super) fn inspect(db: &Connection, counts: &Value) -> Result<Value> {
    let mut shape = json!({});
    let mut links = json!({});
    let mut available = std::collections::HashSet::new();
    for &(table, expected) in SHAPES {
        if counts[table].is_null() {
            shape[table] = json!({"state":"absentOrUnsupported"});
            continue;
        }
        let mut missing = vec![];
        for col in expected.split_ascii_whitespace() {
            let present:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_xinfo(?1,'main') WHERE name=?2 COLLATE NOCASE AND hidden=0)",[table,col],|r|r.get(0))?;
            if present {
                available.insert((table, col));
            } else {
                missing.push(col)
            }
        }
        shape[table] = json!({"state":if missing.is_empty(){"columnsPresent"}else{"missingColumns"},"missing":missing});
    }
    for &(child, key, parent) in LINKS {
        let name = format!("{child}.{key}");
        links[&name] = if available.contains(&(child, key)) && available.contains(&(parent, "id")) {
            // Materialize parent IDs once even if a legacy DB lacks indexes.
            let sql=format!("SELECT count(*) FROM main.{child} WHERE {key} IS NOT NULL AND {key} COLLATE BINARY NOT IN (SELECT id FROM main.{parent} WHERE id IS NOT NULL)");
            let missing: i64 = db.query_row(&sql, [], |r| r.get(0))?;
            json!(missing)
        } else {
            Value::Null
        };
    }
    Ok(json!({"version":1,"tables":shape,"unmatchedReferences":links}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manifest_matches_inventory() {
        assert_eq!(
            SHAPES.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
            TABLES
        );
        for &(child, key, parent) in LINKS {
            for (table, col) in [(child, key), (parent, "id")] {
                assert!(SHAPES.iter().any(
                    |&(t, cols)| t == table && cols.split_ascii_whitespace().any(|c| c == col)
                ));
            }
        }
    }
    #[test]
    fn missing_columns_and_orphans_are_distinct_and_private() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE kv(key,value);
         CREATE TABLE cowork_sessions(id,private_name);
         CREATE TABLE cowork_messages(session_id,content);
         CREATE TABLE im_session_mappings(cowork_session_id);
         CREATE TABLE mcp_servers(id);
         CREATE VIEW mcp_launch_resolutions AS SELECT 'SECRET' AS server_id;
         INSERT INTO cowork_sessions VALUES('a','SECRET');
         INSERT INTO cowork_messages VALUES('a','SECRET'),('A','SECRET'),('missing','SECRET');
         INSERT INTO im_session_mappings VALUES('a');PRAGMA query_only=ON;",
        )
        .unwrap();
        let report = report(&db).unwrap();
        let i = &report["inventory"];
        assert_eq!(i["tables"]["cowork_messages"]["state"], "missingColumns");
        assert_eq!(
            i["tables"]["mcp_launch_resolutions"]["state"],
            "absentOrUnsupported"
        );
        assert_eq!(i["unmatchedReferences"]["cowork_messages.session_id"], 2);
        assert_eq!(
            i["unmatchedReferences"]["im_session_mappings.cowork_session_id"],
            0
        );
        assert!(i["unmatchedReferences"]["mcp_launch_resolutions.server_id"].is_null());
        assert!(
            !report.to_string().contains("SECRET") && !report.to_string().contains("private_name")
        );
    }
}
