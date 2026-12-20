//! Adaptador Antigravity CLI (transcript legible en brain/).
//!
//! Verificado contra disco real 2026-12-20 (`agy` 1.6.1):
//! - La verdad legible vive en `brain/<uuid>/.system_generated/logs/transcript.jsonl`
//!   con tipos USER_INPUT / PLANNER_RESPONSE / GENERIC / SYSTEM_MESSAGE / CHECKPOINT.
//! - El SQLite `conversations/<uuid>.db` guarda Protobuf sin texto legible
//!   (solo IDs/hashes): se cuenta como pérdida, nunca se inventa texto desde ahí.
//! - `encode` escribe SOLO el artefacto staging (transcript.jsonl nuevo).
//!   La instalación real en `~/.gemini/` queda fuera de Fase 1 (requiere
//!   Protobuf válido + conversation_summaries.db + jetbox_summaries_proto.pb
//!   + brain/<uuid>/; sin oráculo real no se certifica un nativo que `agy` reanude).
//!
//! ponytail: encode Fase 1 = transcript staging; upgrade = escritor Protobuf
//! validado con oráculo Docker `agy -c` en Fase 3.

use crate::{
    Adapter, CanonicalGraph, CanonicalNode, ContentBlock, Kind, LossAccounting, UrsError, Usage,
};
use std::io::BufRead;
use std::path::Path;

pub struct AntigravityAdapter;

impl AntigravityAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for AntigravityAdapter {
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

/// Extrae el texto de usuario removiendo el envoltorio `<USER_REQUEST>...</USER_REQUEST>`
/// solo si es el envoltorio completo (verificado en corpus real).
fn strip_user_wrapper(s: &str) -> String {
    let t = s.trim();
    if let Some(inner) = t
        .strip_prefix("<USER_REQUEST>")
        .and_then(|r| r.strip_suffix("</USER_REQUEST>"))
    {
        return inner.trim().to_string();
    }
    s.to_string()
}

impl Adapter for AntigravityAdapter {
    fn harness_id(&self) -> &'static str {
        "antigravity"
    }

    /// `source` = ruta al `transcript.jsonl` (o a su directorio `logs/`).
    fn decode(&self, source: &Path) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
        let path = if source.is_dir() {
            source.join("transcript.jsonl")
        } else {
            source.to_path_buf()
        };
        let file = std::fs::File::open(&path).map_err(|e| io_err(&path, e))?;
        let reader = std::io::BufReader::new(file);
        let mut graph = CanonicalGraph { nodes: Vec::new() };
        let mut losses = LossAccounting::default();
        let mut last_node: Option<String> = None;

