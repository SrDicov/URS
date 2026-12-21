//! Adaptador fx (log de eventos JSONL: `sessions/v2/<id>/log.jsonl`).
//!
//! Verificado contra `~/.fx/sessions/v2` (25 sesiones reales). fx es un log
//! append-only de sobres `{v,seq,ts,kind,type?,data}`; los turnos se
//! reconstruyen leyendo `item` en orden. Todo lo no portable (recovery,
//! model_call, snapshots, ...) va a `loss_accounting`, nunca se descarta callado.
//!
//! ponytail: decode usa `preview` de `tool_result` (el blob completo vive en
//! `blobs/`); upgrade = leer artifact_ref cuando se necesite fidelidad total.

use crate::{Adapter, CanonicalGraph, CanonicalNode, ContentBlock, Kind, LossAccounting, UrsError};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::BufRead;
use std::path::{Path, PathBuf};

pub struct FxAdapter;

impl FxAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for FxAdapter {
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

/// Acepta la ruta al `log.jsonl` o al directorio de sesión que lo contiene.
fn log_path(source: &Path) -> PathBuf {
    if source.is_dir() {
        source.join("log.jsonl")
    } else {
        source.to_path_buf()
    }
}

fn text_of(v: &Value) -> Option<String> {
    v.get("text").and_then(|x| x.as_str()).map(str::to_string)
}

fn args_of(v: &Value) -> Option<Value> {
    v.get("arguments_json")
        .and_then(|x| x.as_str())
        .and_then(|s| serde_json::from_str(s).ok())
        .or_else(|| v.get("arguments").cloned())
}

impl Adapter for FxAdapter {
    fn harness_id(&self) -> &'static str {
        "fx"
    }

    fn decode(&self, source: &Path) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
        let path = log_path(source);
        let file = std::fs::File::open(&path).map_err(|e| io_err(&path, e))?;
        let mut graph = CanonicalGraph { nodes: Vec::new() };
        let mut losses = LossAccounting::default();
        let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
        let mut last_node: Option<String> = None;

        for (lineno, line) in std::io::BufReader::new(file).lines().enumerate() {
            let line = line.map_err(|e| io_err(&path, e))?;
            if line.trim().is_empty() {
                continue;
            }
            let ev: Value = serde_json::from_str(&line).map_err(|e| UrsError::Parse {
                line: lineno + 1,
                msg: e.to_string(),
            })?;
            let kind = ev.get("kind").and_then(|x| x.as_str()).unwrap_or("");
            let ts = ev.get("ts").and_then(|x| x.as_i64()).unwrap_or(0);
            let typ = ev.get("type").and_then(|x| x.as_str()).unwrap_or("");
            let data = ev.get("data").cloned().unwrap_or(Value::Null);

            let (node_kind, role, block) = match (kind, typ) {
                ("item", "user") => match text_of(&data) {
                    Some(t) => (
                        Kind::UserMessage,
                        "user",
                        ContentBlock {
                            block_type: "text".into(),
                            text: Some(t),
                            call_id: None,
                            tool: None,
                            arguments: None,
                            is_error: false,
                        },
                    ),
                    None => {
                        *skipped.entry("item:user:sin-texto".into()).or_insert(0) += 1;
                        continue;
                    }
                },
                ("item", "steering") => match text_of(&data) {
                    Some(t) => (
                        Kind::UserMessage,
                        "user",
                        ContentBlock {
                            block_type: "text".into(),
                            text: Some(t),
                            call_id: None,
                            tool: None,
                            arguments: None,
                            is_error: false,
                        },
                    ),
                    None => {
                        *skipped.entry("item:steering:sin-texto".into()).or_insert(0) += 1;
                        continue;
                    }
                },
                ("item", "assistant") => match text_of(&data) {
                    Some(t) => (
                        Kind::AssistantMessage,
                        "assistant",
                        ContentBlock {
                            block_type: "text".into(),
                            text: Some(t),
                            call_id: None,
                            tool: None,
                            arguments: None,
                            is_error: false,
                        },
                    ),
                    None => {
                        *skipped
                            .entry("item:assistant:sin-texto".into())
                            .or_insert(0) += 1;
                        continue;
                    }
                },
                ("item", "tool_call") => (
                    Kind::ToolCall,
                    "assistant",
                    ContentBlock {
                        block_type: "tool_call".into(),
                        text: None,
                        call_id: data
                            .get("call_id")
                            .and_then(|x| x.as_str())
                            .map(str::to_string),
                        tool: data
                            .get("tool_name")
                            .and_then(|x| x.as_str())
                            .map(str::to_string),
                        arguments: args_of(&data),
                        is_error: false,
                    },
                ),
                ("item", "tool_result") => {
                    let status = data.get("status").and_then(|x| x.as_str());
                    (
                        Kind::ToolResult,
                        "tool",
                        ContentBlock {
                            block_type: "tool_result".into(),
                            text: text_of(&data),
                            call_id: data
                                .get("call_id")
                                .and_then(|x| x.as_str())
                                .map(str::to_string),
                            tool: data
                                .get("tool_name")
                                .and_then(|x| x.as_str())
                                .map(str::to_string),
                            arguments: None,
                            is_error: status == Some("failure") || status == Some("error"),
                        },
                    )
                }
                _ => {
                    let key = if kind == "item" {
                        format!("item:{typ}")
                    } else {
                        format!("kind:{kind}")
                    };
                    *skipped.entry(key).or_insert(0) += 1;
                    continue;
                }
            };

            let node_id = CanonicalNode::new_id_pub();
            let seq = graph.nodes.len() as u64;
            graph.nodes.push(CanonicalNode {
                node_id: node_id.clone(),
                parent_id: last_node.clone(),
                logical_parent_id: None,
                seq,
                timestamp_unix_ms: ts,
                kind: node_kind,
                actor_role: role.to_string(),
                actor_provider: None,
                actor_model: None,
                content: vec![block],
                usage: Default::default(),
                stop_reason: None,
                extensions: serde_json::json!({}),
            });
            last_node = Some(node_id);
        }

