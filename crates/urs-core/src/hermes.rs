//! Adaptador Hermes Agent (SQLite RO `state.db`: `sessions` + `messages`).
//!
//! Verificado contra `hermes chat -q` real (`HERMES_HOME` aislado, v de
//! `/mnt/disk/Proyectos/hermes-agent`). Los mensajes guardan `content` como
//! texto, `tool_calls` como JSON estilo OpenAI y `tool_call_id`/`tool_name`
//! en los resultados de herramienta. La sesión más reciente se elige por
//! `started_at DESC`.

use crate::sqlite_family;
use crate::{
    Adapter, CanonicalGraph, CanonicalNode, ContentBlock, Kind, LossAccounting, UrsError, Usage,
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::path::Path;

pub struct HermesAdapter;

impl HermesAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for HermesAdapter {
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

impl Adapter for HermesAdapter {
    fn harness_id(&self) -> &'static str {
        "hermes"
    }

    fn decode(&self, source: &Path) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
        decode_db(source)
    }

    fn encode(&self, graph: &CanonicalGraph, out: &Path) -> Result<LossAccounting, UrsError> {
        encode_db(graph, out)
    }
}

struct SessionMeta {
    id: String,
    model: Option<String>,
    provider: Option<String>,
}

fn latest_session(con: &Connection) -> Result<SessionMeta, UrsError> {
    let mut stmt = con
        .prepare(
            "SELECT id, model, billing_provider FROM sessions ORDER BY started_at DESC, id DESC LIMIT 1",
        )
        .map_err(|e| schema("sessions", e))?;
    let mut rows = stmt.query([]).map_err(|e| schema("sessions", e))?;
    let row = rows
        .next()
        .map_err(|e| schema("sessions", e))?
        .ok_or(UrsError::Schema {
            field: "sessions",
            msg: "no sessions found".into(),
        })?;
    Ok(SessionMeta {
        id: row.get(0).map_err(|e| schema("session.id", e))?,
        model: row.get(1).map_err(|e| schema("session.model", e))?,
        provider: row
            .get(2)
            .map_err(|e| schema("session.billing_provider", e))?,
    })
}

fn decode_db(source: &Path) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
    let con = sqlite_family::open_ro(source)?;
    let meta = latest_session(&con)?;
    let mut losses = LossAccounting::default();
    account_session(&con, &meta.id, &mut losses)?;

    let mut stmt = con
        .prepare(
            "SELECT id, role, content, tool_call_id, tool_calls, tool_name, timestamp, \
                    reasoning, reasoning_content, finish_reason, active, compacted, _compressed_summary \
             FROM messages WHERE session_id=?1 ORDER BY timestamp ASC, id ASC",
        )
        .map_err(|e| schema("messages", e))?;
    let rows = stmt
        .query_map(rusqlite::params![meta.id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, f64>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, Option<String>>(9)?,
                r.get::<_, i64>(10)?,
                r.get::<_, i64>(11)?,
                r.get::<_, i64>(12)?,
            ))
        })
        .map_err(|e| schema("messages", e))?;

    let mut graph = CanonicalGraph { nodes: Vec::new() };
    let mut last_node: Option<String> = None;
    for row in rows {
        let (
            mid,
            role,
            content,
            tool_call_id,
            tool_calls,
            tool_name,
            ts,
            reasoning,
            reasoning_content,
            finish_reason,
            active,
            compacted,
            compressed_summary,
        ) = row.map_err(|e| schema("message row", e))?;
        let node_id = CanonicalNode::new_id_pub();
        if active == 0 || compacted != 0 || compressed_summary != 0 {
            losses.add(
                Some(node_id),
                "inactive_or_compacted_message",
                "row not active or compacted, counted",
            );
            continue;
        }
        if reasoning.as_deref().is_some_and(|s| !s.trim().is_empty())
            || reasoning_content
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
        {
            losses.add(
                Some(node_id.clone()),
                "reasoning_block",
                "provider reasoning column, Phase 3, counted",
            );
        }
        let text = content.unwrap_or_default();
        let mut blocks: Vec<ContentBlock> = Vec::new();
        let (kind, actor_role) = match role.as_str() {
            "user" => {
                if !text.is_empty() {
                    blocks.push(text_block(&text));
                }
                (Kind::UserMessage, "user")
            }
            "assistant" | "system" => {
                if !text.is_empty() {
                    blocks.push(text_block(&text));
                }
                if let Some(tc) = tool_calls.as_deref() {
                    parse_tool_calls(tc, &mut blocks, &mut losses, &node_id);
                }
                if role == "system" {
                    (Kind::AssistantMessage, "system")
                } else {
                    (Kind::AssistantMessage, "assistant")
                }
            }
            "tool" => {
                blocks.push(ContentBlock {
                    block_type: "tool_result".into(),
                    text: (!text.is_empty()).then_some(text),
                    call_id: tool_call_id,
                    tool: tool_name,
                    arguments: None,
                    is_error: false,
                });
                (Kind::ToolResult, "tool")
            }
            other => {
                losses.add(Some(node_id), other, "non-portable role, counted");
                continue;
            }
        };
        let seq = graph.nodes.len() as u64;
        graph.nodes.push(CanonicalNode {
            node_id: node_id.clone(),
            parent_id: last_node.clone(),
            logical_parent_id: None,
            seq,
            timestamp_unix_ms: (ts * 1000.0).round() as i64,
            kind,
            actor_role: actor_role.to_string(),
            actor_provider: meta.provider.clone(),
            actor_model: meta.model.clone(),
            content: blocks,
            usage: Usage::default(),
            stop_reason: finish_reason,
            extensions: json!({"hermes_message_id": mid}),
        });
        last_node = Some(node_id);
    }
    graph.validate()?;
    Ok((graph, losses))
}

