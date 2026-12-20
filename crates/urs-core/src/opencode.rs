//! Adaptador OpenCode v2 (session_v2/session_message/session_part, SQLite RO).
//! corpus local verificado: opencode v2.6.6, DB v2 (no v1 del prompt original).

use crate::{
    Adapter, CanonicalGraph, CanonicalNode, ContentBlock, Kind, LossAccounting, UrsError, Usage,
};
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

pub struct OpenCodeAdapter;

impl OpenCodeAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for OpenCodeAdapter {
    fn default() -> Self {
        Self::new()
    }
}

fn io_err(path: &Path, e: std::io::Error) -> UrsError {
    UrsError::Io {
        path: path.to_path_buf(),
        source: e,
    }
}

impl Adapter for OpenCodeAdapter {
    fn harness_id(&self) -> &'static str {
        "opencode"
    }

    /// `source` = ruta a la .db; se lee la única sesión completa presente
    /// (o la primera por id si hay varias). Siempre RO + busy_timeout.
    fn decode(&self, source: &Path) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
        let con =
            Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| {
                UrsError::Schema {
                    field: "opencode.db",
                    msg: e.to_string(),
                }
            })?;
        con.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|e| UrsError::Schema {
                field: "busy_timeout",
                msg: e.to_string(),
            })?;
        let sid: String = con
            .query_row(
                "SELECT id FROM session_v2 ORDER BY time_created DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .map_err(|e| UrsError::Schema {
                field: "session_v2",
                msg: e.to_string(),
            })?;
        decode_session(&con, &sid, source)
    }

    fn encode(&self, graph: &CanonicalGraph, out: &Path) -> Result<LossAccounting, UrsError> {
        graph.validate()?;
        std::fs::create_dir_all(out).map_err(|e| io_err(out, e))?;
        // ponytail: escribe copia nueva .db en staging, nunca la viva; upgrade = CLI `opencode import` en Fase 2
        let dest = out.join("opencode.db");
        if dest.exists() {
            std::fs::remove_file(&dest).map_err(|e| io_err(&dest, e))?;
        }
        let con = Connection::open(&dest).map_err(|e| UrsError::Schema {
            field: "opencode.db",
            msg: e.to_string(),
        })?;
        con.execute_batch(
            "CREATE TABLE session_v2 (id TEXT PRIMARY KEY, project_id TEXT NOT NULL, slug TEXT NOT NULL, directory TEXT NOT NULL, version TEXT NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL);
             CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, type TEXT NOT NULL, seq INTEGER NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL);
             CREATE TABLE session_part (message_id TEXT NOT NULL, session_id TEXT NOT NULL, ordinal INTEGER NOT NULL, type TEXT NOT NULL, call_id TEXT, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL, PRIMARY KEY(message_id, ordinal));",
        )
        .map_err(|e| UrsError::Schema {
            field: "schema",
            msg: e.to_string(),
        })?;
        let sid = format!("ses_urs{}", uuid::Uuid::now_v7().simple());
        con.execute(
            "INSERT INTO session_v2 (id,project_id,slug,directory,version,time_created,time_updated) VALUES (?1,'urs','urs','.', '0.1.0', 0, 0)",
            rusqlite::params![sid],
        )
        .map_err(|e| UrsError::Schema {
            field: "session_v2",
            msg: e.to_string(),
        })?;
        let mut losses = LossAccounting::default();
        for node in &graph.nodes {
            let mid = format!("msg_urs{}", node.seq);
            let msg_data = node_to_oc_message(node, &mut losses);
            con.execute(
                "INSERT INTO session_message (id,session_id,type,seq,time_created,time_updated,data) VALUES (?1,?2,?3,?4,?5,?5,?6)",
                rusqlite::params![
                    mid,
                    sid,
                    oc_type(node),
                    node.seq as i64,
                    node.timestamp_unix_ms,
                    msg_data
                ],
            )
            .map_err(|e| UrsError::Schema {
                field: "session_message",
                msg: e.to_string(),
            })?;
            for (i, c) in node.content.iter().enumerate() {
                let (ptype, pdata) = oc_part(c);
                con.execute(
                    "INSERT INTO session_part (message_id,session_id,ordinal,type,call_id,time_created,time_updated,data) VALUES (?1,?2,?3,?4,?5,?6,?6,?7)",
                    rusqlite::params![mid, sid, i as i64, ptype, c.call_id, node.timestamp_unix_ms, pdata],
                )
                .map_err(|e| UrsError::Schema {
                    field: "session_part",
                    msg: e.to_string(),
                })?;
            }
        }
        Ok(losses)
    }
}

fn oc_type(node: &CanonicalNode) -> &'static str {
    match node.kind {
        Kind::UserMessage => "user",
        Kind::AssistantMessage => "assistant",
        Kind::ToolResult => "assistant",
        Kind::ToolCall => "assistant",
        Kind::Reasoning => "assistant",
    }
}

