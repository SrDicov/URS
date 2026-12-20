//! Adaptador Claude Code (JSONL árbol uuid/parentUuid). Un archivo por adaptador.
//! NOTA: corpus actual es sintético (SPEC público); reemplazar por sesiones reales
//! de ~/.claude/projects/ cuando el usuario las provea (ver docs/STATUS.md).

use crate::{
    Adapter, CanonicalGraph, CanonicalNode, ContentBlock, Kind, LossAccounting, UrsError, Usage,
};
use std::io::BufRead;
use std::path::Path;

pub struct ClaudeCodeAdapter;

impl ClaudeCodeAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ClaudeCodeAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl Adapter for ClaudeCodeAdapter {
    fn harness_id(&self) -> &'static str {
        "claude-code"
    }

    fn decode(&self, source: &Path) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
        let file = std::fs::File::open(source).map_err(|e| UrsError::Io {
            path: source.to_path_buf(),
            source: e,
        })?;
        let reader = std::io::BufReader::new(file);
        let mut graph = CanonicalGraph { nodes: Vec::new() };
        let mut losses = LossAccounting::default();
        let mut id_map: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        let mut last_node: Option<String> = None;

        for (idx, line) in reader.lines().enumerate() {
            let line = line.map_err(|e| UrsError::Io {
                path: source.to_path_buf(),
                source: e,
            })?;
            if line.trim().is_empty() {
                continue;
            }
            let v: serde_json::Value =
                serde_json::from_str(&line).map_err(|e| UrsError::Parse {
                    line: idx + 1,
                    msg: e.to_string(),
                })?;
            let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
            // compactación Claude: system/compact_boundary + user isCompactSummary
            let subtype = v.get("subtype").and_then(|t| t.as_str()).unwrap_or("");
            if subtype == "compact_boundary" {
                losses.add(
                    None,
                    "compact_boundary",
                    "compaction hatch Fase 1, counted; logicalParentUuid en Fase 2",
                );
                continue;
            }
            if ty != "user" && ty != "assistant" {
                losses.add(None, ty, "non-portable type (Fase 1), counted");
                continue;
            }
            let msg = v.get("message").ok_or(UrsError::Schema {
                field: "message",
                msg: "missing message object".into(),
            })?;
            let role = msg.get("role").and_then(|r| r.as_str()).unwrap_or(ty);
            let is_summary = v
                .get("isCompactSummary")
                .and_then(|b| b.as_bool())
                .unwrap_or(false);
            if is_summary {
                losses.add(
                    None,
                    "isCompactSummary",
                    "compact summary user Fase 1, counted",
                );
            }
            let node_id = CanonicalNode::new_id_pub();
            let parent_cc = v.get("parentUuid").and_then(|p| p.as_str());
            let parent_id = parent_cc
                .and_then(|p| id_map.get(p).cloned())
                .or_else(|| last_node.clone());
            let logical_parent_id = v
                .get("logicalParentUuid")
                .and_then(|p| p.as_str())
                .and_then(|p| id_map.get(p).cloned());
            let ts = v
                .get("timestamp")
                .and_then(|t| t.as_str())
                .map(crate::pi::parse_iso_ms_pub)
                .unwrap_or(0);
            let model = msg
                .get("model")
                .and_then(|m| m.as_str())
                .map(str::to_string);
            let stop_reason = msg
                .get("stop_reason")
                .and_then(|s| s.as_str())
                .map(str::to_string);
            let mut content: Vec<ContentBlock> = Vec::new();
            let mut is_tool_result = false;
            match msg.get("content") {
                Some(serde_json::Value::String(s)) => content.push(ContentBlock {
                    block_type: "text".into(),
                    text: Some(s.clone()),
                    call_id: None,
                    tool: None,
                    arguments: None,
                    is_error: false,
                }),
                Some(serde_json::Value::Array(blocks)) => {
                    for b in blocks {
                        let bty = b.get("type").and_then(|t| t.as_str()).unwrap_or("");
                        match bty {
                            "text" => content.push(ContentBlock {
                                block_type: "text".into(),
                                text: b.get("text").and_then(|t| t.as_str()).map(str::to_string),
                                call_id: None,
                                tool: None,
                                arguments: None,
                                is_error: false,
                            }),
                            "tool_use" => content.push(ContentBlock {
                                block_type: "tool_call".into(),
                                text: None,
                                call_id: b.get("id").and_then(|t| t.as_str()).map(str::to_string),
                                tool: b.get("name").and_then(|t| t.as_str()).map(str::to_string),
                                arguments: b.get("input").cloned(),
                                is_error: false,
                            }),
                            "tool_result" => {
                                is_tool_result = true;
                                let txt = match b.get("content") {
                                    Some(serde_json::Value::String(s)) => Some(s.clone()),
                                    Some(serde_json::Value::Array(parts)) => Some(
                                        parts
                                            .iter()
                                            .filter_map(|p| {
                                                p.get("text")
                                                    .and_then(|t| t.as_str())
                                                    .map(str::to_string)
                                            })
                                            .collect::<Vec<_>>()
                                            .join(""),
                                    ),
                                    _ => None,
                                };
                                content.push(ContentBlock {
                                    block_type: "text".into(),
                                    text: txt,
                                    call_id: b
                                        .get("tool_use_id")
                                        .and_then(|t| t.as_str())
                                        .map(str::to_string),
                                    tool: None,
                                    arguments: None,
                                    is_error: b
                                        .get("is_error")
                                        .and_then(|t| t.as_bool())
                                        .unwrap_or(false),
                                });
                            }
                            "thinking" => {
                                losses.add(
                                    Some(node_id.clone()),
                                    "thinking_block",
                                    "provider_state Fase 3 (signature opaca), counted",
                                );
                            }
                            other => {
                                losses.add(
                                    Some(node_id.clone()),
                                    other,
                                    "unknown content block, counted",
                                );
                            }
                        }
                    }
                }
                _ => {}
            }
            let (kind, actor_role) = if is_tool_result {
                (Kind::ToolResult, "tool")
            } else if role == "user" {
                (Kind::UserMessage, "user")
            } else {
                (Kind::AssistantMessage, "assistant")
            };
            let seq = graph.nodes.len() as u64;
            graph.nodes.push(CanonicalNode {
                node_id: node_id.clone(),
                parent_id,
                logical_parent_id,
                seq,
                timestamp_unix_ms: ts,
                kind,
                actor_role: actor_role.to_string(),
                actor_provider: Some("anthropic".into()),
                actor_model: model,
                content,
                usage: Usage::default(),
                stop_reason,
                extensions: serde_json::json!({}),
            });
            if let Some(uid) = v.get("uuid").and_then(|i| i.as_str()) {
                id_map.insert(uid.to_string(), node_id.clone());
            }
            last_node = Some(node_id);
        }
        graph.validate()?;
        Ok((graph, losses))
    }

    fn encode(&self, graph: &CanonicalGraph, out: &Path) -> Result<LossAccounting, UrsError> {
        graph.validate()?;
        std::fs::create_dir_all(out).map_err(|e| UrsError::Io {
            path: out.to_path_buf(),
            source: e,
        })?;
        let mut losses = LossAccounting::default();
        let session_id = uuid::Uuid::now_v7().to_string();
        let mut lines: Vec<String> = Vec::new();
        let mut cc_ids: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        let mut prev: Option<String> = None;
        for node in &graph.nodes {
            let cc_uuid = uuid::Uuid::now_v7().to_string();
            cc_ids.insert(node.node_id.clone(), cc_uuid.clone());
            let parent_uuid: Option<String> = node
                .parent_id
                .as_ref()
                .and_then(|p| cc_ids.get(p).cloned())
                .or_else(|| prev.clone());
            let (ty, message) = node_to_cc_message(node, &mut losses);
            lines.push(
                serde_json::json!({
                    "parentUuid": parent_uuid,
                    "isSidechain": false,
                    "type": ty,
                    "message": message,
                    "uuid": cc_uuid,
                    "timestamp": crate::pi::ms_to_iso_pub(node.timestamp_unix_ms),
                    "sessionId": session_id,
                    "cwd": ".",
                    "gitBranch": "main",
                    "version": "2.1.0",
                })
                .to_string(),
            );
            prev = Some(cc_uuid);
        }
        let body = lines.join("\n") + "\n";
        let dest = out.join(format!("{session_id}.jsonl"));
        std::fs::write(&dest, body).map_err(|e| UrsError::Io {
            path: dest,
            source: e,
        })?;
        Ok(losses)
    }
}