fn account_session(
    con: &Connection,
    sid: &str,
    losses: &mut LossAccounting,
) -> Result<(), UrsError> {
    let mut stmt = con
        .prepare(
            "SELECT source, parent_session_id, title, cwd, billing_base_url, billing_mode, model_config, \
                    system_prompt, origin_json, end_reason, input_tokens, output_tokens, \
                    cache_read_tokens, reasoning_tokens \
             FROM sessions WHERE id=?1",
        )
        .map_err(|e| schema("sessions", e))?;
    let mut rows = stmt
        .query(rusqlite::params![sid])
        .map_err(|e| schema("sessions", e))?;
    if let Some(row) = rows.next().map_err(|e| schema("sessions", e))? {
        let fields = [
            "source",
            "parent_session_id",
            "title",
            "cwd",
            "billing_base_url",
            "billing_mode",
            "model_config",
            "system_prompt",
            "origin_json",
            "end_reason",
        ];
        for (i, name) in fields.iter().enumerate() {
            let v: Option<String> = row.get(i).map_err(|e| schema("session meta", e))?;
            if v.as_deref().is_some_and(|s| !s.is_empty()) {
                losses.add(
                    None,
                    &format!("session.{name}"),
                    "session metadata not in nodes, counted",
                );
            }
        }
        for (i, name) in [
            "input_tokens",
            "output_tokens",
            "cache_read_tokens",
            "reasoning_tokens",
        ]
        .iter()
        .enumerate()
        {
            let v: Option<i64> = row.get(10 + i).map_err(|e| schema("session usage", e))?;
            if v.unwrap_or(0) != 0 {
                losses.add(
                    None,
                    &format!("session.{name}"),
                    "session usage not in nodes, counted",
                );
            }
        }
    }
    Ok(())
}