fn node_to_oc_message(node: &CanonicalNode, losses: &mut LossAccounting) -> String {
    match node.kind {
        Kind::UserMessage => {
            let text = node
                .content
                .iter()
                .filter_map(|c| c.text.clone())
                .collect::<Vec<_>>()
                .join("");
            serde_json::json!({"time":{"created":node.timestamp_unix_ms},"text":text}).to_string()
        }
        Kind::AssistantMessage => {
            if node.actor_role == "system" {
                losses.add(
                    Some(node.node_id.clone()),
                    "actor_role=system",
                    "opencode no distingue rol system al encodear (vuelve como assistant), counted",
                );
            }
            let parts: Vec<serde_json::Value> = node
                .content
                .iter()
                .map(|c| match c.block_type.as_str() {
                    "text" => serde_json::json!({"type":"text","text":c.text.clone().unwrap_or_default()}),
                    "tool_call" => serde_json::json!({"type":"tool","name":c.tool.clone().unwrap_or_default()}),
                    "thinking" => serde_json::json!({"type":"reasoning","text":c.text.clone().unwrap_or_default()}),
                    other => {
                        losses.add(Some(node.node_id.clone()), other, "block not encodable to opencode, counted");
                        serde_json::json!({"type":"text","text":""})
                    }
                })
                .collect();
            serde_json::json!({
                "time":{"created":node.timestamp_unix_ms},
                "agent":"build",
                "model":{"id":node.actor_model.clone().unwrap_or_default(),"providerID":node.actor_provider.clone().unwrap_or_default()},
                "content":parts,
            })
            .to_string()
        }
        Kind::ToolResult => {
            let text = node
                .content
                .iter()
                .filter_map(|c| c.text.clone())
                .collect::<Vec<_>>()
                .join("");
            serde_json::json!({"time":{"created":node.timestamp_unix_ms},"text":text}).to_string()
        }
        Kind::ToolCall | Kind::Reasoning => {
            losses.add(
                Some(node.node_id.clone()),
                "kind",
                "kind folds into assistant parts in opencode, counted",
            );
            serde_json::json!({"time":{"created":node.timestamp_unix_ms},"text":""}).to_string()
        }
    }
}

fn oc_part(c: &ContentBlock) -> (&'static str, String) {
    match c.block_type.as_str() {
        "tool_call" => (
            "tool",
            serde_json::json!({"type":"tool","id":c.call_id.clone().unwrap_or_default(),"name":c.tool.clone().unwrap_or_default(),"state":{"status":"completed","input":c.arguments.clone().unwrap_or(serde_json::json!({})),"content":[{"type":"text","text":c.text.clone().unwrap_or_default()}]}}).to_string(),
        ),
        "thinking" => (
            "reasoning",
            serde_json::json!({"type":"reasoning","text":c.text.clone().unwrap_or_default()}).to_string(),
        ),
        _ => (
            "text",
            serde_json::json!({"type":"text","text":c.text.clone().unwrap_or_default()}).to_string(),
        ),
    }
}

fn decode_session(
    con: &Connection,
    sid: &str,
    _source: &Path,
) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
    let mut stmt = con
        .prepare("SELECT id,type,seq,time_created,data FROM session_message WHERE session_id=?1 ORDER BY seq ASC")
        .map_err(|e| UrsError::Schema {
            field: "session_message",
            msg: e.to_string(),
        })?;
    let rows = stmt
        .query_map(rusqlite::params![sid], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })
        .map_err(|e| UrsError::Schema {
            field: "session_message",
            msg: e.to_string(),
        })?;
    let mut graph = CanonicalGraph { nodes: Vec::new() };
    let mut losses = LossAccounting::default();
    let mut last_node: Option<String> = None;
    for row in rows {
        let (mid, mtype, _seq, tcreated, data) = row.map_err(|e| UrsError::Schema {
            field: "session_message row",
            msg: e.to_string(),
        })?;
        let v: serde_json::Value = serde_json::from_str(&data).unwrap_or(serde_json::json!({}));
        let (kind, actor_role) = match mtype.as_str() {
            "user" => (Kind::UserMessage, "user"),
            "assistant" => (Kind::AssistantMessage, "assistant"),
            "system" => (Kind::AssistantMessage, "system"),
            "compaction" => {
                losses.add(None, "compaction", "compact marker Fase 1, counted");
                continue;
            }
            other => {
                losses.add(None, other, "non-portable message type, counted");
                continue;
            }
        };
        let node_id = CanonicalNode::new_id_pub();
        let mut content: Vec<ContentBlock> = Vec::new();
        match mtype.as_str() {
            "user" => {
                if let Some(t) = v.get("text").and_then(|t| t.as_str()) {
                    content.push(text_block(t));
                }
            }
            "assistant" => {
                if let Some(arr) = v.get("content").and_then(|c| c.as_array()) {
                    for b in arr {
                        let bty = b.get("type").and_then(|t| t.as_str()).unwrap_or("");
                        match bty {
                            "text" => content.push(text_block(
                                b.get("text").and_then(|t| t.as_str()).unwrap_or(""),
                            )),
                            "reasoning" => {
                                losses.add(
                                    Some(node_id.clone()),
                                    "reasoning_block",
                                    "provider_state Fase 3, counted",
                                );
                            }
                            "tool" => content.push(ContentBlock {
                                block_type: "tool_call".into(),
                                text: None,
                                call_id: b.get("id").and_then(|t| t.as_str()).map(str::to_string),
                                tool: b.get("name").and_then(|t| t.as_str()).map(str::to_string),
                                arguments: None,
                                is_error: false,
                            }),
                            other => losses.add(
                                Some(node_id.clone()),
                                other,
                                "unknown content block, counted",
                            ),
                        }
                    }
                }
                // parts de herramienta reales viven en session_part: adjuntar sin duplicar
                content = merge_parts(con, &mid, sid, content, &mut losses, &node_id)?;
            }
            "system" => {
                if let Some(t) = v.get("text").and_then(|t| t.as_str()) {
                    content.push(text_block(t));
                }
            }
            _ => {}
        }
        let model = v
            .get("model")
            .and_then(|m| m.get("id"))
            .and_then(|m| m.as_str())
            .map(str::to_string);
        let provider = v
            .get("model")
            .and_then(|m| m.get("providerID"))
            .and_then(|m| m.as_str())
            .map(str::to_string);
        let seq = graph.nodes.len() as u64;
        graph.nodes.push(CanonicalNode {
            node_id: node_id.clone(),
            parent_id: last_node.clone(),
            logical_parent_id: None,
            seq,
            timestamp_unix_ms: v
                .get("time")
                .and_then(|t| t.get("created"))
                .and_then(|t| t.as_i64())
                .unwrap_or(tcreated),
            kind,
            actor_role: actor_role.to_string(),
            actor_provider: provider,
            actor_model: model,
            content,
            usage: Usage::default(),
            stop_reason: None,
            extensions: serde_json::json!({}),
        });
        last_node = Some(node_id);
    }
    graph.validate()?;
    Ok((graph, losses))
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