        for (idx, line) in reader.lines().enumerate() {
            let line = line.map_err(|e| io_err(&path, e))?;
            if line.trim().is_empty() {
                continue;
            }
            let v: serde_json::Value =
                serde_json::from_str(&line).map_err(|e| UrsError::Parse {
                    line: idx + 1,
                    msg: e.to_string(),
                })?;
            let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
            let text = v.get("content").and_then(|t| t.as_str()).unwrap_or("");
            let ts = v
                .get("created_at")
                .and_then(|t| t.as_str())
                .map(crate::pi::parse_iso_ms_pub)
                .unwrap_or(0);
            let model = v.get("model").and_then(|t| t.as_str()).map(str::to_string);

            match ty {
                "USER_INPUT" => {
                    push_node(
                        &mut graph,
                        &mut last_node,
                        Kind::UserMessage,
                        "user",
                        None,
                        model,
                        vec![text_block(&strip_user_wrapper(text))],
                        ts,
                    );
                }
                "PLANNER_RESPONSE" => {
                    let mut content: Vec<ContentBlock> = Vec::new();
                    if !text.trim().is_empty() {
                        content.push(text_block(text));
                    }
                    if let Some(th) = v.get("thinking").and_then(|t| t.as_str())
                        && !th.trim().is_empty()
                    {
                        losses.add(
                            last_node.clone(),
                            "thinking",
                            "provider_state Fase 3 (pensamiento Gemini), counted",
                        );
                    }
                    if let Some(tc) = v.get("tool_calls") {
                        parse_tool_calls(tc, &mut content, &mut losses, last_node.clone());
                    }
                    // PLANNER_RESPONSE sin contenido ni tools: turno vacío explícito, no silencioso
                    if content.is_empty() {
                        content.push(text_block(""));
                    }
                    push_node(
                        &mut graph,
                        &mut last_node,
                        Kind::AssistantMessage,
                        "assistant",
                        Some("google".into()),
                        model,
                        content,
                        ts,
                    );
                }
                "GENERIC" => {
                    // Salida de herramienta o nota del modelo: texto tal cual en bloque text.
                    // ponytail: GENERIC aglutina resultados y notas; upgrade = vincular call_id
                    // desde Protobuf en Fase 3 con el campo de enlace 140.x verificado en vivo.
                    push_node(
                        &mut graph,
                        &mut last_node,
                        Kind::AssistantMessage,
                        "assistant",
                        Some("google".into()),
                        model,
                        vec![text_block(text)],
                        ts,
                    );
                }
                "SYSTEM_MESSAGE" => {
                    push_node(
                        &mut graph,
                        &mut last_node,
                        Kind::AssistantMessage,
                        "system",
                        None,
                        model,
                        vec![text_block(text)],
                        ts,
                    );
                }
                "CHECKPOINT" => {
                    losses.add(
                        None,
                        "CHECKPOINT",
                        "marcador de compactación Fase 3 (resumen en transcript), counted",
                    );
                }
                "ERROR_MESSAGE" => {
                    losses.add(None, "ERROR_MESSAGE", "error de transporte, counted");
                }
                other => {
                    losses.add(None, other, "tipo transcript no portable, counted");
                }
            }
        }
        graph.validate()?;
        Ok((graph, losses))
    }

    fn encode(&self, graph: &CanonicalGraph, out: &Path) -> Result<LossAccounting, UrsError> {
        graph.validate()?;
        std::fs::create_dir_all(out).map_err(|e| io_err(out, e))?;
        let mut losses = LossAccounting::default();
        let mut lines: Vec<String> = Vec::new();
        for node in &graph.nodes {
            match node.kind {
                Kind::UserMessage => {
                    let text = join_texts(node);
                    lines.push(
                        serde_json::json!({
                            "step_index": node.seq,
                            "source": "USER_EXPLICIT",
                            "type": "USER_INPUT",
                            "status": "DONE",
                            "created_at": crate::pi::ms_to_iso_pub(node.timestamp_unix_ms),
                            "content": format!("<USER_REQUEST>\n{text}\n</USER_REQUEST>"),
                        })
                        .to_string(),
                    );
                }
                Kind::AssistantMessage if node.actor_role == "system" => {
                    lines.push(
                        serde_json::json!({
                            "step_index": node.seq,
                            "source": "SYSTEM",
                            "type": "SYSTEM_MESSAGE",
                            "status": "DONE",
                            "created_at": crate::pi::ms_to_iso_pub(node.timestamp_unix_ms),
                            "content": join_texts(node),
                        })
                        .to_string(),
                    );
                }
                Kind::AssistantMessage => {
                    let text = join_texts(node);
                    let tool_calls: Vec<serde_json::Value> = node
                        .content
                        .iter()
                        .filter(|c| c.block_type == "tool_call")
                        .map(|c| {
                            serde_json::json!({
                                "name": c.tool.clone().unwrap_or_default(),
                                "args": c.arguments.clone().unwrap_or(serde_json::json!({})),
                                "id": c.call_id.clone().unwrap_or_default(),
                            })
                        })
                        .collect();
                    let mut obj = serde_json::json!({
                        "step_index": node.seq,
                        "source": "MODEL",
                        "type": "PLANNER_RESPONSE",
                        "status": "DONE",
                        "created_at": crate::pi::ms_to_iso_pub(node.timestamp_unix_ms),
                        "content": text,
                    });
                    if !tool_calls.is_empty() {
                        obj["tool_calls"] = serde_json::Value::String(
                            serde_json::to_string(&tool_calls).unwrap_or_default(),
                        );
                    }
                    if let Some(m) = &node.actor_model {
                        obj["model"] = serde_json::Value::String(m.clone());
                    }
                    lines.push(obj.to_string());
                }
                Kind::ToolResult => {
                    lines.push(
                        serde_json::json!({
                            "step_index": node.seq,
                            "source": "MODEL",
                            "type": "GENERIC",
                            "status": "DONE",
                            "created_at": crate::pi::ms_to_iso_pub(node.timestamp_unix_ms),
                            "content": join_texts(node),
                        })
                        .to_string(),
                    );
                }
                Kind::ToolCall | Kind::Reasoning => {
                    losses.add(
                        Some(node.node_id.clone()),
                        "kind",
                        "kind se pliega en PLANNER_RESPONSE/GENERIC en antigravity, counted",
                    );
                }
            }
        }
        let body = if lines.is_empty() {
            String::new()
        } else {
            lines.join("\n") + "\n"
        };
        let dest = out.join("transcript.jsonl");
        std::fs::write(&dest, body).map_err(|e| io_err(&dest, e))?;
        Ok(losses)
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

fn join_texts(node: &CanonicalNode) -> String {
    node.content
        .iter()
        .filter_map(|c| c.text.clone())
        .collect::<Vec<_>>()
        .join("")
}

fn parse_tool_calls(
    tc: &serde_json::Value,
    content: &mut Vec<ContentBlock>,
    losses: &mut LossAccounting,
    node_id: Option<String>,
) {
    let arr: Vec<serde_json::Value> = match tc {
        serde_json::Value::String(s) => serde_json::from_str(s).unwrap_or_default(),
        serde_json::Value::Array(a) => a.clone(),
        _ => Vec::new(),
    };
    if arr.is_empty() {
        losses.add(
            node_id,
            "tool_calls",
            "tool_calls ilegible/vacío en transcript, counted",
        );
        return;
    }
    for call in &arr {
        // `id` vacio o ausente en transcript = sin id (None), nunca Some("").
        let call_id = call
            .get("id")
            .and_then(|t| t.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        content.push(ContentBlock {
            block_type: "tool_call".into(),
            text: None,
            call_id,
            tool: call
                .get("name")
                .and_then(|t| t.as_str())
                .map(str::to_string),
            arguments: call.get("args").cloned(),
            is_error: false,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn push_node(
    graph: &mut CanonicalGraph,
    last_node: &mut Option<String>,
    kind: Kind,
    actor_role: &str,
    provider: Option<String>,
    model: Option<String>,
    content: Vec<ContentBlock>,
    ts: i64,
) {
    let node_id = CanonicalNode::new_id_pub();
    let seq = graph.nodes.len() as u64;
    graph.nodes.push(CanonicalNode {
        node_id: node_id.clone(),
        parent_id: last_node.clone(),
        logical_parent_id: None,
        seq,
        timestamp_unix_ms: ts,
        kind,
        actor_role: actor_role.to_string(),
        actor_provider: provider,
        actor_model: model,
        content,
        usage: Usage::default(),
        stop_reason: None,
        extensions: serde_json::json!({}),
    });
    *last_node = Some(node_id);
}