fn parse_tool_calls(
    raw: &str,
    blocks: &mut Vec<ContentBlock>,
    losses: &mut LossAccounting,
    node_id: &str,
) {
    let parsed: Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(_) => {
            losses.add(
                Some(node_id.to_string()),
                "tool_calls_invalid",
                "invalid JSON, counted",
            );
            return;
        }
    };
    let Some(arr) = parsed.as_array() else {
        losses.add(
            Some(node_id.to_string()),
            "tool_calls_shape",
            "not an array, counted",
        );
        return;
    };
    for item in arr {
        let id = item
            .get("id")
            .or_else(|| item.get("call_id"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let func = item.get("function");
        let tool = func
            .and_then(|f| f.get("name"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let arguments = func.and_then(|f| f.get("arguments")).map(|a| match a {
            Value::String(s) => {
                serde_json::from_str(s).unwrap_or_else(|_| Value::String(s.clone()))
            }
            other => other.clone(),
        });
        if id.is_none() && tool.is_none() {
            losses.add(
                Some(node_id.to_string()),
                "tool_call_empty",
                "no id/name, counted",
            );
            continue;
        }
        blocks.push(ContentBlock {
            block_type: "tool_call".into(),
            text: None,
            call_id: id,
            tool,
            arguments,
            is_error: false,
        });
    }
}

fn encode_db(graph: &CanonicalGraph, out: &Path) -> Result<LossAccounting, UrsError> {
    graph.validate()?;
    std::fs::create_dir_all(out).map_err(|e| io_err(out, e))?;
    let dest = out.join("state.db");
    if dest.exists() {
        std::fs::remove_file(&dest).map_err(|e| io_err(&dest, e))?;
    }
    let con = Connection::open(&dest).map_err(|e| schema("state.db", e))?;
    con.execute_batch(
        "CREATE TABLE sessions (
            id TEXT PRIMARY KEY,
            source TEXT NOT NULL,
            parent_session_id TEXT,
            model TEXT,
            started_at REAL NOT NULL,
            ended_at REAL,
            end_reason TEXT,
            message_count INTEGER DEFAULT 0,
            tool_call_count INTEGER DEFAULT 0,
            title TEXT,
            cwd TEXT,
            billing_provider TEXT,
            billing_base_url TEXT,
            billing_mode TEXT,
            model_config TEXT,
            system_prompt TEXT,
            origin_json TEXT,
            input_tokens INTEGER DEFAULT 0,
            output_tokens INTEGER DEFAULT 0,
            cache_read_tokens INTEGER DEFAULT 0,
            reasoning_tokens INTEGER DEFAULT 0
        );
        CREATE TABLE messages (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            session_id TEXT NOT NULL,
            role TEXT NOT NULL,
            content TEXT,
            tool_call_id TEXT,
            tool_calls TEXT,
            tool_name TEXT,
            timestamp REAL NOT NULL,
            reasoning TEXT,
            reasoning_content TEXT,
            finish_reason TEXT,
            active INTEGER NOT NULL DEFAULT 1,
            compacted INTEGER NOT NULL DEFAULT 0,
            _compressed_summary INTEGER NOT NULL DEFAULT 0
        );",
    )
    .map_err(|e| schema("schema", e))?;

    let sid = format!("local-urs{}", uuid::Uuid::now_v7().simple());
    let start = graph
        .nodes
        .first()
        .map(|n| n.timestamp_unix_ms as f64 / 1000.0)
        .unwrap_or(0.0);
    let end = graph
        .nodes
        .last()
        .map(|n| n.timestamp_unix_ms as f64 / 1000.0);
    let model = graph.nodes.iter().find_map(|n| n.actor_model.clone());
    let provider = graph.nodes.iter().find_map(|n| n.actor_provider.clone());
    let tool_count = graph
        .nodes
        .iter()
        .flat_map(|n| n.content.iter())
        .filter(|c| c.block_type == "tool_call")
        .count() as i64;
    con.execute(
        "INSERT INTO sessions (id,source,parent_session_id,model,started_at,ended_at,message_count,tool_call_count,title,cwd,billing_provider) \
         VALUES (?1,'urs',NULL,?2,?3,?4,?5,?6,'urs','.',?7)",
        rusqlite::params![sid, model, start, end, graph.nodes.len() as i64, tool_count, provider],
    )
    .map_err(|e| schema("session", e))?;

    let mut losses = LossAccounting::default();
    for node in &graph.nodes {
        let (role, content, tool_calls, tool_call_id, tool_name) = encode_node(node, &mut losses);
        let ts = node.timestamp_unix_ms as f64 / 1000.0;
        con.execute(
            "INSERT INTO messages (session_id,role,content,tool_call_id,tool_calls,tool_name,timestamp,reasoning,reasoning_content,finish_reason,active,compacted,_compressed_summary) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,NULL,NULL,?8,1,0,0)",
            rusqlite::params![
                sid,
                role,
                content,
                tool_call_id,
                tool_calls,
                tool_name,
                ts,
                node.stop_reason,
            ],
        )
        .map_err(|e| schema("message", e))?;
    }
    Ok(losses)
}

fn encode_node(
    node: &CanonicalNode,
    losses: &mut LossAccounting,
) -> (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    let mut text = String::new();
    let mut tool_calls: Vec<Value> = Vec::new();
    let mut tool_call_id: Option<String> = None;
    let mut tool_name: Option<String> = None;

    for c in &node.content {
        match c.block_type.as_str() {
            "text" => {
                if let Some(t) = &c.text {
                    text.push_str(t);
                }
            }
            "tool_call" => {
                let name = c.tool.clone().unwrap_or_default();
                let arguments = match &c.arguments {
                    Some(Value::String(s)) => s.clone(),
                    Some(v) => v.to_string(),
                    None => "{}".to_string(),
                };
                let id = c
                    .call_id
                    .clone()
                    .unwrap_or_else(|| format!("call-urs-{}", CanonicalNode::new_id_pub()));
                tool_calls.push(json!({
                    "id": id,
                    "type": "function",
                    "function": {"name": name, "arguments": arguments}
                }));
            }
            "tool_result" => {
                if let Some(t) = &c.text {
                    text.push_str(t);
                }
                tool_call_id = c.call_id.clone();
                tool_name = c.tool.clone();
            }
            "thinking" => losses.add(
                Some(node.node_id.clone()),
                "thinking_block",
                "provider_state Phase 3, counted",
            ),
            other => losses.add(
                Some(node.node_id.clone()),
                other,
                "block not encodable to hermes, counted",
            ),
        }
    }

    let (role, content) = match node.kind {
        Kind::UserMessage => ("user".to_string(), (!text.is_empty()).then_some(text)),
        Kind::AssistantMessage => {
            let role = if node.actor_role == "system" {
                "system"
            } else {
                "assistant"
            };
            (role.to_string(), (!text.is_empty()).then_some(text))
        }
        Kind::ToolResult => ("tool".to_string(), Some(text)),
        Kind::ToolCall => {
            losses.add(
                Some(node.node_id.clone()),
                "kind",
                "kind folds into assistant tool_calls, counted",
            );
            ("assistant".to_string(), (!text.is_empty()).then_some(text))
        }
        Kind::Reasoning => {
            losses.add(
                Some(node.node_id.clone()),
                "kind",
                "reasoning folded into assistant in hermes, counted",
            );
            ("assistant".to_string(), (!text.is_empty()).then_some(text))
        }
    };
    let tcs = if tool_calls.is_empty() {
        None
    } else {
        Some(Value::Array(tool_calls).to_string())
    };
    (role, content, tcs, tool_call_id, tool_name)
}