fn merge_parts(
    con: &Connection,
    mid: &str,
    sid: &str,
    mut content: Vec<ContentBlock>,
    losses: &mut LossAccounting,
    node_id: &str,
) -> Result<Vec<ContentBlock>, UrsError> {
    let mut stmt = con
        .prepare("SELECT type,call_id,data FROM session_part WHERE message_id=?1 AND session_id=?2 ORDER BY ordinal ASC")
        .map_err(|e| UrsError::Schema {
            field: "session_part",
            msg: e.to_string(),
        })?;
    let rows = stmt
        .query_map(rusqlite::params![mid, sid], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| UrsError::Schema {
            field: "session_part",
            msg: e.to_string(),
        })?;
    for row in rows {
        let (ptype, call_id, data) = row.map_err(|e| UrsError::Schema {
            field: "session_part row",
            msg: e.to_string(),
        })?;
        let v: serde_json::Value = serde_json::from_str(&data).unwrap_or(serde_json::json!({}));
        match ptype.as_str() {
            "text" => {
                let t = v.get("text").and_then(|t| t.as_str()).map(str::to_string);
                // dedupe: el mensaje ya trae el texto en content[]
                if !content.iter().any(|c| c.text == t && t.is_some()) {
                    content.push(ContentBlock {
                        block_type: "text".into(),
                        text: t,
                        call_id: None,
                        tool: None,
                        arguments: None,
                        is_error: false,
                    });
                }
            }
            "reasoning" => {
                losses.add(
                    Some(node_id.to_string()),
                    "reasoning_block",
                    "provider_state Fase 3 (part), counted",
                );
            }
            "tool" => {
                let name = v.get("name").and_then(|t| t.as_str()).map(str::to_string);
                let cid =
                    call_id.or_else(|| v.get("id").and_then(|t| t.as_str()).map(str::to_string));
                let args = v.get("state").and_then(|s| s.get("input")).cloned();
                let output_text = v
                    .get("state")
                    .and_then(|s| s.get("output"))
                    .and_then(|o| o.as_str())
                    .map(str::to_string)
                    .or_else(|| {
                        v.get("state")
                            .and_then(|s| s.get("content"))
                            .and_then(|c| c.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|p| {
                                        p.get("text").and_then(|t| t.as_str()).map(str::to_string)
                                    })
                                    .collect::<Vec<_>>()
                                    .join("")
                            })
                    });
                // fusionar con tool_call embebido en content[] (mismo nombre, sin call_id)
                if let Some(existing) = content
                    .iter_mut()
                    .find(|c| c.block_type == "tool_call" && c.call_id.is_none() && c.tool == name)
                {
                    existing.call_id = cid.clone();
                    if existing.arguments.is_none() {
                        existing.arguments = args.clone();
                    }
                    if existing.text.is_none() {
                        existing.text = output_text.clone().filter(|s| !s.is_empty());
                    }
                    continue;
                }
                // ponytail: part tool -> bloque tool_call con text=salida; estable en round-trip Fase 1
                content.push(ContentBlock {
                    block_type: "tool_call".into(),
                    text: output_text.filter(|s| !s.is_empty()),
                    call_id: cid,
                    tool: name,
                    arguments: args,
                    is_error: false,
                });
            }
            other => losses.add(
                Some(node_id.to_string()),
                other,
                "unknown part type, counted",
            ),
        }
    }
    Ok(content)
}