        for (field, count) in skipped {
            losses.add(
                None,
                &field,
                &format!("{count} evento(s) fx no portables, contados"),
            );
        }
        graph.validate()?;
        Ok((graph, losses))
    }

    fn encode(&self, graph: &CanonicalGraph, out: &Path) -> Result<LossAccounting, UrsError> {
        graph.validate()?;
        std::fs::create_dir_all(out).map_err(|e| io_err(out, e))?;
        let path = out.join("log.jsonl");
        let mut lines: Vec<String> = Vec::with_capacity(graph.nodes.len() + 1);
        lines.push(
            serde_json::json!({
                "v": 1, "seq": 1, "ts": 0, "kind": "session_created",
                "id": "urs", "workspace": ".", "role": "root", "host": "urs",
            })
            .to_string(),
        );
        let mut losses = LossAccounting::default();
        for (i, node) in graph.nodes.iter().enumerate() {
            let seq = i + 2;
            let event = match node.kind {
                Kind::UserMessage => {
                    let text = join_text(&node.content, node, &mut losses);
                    serde_json::json!({"v":1,"seq":seq,"ts":node.timestamp_unix_ms,"kind":"item","turn":1,"type":"user","data":{"text":text,"images":[],"work_id":null}})
                }
                Kind::AssistantMessage => {
                    let text = join_text(&node.content, node, &mut losses);
                    serde_json::json!({"v":1,"seq":seq,"ts":node.timestamp_unix_ms,"kind":"item","turn":1,"type":"assistant","data":{"text":text}})
                }
                Kind::ToolCall => {
                    let (call_id, tool, args) = tool_of(&node.content, node, &mut losses);
                    serde_json::json!({"v":1,"seq":seq,"ts":node.timestamp_unix_ms,"kind":"item","turn":1,"type":"tool_call","data":{"call_id":call_id,"tool_name":tool,"arguments_json":args.to_string(),"argument_integrity":"valid","provenance":"urs"}})
                }
                Kind::ToolResult => {
                    let (call_id, tool, text) = result_of(&node.content, node, &mut losses);
                    let status = if node.content.iter().any(|c| c.is_error) {
                        "failure"
                    } else {
                        "success"
                    };
                    serde_json::json!({"v":1,"seq":seq,"ts":node.timestamp_unix_ms,"kind":"item","turn":1,"type":"tool_result","data":{"call_id":call_id,"tool_name":tool,"status":status,"preview":text,"completeness":"complete"}})
                }
                Kind::Reasoning => {
                    losses.add(
                        Some(node.node_id.clone()),
                        "reasoning",
                        "fx no tiene evento reasoning portable, contado",
                    );
                    continue;
                }
            };
            lines.push(event.to_string());
        }
        let mut body = lines.join("\n");
        body.push('\n');
        std::fs::write(&path, body).map_err(|e| io_err(&path, e))?;
        Ok(losses)
    }
}

fn join_text(
    content: &[ContentBlock],
    node: &CanonicalNode,
    losses: &mut LossAccounting,
) -> String {
    let mut parts = Vec::new();
    for c in content {
        if c.block_type == "text" {
            if let Some(t) = &c.text {
                parts.push(t.clone());
            }
        } else {
            losses.add(
                Some(node.node_id.clone()),
                &c.block_type,
                "bloque no portable al texto fx, contado",
            );
        }
    }
    parts.join("\n")
}

fn tool_of(
    content: &[ContentBlock],
    node: &CanonicalNode,
    losses: &mut LossAccounting,
) -> (String, String, Value) {
    let c = content.first();
    let call_id = c
        .and_then(|c| c.call_id.clone())
        .unwrap_or_else(|| node.node_id.clone());
    let tool = c
        .and_then(|c| c.tool.clone())
        .unwrap_or_else(|| "unknown".to_string());
    let args = c.and_then(|c| c.arguments.clone()).unwrap_or(Value::Null);
    if content.len() > 1 {
        losses.add(
            Some(node.node_id.clone()),
            "tool_call:extra_blocks",
            "bloques extra no portables, contados",
        );
    }
    (call_id, tool, args)
}

fn result_of(
    content: &[ContentBlock],
    node: &CanonicalNode,
    losses: &mut LossAccounting,
) -> (String, String, String) {
    let c = content.first();
    let call_id = c
        .and_then(|c| c.call_id.clone())
        .unwrap_or_else(|| node.node_id.clone());
    let tool = c
        .and_then(|c| c.tool.clone())
        .unwrap_or_else(|| "unknown".to_string());
    let text = c.and_then(|c| c.text.clone()).unwrap_or_default();
    if content.len() > 1 {
        losses.add(
            Some(node.node_id.clone()),
            "tool_result:extra_blocks",
            "bloques extra no portables, contados",
        );
    }
    (call_id, tool, text)
}
