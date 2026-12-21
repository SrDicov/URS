//! Adaptador Qwen Code (`~/.qwen/projects/<proyecto>/chats/<uuid>.jsonl`).
//!
//! Verificado contra `qwen` 0.30.9 real (HOME aislado). El log es JSONL al
//! estilo Claude Code (`uuid`/`parentUuid`, `message.parts` Gemini):
//! `thought`, `functionCall` y `functionResponse` se mapean a nodos canónicos.

use crate::{
    Adapter, CanonicalGraph, CanonicalNode, ContentBlock, Kind, LossAccounting, UrsError, Usage,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::BufRead;
use std::path::Path;

pub struct QwenAdapter;

impl QwenAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for QwenAdapter {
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

fn text_block(t: Option<String>) -> ContentBlock {
    ContentBlock {
        block_type: "text".into(),
        text: t,
        call_id: None,
        tool: None,
        arguments: None,
        is_error: false,
    }
}

fn parse_usage(v: &Value) -> Usage {
    let mut u = Usage::default();
    if let Some(m) = v.get("usageMetadata") {
        u.input_tokens = m
            .get("promptTokenCount")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        u.output_tokens = m
            .get("candidatesTokenCount")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        u.reasoning_tokens = m
            .get("thoughtsTokenCount")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        u.cache_read_tokens = m
            .get("cachedContentTokenCount")
            .and_then(Value::as_i64)
            .unwrap_or(0);
    }
    u
}

#[allow(clippy::too_many_arguments)]
fn push_node(
    graph: &mut CanonicalGraph,
    parent: Option<String>,
    kind: Kind,
    role: &str,
    model: Option<String>,
    content: Vec<ContentBlock>,
    ts: i64,
    usage: &Usage,
) -> String {
    let node_id = CanonicalNode::new_id_pub();
    let seq = graph.nodes.len() as u64;
    graph.nodes.push(CanonicalNode {
        node_id: node_id.clone(),
        parent_id: parent,
        logical_parent_id: None,
        seq,
        timestamp_unix_ms: ts,
        kind,
        actor_role: role.to_string(),
        actor_provider: None,
        actor_model: model,
        content,
        usage: usage.clone(),
        stop_reason: None,
        extensions: json!({}),
    });
    node_id
}

fn response_text(resp: &Value) -> (String, bool) {
    match resp {
        Value::String(s) => (s.clone(), false),
        Value::Object(map) => {
            if let Some(e) = map.get("error").and_then(Value::as_str) {
                (e.to_string(), true)
            } else if let Some(o) = map.get("output").and_then(Value::as_str) {
                (o.to_string(), false)
            } else if let Some(o) = map.get("result").and_then(Value::as_str) {
                (o.to_string(), false)
            } else if let Some(o) = map.get("content").and_then(Value::as_str) {
                (o.to_string(), false)
            } else {
                (resp.to_string(), false)
            }
        }
        Value::Null => (String::new(), false),
        other => (other.to_string(), false),
    }
}

impl Adapter for QwenAdapter {
    fn harness_id(&self) -> &'static str {
        "qwen"
    }

    fn decode(&self, source: &Path) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
        let file = std::fs::File::open(source).map_err(|e| io_err(source, e))?;
        let reader = std::io::BufReader::new(file);
        let mut graph = CanonicalGraph { nodes: Vec::new() };
        let mut losses = LossAccounting::default();
        let mut last_node: Option<String> = None;
        let mut id_map: HashMap<String, String> = HashMap::new();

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
            let parent = v
                .get("parentUuid")
                .and_then(Value::as_str)
                .and_then(|p| id_map.get(p).cloned())
                .or_else(|| last_node.clone());
            let msg = v.get("message").cloned().unwrap_or(json!({}));
            let usage = parse_usage(&v);
            let mut created: Vec<String> = Vec::new();
            match ty {
                "user" | "system" => {
                    let mut content = Vec::new();
                    if let Some(parts) = msg.get("parts").and_then(Value::as_array) {
                        for p in parts {
                            if let Some(t) = p.get("text").and_then(Value::as_str) {
                                content.push(text_block(Some(t.to_string())));
                            } else {
                                losses.add(None, "part", "part sin text en user/system, contada");
                            }
                            if p.get("partMetadata").is_some() {
                                losses.add(
                                    None,
                                    "partMetadata",
                                    "metadatos de parte no portables, contados",
                                );
                            }
                        }
                    }
                    let (kind, role) = if ty == "system" {
                        (Kind::AssistantMessage, "system")
                    } else {
                        (Kind::UserMessage, "user")
                    };
                    let nid = push_node(&mut graph, parent, kind, role, None, content, ts, &usage);
                    created.push(nid);
                }
                "assistant" => {
                    let model = v.get("model").and_then(Value::as_str).map(str::to_string);
                    if let Some(parts) = msg.get("parts").and_then(Value::as_array) {
                        for p in parts {
                            let node_parent = created.last().cloned().or_else(|| parent.clone());
                            if p.get("thought").and_then(Value::as_bool) == Some(true) {
                                let text =
                                    p.get("text").and_then(Value::as_str).map(str::to_string);
                                let nid = push_node(
                                    &mut graph,
                                    node_parent,
                                    Kind::Reasoning,
                                    "assistant",
                                    model.clone(),
                                    vec![ContentBlock {
                                        block_type: "reasoning".into(),
                                        text,
                                        call_id: None,
                                        tool: None,
                                        arguments: None,
                                        is_error: false,
                                    }],
                                    ts,
                                    &usage,
                                );
                                created.push(nid);
                            } else if let Some(fc) = p.get("functionCall") {
                                let content = vec![ContentBlock {
                                    block_type: "tool_call".into(),
                                    text: None,
                                    call_id: fc
                                        .get("id")
                                        .and_then(Value::as_str)
                                        .map(str::to_string),
                                    tool: fc
                                        .get("name")
                                        .and_then(Value::as_str)
                                        .map(str::to_string),
                                    arguments: Some(
                                        fc.get("args").cloned().unwrap_or_else(|| json!({})),
                                    ),
                                    is_error: false,
                                }];
                                let nid = push_node(
                                    &mut graph,
                                    node_parent.clone(),
                                    Kind::ToolCall,
                                    "assistant",
                                    model.clone(),
                                    content,
                                    ts,
                                    &usage,
                                );
                                created.push(nid);
                            } else if let Some(t) = p.get("text").and_then(Value::as_str) {
                                let nid = push_node(
                                    &mut graph,
                                    node_parent,
                                    Kind::AssistantMessage,
                                    "assistant",
                                    model.clone(),
                                    vec![text_block(Some(t.to_string()))],
                                    ts,
                                    &usage,
                                );
                                created.push(nid);
                            } else {
                                losses.add(None, "part", "part desconocida en assistant, contada");
                            }
                            if p.get("partMetadata").is_some() {
                                losses.add(
                                    None,
                                    "partMetadata",
                                    "metadatos de parte no portables, contados",
                                );
                            }
                        }
                    }
                    if created.is_empty() {
                        let nid = push_node(
                            &mut graph,
                            parent,
                            Kind::AssistantMessage,
                            "assistant",
                            model,
                            Vec::new(),
                            ts,
                            &usage,
                        );
                        created.push(nid);
                    }
                }
                "tool_result" => {
                    let mut from_parts = false;
                    if let Some(parts) = msg.get("parts").and_then(Value::as_array) {
                        for p in parts {
                            if let Some(fr) = p.get("functionResponse") {
                                from_parts = true;
                                let resp = fr.get("response").cloned().unwrap_or(Value::Null);
                                let (text, is_error) = response_text(&resp);
                                let node_parent =
                                    created.last().cloned().or_else(|| parent.clone());
                                let content = vec![ContentBlock {
                                    block_type: "tool_result".into(),
                                    text: Some(text),
                                    call_id: fr
                                        .get("id")
                                        .and_then(Value::as_str)
                                        .map(str::to_string),
                                    tool: fr
                                        .get("name")
                                        .and_then(Value::as_str)
                                        .map(str::to_string),
                                    arguments: None,
                                    is_error,
                                }];
                                let nid = push_node(
                                    &mut graph,
                                    node_parent,
                                    Kind::ToolResult,
                                    "tool",
                                    None,
                                    content,
                                    ts,
                                    &usage,
                                );
                                created.push(nid);
                            }
                        }
                    }
                    if !from_parts && let Some(tcr) = v.get("toolCallResult") {
                        let text = tcr
                            .get("resultDisplay")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let is_error = tcr.get("status").and_then(Value::as_str) == Some("error");
                        let content = vec![ContentBlock {
                            block_type: "tool_result".into(),
                            text: Some(text),
                            call_id: tcr
                                .get("callId")
                                .and_then(Value::as_str)
                                .map(str::to_string),
                            tool: None,
                            arguments: None,
                            is_error,
                        }];
                        let nid = push_node(
                            &mut graph,
                            parent.clone(),
                            Kind::ToolResult,
                            "tool",
                            None,
                            content,
                            ts,
                            &usage,
                        );
                        created.push(nid);
                    }
                    if v.get("toolCallResult").is_some() {
                        losses.add(
                            created.first().cloned(),
                            "toolCallResult",
                            "display duplicado de tool_result, contado",
                        );
                    }
                }
                other => {
                    losses.add(None, other, "tipo de linea qwen no portable, contado");
                }
            }
            if let Some(last_created) = created.last() {
                if let Some(u) = v.get("uuid").and_then(Value::as_str) {
                    id_map.insert(u.to_string(), last_created.clone());
                }
                last_node = Some(last_created.clone());
            }
        }
        graph.validate()?;
        Ok((graph, losses))
    }

    fn encode(&self, graph: &CanonicalGraph, out: &Path) -> Result<LossAccounting, UrsError> {
        graph.validate()?;
        std::fs::create_dir_all(out).map_err(|e| io_err(out, e))?;
        let mut losses = LossAccounting::default();
        let session_id = uuid::Uuid::now_v7().to_string();
        let mut lines: Vec<String> = Vec::with_capacity(graph.nodes.len());
        let mut q_ids: HashMap<String, String> = HashMap::new();
        let mut prev: Option<String> = None;
        for node in &graph.nodes {
            let q_uuid = uuid::Uuid::now_v7().to_string();
            q_ids.insert(node.node_id.clone(), q_uuid.clone());
            let parent_uuid = node
                .parent_id
                .as_ref()
                .and_then(|p| q_ids.get(p).cloned())
                .or_else(|| prev.clone());
            let (ty, provenance, subtype, message) = node_to_qwen(node, &mut losses);
            let mut line = json!({
                "uuid": q_uuid,
                "parentUuid": parent_uuid,
                "sessionId": session_id,
                "timestamp": crate::pi::ms_to_iso_pub(node.timestamp_unix_ms),
                "type": ty,
                "provenance": provenance,
                "cwd": ".",
                "version": "0.30.9",
                "message": message,
            });
            if let Some(st) = subtype {
                line["subtype"] = json!(st);
            }
            if ty == "assistant" {
                line["model"] = json!(node.actor_model.clone().unwrap_or_default());
            }
            lines.push(line.to_string());
            prev = Some(q_uuid);
        }
        let mut body = lines.join("\n");
        if !body.is_empty() {
            body.push('\n');
        }
        let dest = out.join(format!("{session_id}.jsonl"));
        std::fs::write(&dest, body).map_err(|e| io_err(&dest, e))?;
        Ok(losses)
    }
}

