//! Adaptador Codex (`~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`).
//!
//! Verificado contra `codex exec` 0.179.0 real (HOME aislado). El archivo es
//! un log de sobres `{timestamp,type,payload}`; `response_item` lleva la
//! conversación portable y el resto (`event_msg`, `world_state`,
//! `turn_context`, `token_usage_record`) se contabiliza como pérdida.

use crate::{
    Adapter, CanonicalGraph, CanonicalNode, ContentBlock, Kind, LossAccounting, UrsError, Usage,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::BufRead;
use std::path::Path;

pub struct CodexAdapter;

impl CodexAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for CodexAdapter {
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

fn text_block(t: Option<&str>) -> ContentBlock {
    ContentBlock {
        block_type: "text".into(),
        text: t.map(str::to_string),
        call_id: None,
        tool: None,
        arguments: None,
        is_error: false,
    }
}

#[allow(clippy::too_many_arguments)]
fn push_node(
    graph: &mut CanonicalGraph,
    last: &mut Option<String>,
    kind: Kind,
    role: &str,
    content: Vec<ContentBlock>,
    ts: i64,
) -> String {
    let node_id = CanonicalNode::new_id_pub();
    let seq = graph.nodes.len() as u64;
    graph.nodes.push(CanonicalNode {
        node_id: node_id.clone(),
        parent_id: last.clone(),
        logical_parent_id: None,
        seq,
        timestamp_unix_ms: ts,
        kind,
        actor_role: role.to_string(),
        actor_provider: None,
        actor_model: None,
        content,
        usage: Usage::default(),
        stop_reason: None,
        extensions: json!({}),
    });
    *last = Some(node_id.clone());
    node_id
}

impl Adapter for CodexAdapter {
    fn harness_id(&self) -> &'static str {
        "codex"
    }

    fn decode(&self, source: &Path) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
        let file = std::fs::File::open(source).map_err(|e| io_err(source, e))?;
        let reader = std::io::BufReader::new(file);
        let mut graph = CanonicalGraph { nodes: Vec::new() };
        let mut losses = LossAccounting::default();
        let mut last_node: Option<String> = None;
        let mut call_names: HashMap<String, String> = HashMap::new();
        let mut skipped: BTreeMap<String, usize> = BTreeMap::new();

        for (idx, line) in reader.lines().enumerate() {
            let line = line.map_err(|e| io_err(source, e))?;
            if line.trim().is_empty() {
                continue;
            }
            let v: Value = serde_json::from_str(&line).map_err(|e| UrsError::Parse {
                line: idx + 1,
                msg: e.to_string(),
            })?;
            let ty = v.get("type").and_then(Value::as_str).unwrap_or("");
            let ts = v
                .get("timestamp")
                .and_then(Value::as_str)
                .map(crate::pi::parse_iso_ms_pub)
                .unwrap_or(0);
            if ty != "response_item" {
                *skipped.entry(format!("line:{ty}")).or_insert(0) += 1;
                continue;
            }
            let payload = v.get("payload").cloned().unwrap_or(json!({}));
            let ity = payload.get("type").and_then(Value::as_str).unwrap_or("");
            match ity {
                "message" => {
                    let role = payload
                        .get("role")
                        .and_then(Value::as_str)
                        .unwrap_or("assistant");
                    let mut content = Vec::new();
                    let mut unknown: Vec<String> = Vec::new();
                    match payload.get("content") {
                        Some(Value::String(s)) => content.push(text_block(Some(s))),
                        Some(Value::Array(parts)) => {
                            for p in parts {
                                let pty = p.get("type").and_then(Value::as_str).unwrap_or("");
                                match pty {
                                    "input_text" | "output_text" | "text" => {
                                        content.push(text_block(
                                            p.get("text").and_then(Value::as_str),
                                        ));
                                    }
                                    other => unknown.push(other.to_string()),
                                }
                            }
                        }
                        _ => {}
                    }
                    let (kind, node_role) = match role {
                        "user" => (Kind::UserMessage, "user"),
                        "assistant" => (Kind::AssistantMessage, "assistant"),
                        "system" | "developer" => (Kind::AssistantMessage, role),
                        _ => (Kind::AssistantMessage, role),
                    };
                    let node_id =
                        push_node(&mut graph, &mut last_node, kind, node_role, content, ts);
                    for u in unknown {
                        losses.add(
                            Some(node_id.clone()),
                            &u,
                            "bloque content desconocido, contado",
                        );
                    }
                }
                "function_call" => {
                    let name = payload
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown")
                        .to_string();
                    let call_id = payload
                        .get("call_id")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let raw_args = payload
                        .get("arguments")
                        .and_then(Value::as_str)
                        .unwrap_or("{}");
                    let args = match serde_json::from_str::<Value>(raw_args) {
                        Ok(a) => a,
                        Err(_) => {
                            losses.add(None, "arguments", "arguments no-JSON, contado");
                            Value::String(raw_args.to_string())
                        }
                    };
                    if let Some(cid) = &call_id {
                        call_names.insert(cid.clone(), name.clone());
                    }
                    let content = vec![ContentBlock {
                        block_type: "tool_call".into(),
                        text: None,
                        call_id,
                        tool: Some(name),
                        arguments: Some(args),
                        is_error: false,
                    }];
                    push_node(
                        &mut graph,
                        &mut last_node,
                        Kind::ToolCall,
                        "assistant",
                        content,
                        ts,
                    );
                }
                "function_call_output" => {
                    let call_id = payload
                        .get("call_id")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let text = match payload.get("output") {
                        Some(Value::String(s)) => s.clone(),
                        Some(other) => {
                            losses.add(None, "output", "output no-string, serializado y contado");
                            other.to_string()
                        }
                        None => String::new(),
                    };
                    let is_error =
                        text.starts_with("unsupported call:") || text.starts_with("Error:");
                    let tool = call_id
                        .as_ref()
                        .and_then(|cid| call_names.get(cid).cloned());
                    let content = vec![ContentBlock {
                        block_type: "tool_result".into(),
                        text: Some(text),
                        call_id,
                        tool,
                        arguments: None,
                        is_error,
                    }];
                    push_node(
                        &mut graph,
                        &mut last_node,
                        Kind::ToolResult,
                        "tool",
                        content,
                        ts,
                    );
                }
                "reasoning" => {
                    let mut parts: Vec<String> = Vec::new();
                    if let Some(arr) = payload.get("summary").and_then(Value::as_array) {
                        for s in arr {
                            if let Some(t) = s.get("text").and_then(Value::as_str) {
                                parts.push(t.to_string());
                            }
                        }
                    }
                    if parts.is_empty()
                        && let Some(arr) = payload.get("content").and_then(Value::as_array)
                    {
                        for s in arr {
                            if let Some(t) = s.get("text").and_then(Value::as_str) {
                                parts.push(t.to_string());
                            }
                        }
                    }
                    let content = vec![ContentBlock {
                        block_type: "reasoning".into(),
                        text: Some(parts.join("\n")),
                        call_id: None,
                        tool: None,
                        arguments: None,
                        is_error: false,
                    }];
                    push_node(
                        &mut graph,
                        &mut last_node,
                        Kind::Reasoning,
                        "assistant",
                        content,
                        ts,
                    );
                }
                other => {
                    *skipped.entry(format!("response_item:{other}")).or_insert(0) += 1;
                }
            }
        }
        for (field, count) in skipped {
            losses.add(
                None,
                &field,
                &format!("{count} evento(s) codex no portables, contados"),
            );
        }
        graph.validate()?;
        Ok((graph, losses))
    }

    fn encode(&self, graph: &CanonicalGraph, out: &Path) -> Result<LossAccounting, UrsError> {
        graph.validate()?;
        std::fs::create_dir_all(out).map_err(|e| io_err(out, e))?;
        let mut losses = LossAccounting::default();
        let session_id = uuid::Uuid::now_v7().to_string();
        let base_ts = graph
            .nodes
            .first()
            .map(|n| n.timestamp_unix_ms)
            .unwrap_or(0);
        let base_iso = crate::pi::ms_to_iso_pub(base_ts);
        let mut lines: Vec<String> = Vec::with_capacity(graph.nodes.len() + 1);
        lines.push(
            json!({
                "timestamp": base_iso,
                "type": "session_meta",
                "payload": {
                    "id": session_id,
                    "session_id": session_id,
                    "timestamp": base_iso,
                    "cwd": ".",
                    "originator": "urs",
                    "cli_version": "0.179.0",
                    "source": "urs",
                    "model_provider": "urs",
                },
            })
            .to_string(),
        );
        for node in &graph.nodes {
            let payload = match node.kind {
                Kind::UserMessage => {
                    let content: Vec<Value> = node
                        .content
                        .iter()
                        .filter_map(|c| {
                            if c.block_type == "text" {
                                Some(json!({
                                    "type": "input_text",
                                    "text": c.text.clone().unwrap_or_default(),
                                }))
                            } else {
                                losses.add(
                                    Some(node.node_id.clone()),
                                    &c.block_type,
                                    "bloque no encodable a codex, contado",
                                );
                                None
                            }
                        })
                        .collect();
                    json!({"type": "message", "role": "user", "content": content})
                }
                Kind::AssistantMessage => {
                    let role = match node.actor_role.as_str() {
                        "system" | "developer" => node.actor_role.as_str(),
                        _ => "assistant",
                    };
                    let cty = if role == "assistant" {
                        "output_text"
                    } else {
                        "input_text"
                    };
                    let content: Vec<Value> = node
                        .content
                        .iter()
                        .filter_map(|c| {
                            if c.block_type == "text" {
                                Some(json!({
                                    "type": cty,
                                    "text": c.text.clone().unwrap_or_default(),
                                }))
                            } else {
                                losses.add(
                                    Some(node.node_id.clone()),
                                    &c.block_type,
                                    "bloque no encodable a codex, contado",
                                );
                                None
                            }
                        })
                        .collect();
                    json!({"type": "message", "role": role, "content": content})
                }
                Kind::ToolCall => {
                    let c = node.content.first();
                    let call_id = c
                        .and_then(|c| c.call_id.clone())
                        .unwrap_or_else(|| node.node_id.clone());
                    let name = c
                        .and_then(|c| c.tool.clone())
                        .unwrap_or_else(|| "unknown".to_string());
                    let args = c
                        .and_then(|c| c.arguments.clone())
                        .unwrap_or_else(|| json!({}));
                    if node.content.len() > 1 {
                        losses.add(
                            Some(node.node_id.clone()),
                            "tool_call:extra_blocks",
                            "bloques extra no portables, contados",
                        );
                    }
                    json!({
                        "type": "function_call",
                        "id": format!("fc_{}", node.seq),
                        "status": "completed",
                        "name": name,
                        "call_id": call_id,
                        "arguments": args.to_string(),
                    })
                }
                Kind::ToolResult => {
                    let c = node.content.first();
                    let call_id = c
                        .and_then(|c| c.call_id.clone())
                        .unwrap_or_else(|| node.node_id.clone());
                    let text = c.and_then(|c| c.text.clone()).unwrap_or_default();
                    let is_error = c.is_some_and(|c| c.is_error);
                    if is_error
                        && !text.starts_with("unsupported call:")
                        && !text.starts_with("Error:")
                    {
                        losses.add(
                            Some(node.node_id.clone()),
                            "is_error",
                            "codex no guarda flag is_error, contado",
                        );
                    }
                    if node.content.len() > 1 {
                        losses.add(
                            Some(node.node_id.clone()),
                            "tool_result:extra_blocks",
                            "bloques extra no portables, contados",
                        );
                    }
                    json!({
                        "type": "function_call_output",
                        "id": format!("fco_{}", node.seq),
                        "call_id": call_id,
                        "output": text,
                    })
                }
                Kind::Reasoning => {
                    let summary: Vec<Value> = node
                        .content
                        .iter()
                        .filter_map(|c| {
                            if c.block_type == "reasoning" || c.block_type == "text" {
                                Some(json!({
                                    "type": "summary_text",
                                    "text": c.text.clone().unwrap_or_default(),
                                }))
                            } else {
                                losses.add(
                                    Some(node.node_id.clone()),
                                    &c.block_type,
                                    "bloque no encodable a codex reasoning, contado",
                                );
                                None
                            }
                        })
                        .collect();
                    json!({
                        "type": "reasoning",
                        "id": format!("rs_{}", node.seq),
                        "summary": summary,
                        "content": null,
                        "encrypted_content": null,
                    })
                }
            };
            lines.push(
                json!({
                    "timestamp": crate::pi::ms_to_iso_pub(node.timestamp_unix_ms),
                    "type": "response_item",
                    "payload": payload,
                })
                .to_string(),
            );
        }
        let mut body = lines.join("\n");
        body.push('\n');
        let dest = out.join("rollout.jsonl");
        std::fs::write(&dest, body).map_err(|e| io_err(&dest, e))?;
        Ok(losses)
    }
}
