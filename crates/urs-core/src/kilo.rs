//! Adaptador Kilo (SQLite RO: `session`/`message`/`part`, todo en `data` JSON).
//!
//! Verificado contra `~/.local/share/kilo/kilo.db` (9 sesiones reales).
//! Kilo comparte la *forma* de OpenCode pero no los nombres de tabla/columna;
//! el núcleo común (RO + busy_timeout + última sesión) vive en `sqlite_family`.
//! ponytail: lector Kilo propio; unificar con ZCode/MiMo cuando exista corpus real de esos.

use crate::sqlite_family::{self, SqliteVariant};
use crate::{
    Adapter, CanonicalGraph, CanonicalNode, ContentBlock, Kind, LossAccounting, UrsError, Usage,
};
use rusqlite::Connection;
use serde_json::json;
use std::path::Path;

pub struct KiloAdapter;

impl KiloAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for KiloAdapter {
    fn default() -> Self {
        Self::new()
    }
}

fn schema(field: &'static str, e: impl std::fmt::Display) -> UrsError {
    UrsError::Schema {
        field,
        msg: e.to_string(),
    }
}

fn io_err(path: &Path, e: std::io::Error) -> UrsError {
    UrsError::Io {
        path: path.to_path_buf(),
        source: e,
    }
}

fn text_block(t: &str) -> ContentBlock {
    ContentBlock {
        block_type: "text".into(),
        text: Some(t.to_string()),
        call_id: None,
        tool: None,
        arguments: None,
        is_error: false,
    }
}

impl Adapter for KiloAdapter {
    fn harness_id(&self) -> &'static str {
        "kilo"
    }

    fn decode(&self, source: &Path) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
        decode_db(source, SqliteVariant::Kilo)
    }

    fn encode(&self, graph: &CanonicalGraph, out: &Path) -> Result<LossAccounting, UrsError> {
        encode_db(graph, out, "kilo.db")
    }
}

pub(crate) fn decode_db(
    source: &Path,
    variant: SqliteVariant,
) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
    let con = sqlite_family::open_ro(source)?;
    let sid = sqlite_family::latest_session(&con, variant)?;
    decode_session(&con, &sid)
}

pub(crate) fn encode_db(
    graph: &CanonicalGraph,
    out: &Path,
    db_name: &str,
) -> Result<LossAccounting, UrsError> {
    graph.validate()?;
    std::fs::create_dir_all(out).map_err(|e| io_err(out, e))?;
    let dest = out.join(db_name);
    if dest.exists() {
        std::fs::remove_file(&dest).map_err(|e| io_err(&dest, e))?;
    }
    let con = Connection::open(&dest).map_err(|e| schema("kilo.db", e))?;
    con.execute_batch(
            "CREATE TABLE session (id TEXT PRIMARY KEY, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, title TEXT NOT NULL, version TEXT NOT NULL, project_id TEXT NOT NULL, slug TEXT NOT NULL, directory TEXT NOT NULL);
             CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL);
             CREATE TABLE part (id TEXT PRIMARY KEY, message_id TEXT NOT NULL, session_id TEXT NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL);",
        )
        .map_err(|e| schema("schema", e))?;
    let sid = format!("ses_urs{}", uuid::Uuid::now_v7().simple());
    con.execute(
            "INSERT INTO session (id,time_created,time_updated,title,version,project_id,slug,directory) VALUES (?1,0,0,'urs','0.1.0','urs','urs','.')",
            rusqlite::params![sid],
        )
        .map_err(|e| schema("session", e))?;
    let mut losses = LossAccounting::default();
    for node in &graph.nodes {
        let mid = format!("msg_urs{:06}", node.seq);
        let data = message_data(node, &mut losses);
        con.execute(
                "INSERT INTO message (id,session_id,time_created,time_updated,data) VALUES (?1,?2,?3,?3,?4)",
                rusqlite::params![mid, sid, node.timestamp_unix_ms, data],
            )
            .map_err(|e| schema("message", e))?;
        for (i, c) in node.content.iter().enumerate() {
            let pid = format!("prt_urs{:06}{:03}", node.seq, i);
            let pdata = part_data(c, &node.node_id, &mut losses);
            con.execute(
                    "INSERT INTO part (id,message_id,session_id,time_created,time_updated,data) VALUES (?1,?2,?3,?4,?4,?5)",
                    rusqlite::params![pid, mid, sid, node.timestamp_unix_ms, pdata],
                )
                .map_err(|e| schema("part", e))?;
        }
    }
    Ok(losses)
}

fn message_data(node: &CanonicalNode, losses: &mut LossAccounting) -> String {
    let role = match node.kind {
        Kind::UserMessage => "user",
        Kind::AssistantMessage => {
            if node.actor_role == "system" {
                "system"
            } else {
                "assistant"
            }
        }
        Kind::ToolCall | Kind::ToolResult | Kind::Reasoning => {
            losses.add(
                Some(node.node_id.clone()),
                "kind",
                "kind folds into assistant in kilo, counted",
            );
            "assistant"
        }
    };
    json!({
        "role": role,
        "time": {"created": node.timestamp_unix_ms},
        "modelID": node.actor_model.clone().unwrap_or_default(),
        "providerID": node.actor_provider.clone().unwrap_or_default(),
    })
    .to_string()
}