fn node_to_cc_message(
    node: &CanonicalNode,
    losses: &mut LossAccounting,
) -> (&'static str, serde_json::Value) {
    match node.kind {
        Kind::UserMessage => {
            let blocks: Vec<serde_json::Value> = node
                .content
                .iter()
                .map(|c| serde_json::json!({"type":"text","text": c.text.clone().unwrap_or_default()}))
                .collect();
            ("user", serde_json::json!({"role":"user","content": blocks}))
        }
        Kind::ToolResult => {
            let blocks: Vec<serde_json::Value> = node
                .content
                .iter()
                .map(|c| {
                    serde_json::json!({
                        "type":"tool_result",
                        "tool_use_id": c.call_id.clone().unwrap_or_default(),
                        "content": c.text.clone().unwrap_or_default(),
                        "is_error": c.is_error,
                    })
                })
                .collect();
            ("user", serde_json::json!({"role":"user","content": blocks}))
        }
        Kind::AssistantMessage => {
            let mut blocks: Vec<serde_json::Value> = Vec::new();
            for c in &node.content {
                match c.block_type.as_str() {
                    "text" => blocks.push(
                        serde_json::json!({"type":"text","text": c.text.clone().unwrap_or_default()}),
                    ),
                    "tool_call" => blocks.push(serde_json::json!({
                        "type":"tool_use",
                        "id": c.call_id.clone().unwrap_or_default(),
                        "name": c.tool.clone().unwrap_or_default(),
                        "input": c.arguments.clone().unwrap_or(serde_json::json!({})),
                    })),
                    other => losses.add(
                        Some(node.node_id.clone()),
                        other,
                        "block not encodable to claude-code, counted",
                    ),
                }
            }
            (
                "assistant",
                serde_json::json!({
                    "id": format!("msg_{}", node.seq),
                    "type": "message",
                    "role": "assistant",
                    "model": node.actor_model.clone().unwrap_or_default(),
                    "content": blocks,
                    "stop_reason": node.stop_reason.clone().unwrap_or_else(|| "end_turn".into()),
                }),
            )
        }
        Kind::ToolCall | Kind::Reasoning => {
            losses.add(
                Some(node.node_id.clone()),
                "kind",
                "kind folds into assistant blocks in claude-code, counted",
            );
            (
                "assistant",
                serde_json::json!({"id": format!("msg_{}", node.seq),"type":"message","role":"assistant","model":"","content":[],"stop_reason":"end_turn"}),
            )
        }
    }
}