fn node_to_qwen(
    node: &CanonicalNode,
    losses: &mut LossAccounting,
) -> (&'static str, &'static str, Option<&'static str>, Value) {
    match node.kind {
        Kind::UserMessage => {
            let parts: Vec<Value> = node
                .content
                .iter()
                .filter_map(|c| {
                    if c.block_type == "text" {
                        Some(json!({"text": c.text.clone().unwrap_or_default()}))
                    } else {
                        losses.add(
                            Some(node.node_id.clone()),
                            &c.block_type,
                            "bloque no encodable a qwen, contado",
                        );
                        None
                    }
                })
                .collect();
            (
                "user",
                "real_user",
                None,
                json!({"role": "user", "parts": parts}),
            )
        }
        Kind::AssistantMessage => {
            let parts: Vec<Value> = node
                .content
                .iter()
                .filter_map(|c| {
                    if c.block_type == "text" {
                        Some(json!({"text": c.text.clone().unwrap_or_default()}))
                    } else {
                        losses.add(
                            Some(node.node_id.clone()),
                            &c.block_type,
                            "bloque no encodable a qwen, contado",
                        );
                        None
                    }
                })
                .collect();
            if node.actor_role == "system" {
                (
                    "system",
                    "system",
                    Some("permission_context_snapshot"),
                    json!({"role": "user", "parts": parts}),
                )
            } else {
                (
                    "assistant",
                    "assistant_output",
                    None,
                    json!({"role": "model", "parts": parts}),
                )
            }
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
            (
                "assistant",
                "assistant_output",
                None,
                json!({
                    "role": "model",
                    "parts": [{"functionCall": {"id": call_id, "name": name, "args": args}}],
                }),
            )
        }
        Kind::ToolResult => {
            let c = node.content.first();
            let call_id = c
                .and_then(|c| c.call_id.clone())
                .unwrap_or_else(|| node.node_id.clone());
            let name = c
                .and_then(|c| c.tool.clone())
                .unwrap_or_else(|| "unknown".to_string());
            let text = c.and_then(|c| c.text.clone()).unwrap_or_default();
            let is_error = c.is_some_and(|c| c.is_error);
            if node.content.len() > 1 {
                losses.add(
                    Some(node.node_id.clone()),
                    "tool_result:extra_blocks",
                    "bloques extra no portables, contados",
                );
            }
            let response = if is_error {
                json!({"error": text})
            } else {
                json!({"output": text})
            };
            (
                "tool_result",
                "tool_result",
                None,
                json!({
                    "role": "user",
                    "parts": [{"functionResponse": {
                        "id": call_id, "name": name, "response": response,
                    }}],
                }),
            )
        }
        Kind::Reasoning => {
            let parts: Vec<Value> = node
                .content
                .iter()
                .filter_map(|c| {
                    if c.block_type == "reasoning" || c.block_type == "text" {
                        Some(json!({
                            "text": c.text.clone().unwrap_or_default(),
                            "thought": true,
                        }))
                    } else {
                        losses.add(
                            Some(node.node_id.clone()),
                            &c.block_type,
                            "bloque no encodable a qwen reasoning, contado",
                        );
                        None
                    }
                })
                .collect();
            (
                "assistant",
                "assistant_output",
                None,
                json!({"role": "model", "parts": parts}),
            )
        }
    }
}