fn part_data(c: &ContentBlock, node_id: &str, losses: &mut LossAccounting) -> String {
    match c.block_type.as_str() {
        "text" => json!({"type":"text","text": c.text.clone().unwrap_or_default()}).to_string(),
        "tool_call" => {
            let status = if c.is_error { "error" } else { "completed" };
            let mut state = serde_json::Map::new();
            state.insert("status".into(), json!(status));
            if let Some(a) = &c.arguments {
                state.insert("input".into(), a.clone());
            }
            if let Some(t) = &c.text {
                state.insert("output".into(), json!(t));
            }
            json!({
                "type":"tool",
                "tool": c.tool.clone().unwrap_or_default(),
                "callID": c.call_id.clone().unwrap_or_default(),
                "state": state,
            })
            .to_string()
        }
        "thinking" => {
            json!({"type":"reasoning","text": c.text.clone().unwrap_or_default()}).to_string()
        }
        other => {
            losses.add(
                Some(node_id.to_string()),
                other,
                "block not encodable to kilo, counted",
            );
            json!({"type":"text","text":""}).to_string()
        }
    }
}

fn decode_session(
    con: &Connection,
    sid: &str,
) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
    let mut stmt = con
        .prepare("SELECT id, time_created, data FROM message WHERE session_id=?1 ORDER BY time_created ASC, id ASC")
        .map_err(|e| schema("message", e))?;
    let mut pstmt = con
        .prepare("SELECT data FROM part WHERE message_id=?1 ORDER BY time_created ASC, id ASC")
        .map_err(|e| schema("part", e))?;
    let rows = stmt
        .query_map(rusqlite::params![sid], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| schema("message", e))?;
    let mut graph = CanonicalGraph { nodes: Vec::new() };
    let mut losses = LossAccounting::default();
    let mut last_node: Option<String> = None;
    for row in rows {
        let (mid, mtime, data) = row.map_err(|e| schema("message row", e))?;
        let v: serde_json::Value = serde_json::from_str(&data).unwrap_or_else(|_| json!({}));
        let role = v.get("role").and_then(|x| x.as_str()).unwrap_or("");
        let (kind, actor_role) = match role {
            "user" => (Kind::UserMessage, "user"),
            "assistant" => (Kind::AssistantMessage, "assistant"),
            "system" => (Kind::AssistantMessage, "system"),
            other => {
                losses.add(None, other, "non-portable role, counted");
                continue;
            }
        };
        let node_id = CanonicalNode::new_id_pub();
        let mut content: Vec<ContentBlock> = Vec::new();
        let prows = pstmt
            .query_map(rusqlite::params![mid], |r| r.get::<_, String>(0))
            .map_err(|e| schema("part", e))?;
        for prow in prows {
            let pdata = prow.map_err(|e| schema("part row", e))?;
            let pv: serde_json::Value = serde_json::from_str(&pdata).unwrap_or_else(|_| json!({}));
            match pv.get("type").and_then(|x| x.as_str()).unwrap_or("") {
                "text" => {
                    if let Some(t) = pv.get("text").and_then(|x| x.as_str()) {
                        content.push(text_block(t));
                    }
                }
                "reasoning" => losses.add(
                    Some(node_id.clone()),
                    "reasoning_block",
                    "provider_state Fase 3, counted",
                ),
                "tool" => {
                    let state = pv.get("state");
                    let output = state
                        .and_then(|s| s.get("output"))
                        .and_then(|o| o.as_str())
                        .map(str::to_string)
                        .or_else(|| {
                            state
                                .and_then(|s| s.get("content"))
                                .and_then(|c| c.as_array())
                                .map(|a| {
                                    a.iter()
                                        .filter_map(|p| {
                                            p.get("text")
                                                .and_then(|t| t.as_str())
                                                .map(str::to_string)
                                        })
                                        .collect::<Vec<_>>()
                                        .join("")
                                })
                        });
                    content.push(ContentBlock {
                        block_type: "tool_call".into(),
                        text: output.filter(|s| !s.is_empty()),
                        call_id: pv
                            .get("callID")
                            .and_then(|x| x.as_str())
                            .map(str::to_string),
                        tool: pv.get("tool").and_then(|x| x.as_str()).map(str::to_string),
                        arguments: state.and_then(|s| s.get("input")).cloned(),
                        is_error: state.and_then(|s| s.get("status")).and_then(|x| x.as_str())
                            == Some("error"),
                    });
                }
                other => losses.add(
                    Some(node_id.clone()),
                    other,
                    "non-portable part type, counted",
                ),
            }
        }
        let ts = v
            .get("time")
            .and_then(|t| t.get("created"))
            .and_then(|t| t.as_i64())
            .unwrap_or(mtime);
        let seq = graph.nodes.len() as u64;
        graph.nodes.push(CanonicalNode {
            node_id: node_id.clone(),
            parent_id: last_node.clone(),
            logical_parent_id: None,
            seq,
            timestamp_unix_ms: ts,
            kind,
            actor_role: actor_role.to_string(),
            actor_provider: v
                .get("providerID")
                .and_then(|x| x.as_str())
                .map(str::to_string),
            actor_model: v
                .get("modelID")
                .and_then(|x| x.as_str())
                .map(str::to_string),
            content,
            usage: Usage::default(),
            stop_reason: None,
            extensions: json!({}),
        });
        last_node = Some(node_id);
    }
    graph.validate()?;
    Ok((graph, losses))
}
