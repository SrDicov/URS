//! Adaptador Pi v3 (JSONL árbol). Un archivo por adaptador (prompt §6).

use crate::{
    Adapter, CanonicalGraph, CanonicalNode, ContentBlock, Kind, LossAccounting, UrsError, Usage,
};
use std::io::BufRead;
use std::path::Path;

pub struct PiAdapter;

impl PiAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for PiAdapter {
    fn default() -> Self {
        Self::new()
    }
}

pub fn parse_iso_ms_pub(s: &str) -> i64 {
    parse_iso_ms(s)
}

pub fn ms_to_iso_pub(ms: i64) -> String {
    ms_to_iso(ms)
}

fn parse_iso_ms(s: &str) -> i64 {
    // Formato Pi: 2026-12-20T22:55:49.793Z — parse manual, sin dependencia `time`.
    // ponytail: parser ISO mínimo para el formato exacto de Pi, upgrade = crate `time` si aparece otro formato
    let b = s.as_bytes();
    if b.len() < 19 {
        return 0;
    }
    // .get() evita panic si el indice cae a mitad de un char UTF-8 multibyte.
    let num =
        |a: usize, b2: usize| -> i64 { s.get(a..b2).and_then(|x| x.parse().ok()).unwrap_or(0) };
    let (y, mo, d, h, mi, sec) = (
        num(0, 4),
        num(5, 7),
        num(8, 10),
        num(11, 13),
        num(14, 16),
        num(17, 19),
    );
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return 0;
    }
    // days from civil (Howard Hinnant)
    let yy = if mo <= 2 { y - 1 } else { y };
    let era = if yy >= 0 { yy } else { yy - 399 } / 400;
    let yoe = yy - era * 400;
    let doy = (153 * if mo > 2 { mo - 3 } else { mo + 9 } + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let frac_ms = if s.len() > 20 && s.as_bytes()[19] == b'.' {
        let raw = s
            .get(20..s.len().saturating_sub(1).max(20))
            .unwrap_or_default();
        let mut v: i64 = raw.parse().unwrap_or(0);
        for _ in raw.len()..3 {
            v *= 10;
        }
        v
    } else {
        0
    };
    ((days * 86400 + h * 3600 + mi * 60 + sec) * 1000) + frac_ms
}

impl Adapter for PiAdapter {
    fn harness_id(&self) -> &'static str {
        "pi"
    }

    fn decode(&self, source: &Path) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
        let file = std::fs::File::open(source).map_err(|e| UrsError::Io {
            path: source.to_path_buf(),
            source: e,
        })?;
        let reader = std::io::BufReader::new(file);
        let mut graph = CanonicalGraph { nodes: Vec::new() };
        let mut losses = LossAccounting::default();
        // mapa id Pi -> node_id URS (para parent)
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
            if ty == "session" {
                continue;
            }
            if ty != "message" {
                losses.add(None, ty, "non-portable entry kind (Fase 1), counted");
                continue;
            }
            let msg = v.get("message").ok_or(UrsError::Schema {
                field: "message",
                msg: "missing message object".into(),
            })?;
            let role = msg.get("role").and_then(|r| r.as_str()).unwrap_or("");
            let (kind, actor_role) = match role {
                "user" => (Kind::UserMessage, "user"),
                "assistant" => (Kind::AssistantMessage, "assistant"),
                "system" => (Kind::AssistantMessage, "system"),
                "toolResult" => (Kind::ToolResult, "tool"),
                _ => {
                    losses.add(None, &format!("role:{role}"), "unknown role, counted");
                    continue;
                }
            };
            let node_id = CanonicalNode::new_id_pub();
            // parent: Pi parentId si existe en mapa; si no, encadenar al último (formato lineal verificado)
            let pi_parent = v.get("parentId").and_then(|p| p.as_str());
            let parent_id = pi_parent
                .and_then(|p| id_map.get(p).cloned())
                .or_else(|| last_node.clone());
            let ts = msg
                .get("timestamp")
                .and_then(|t| t.as_i64())
                .or_else(|| {
                    v.get("timestamp")
                        .and_then(|t| t.as_str())
                        .map(parse_iso_ms)
                })
                .unwrap_or(0);

            let mut content: Vec<ContentBlock> = Vec::new();
            let usage = parse_usage(msg);
            let stop_reason = msg
                .get("stopReason")
                .and_then(|s| s.as_str())
                .map(str::to_string);
            let provider = msg
                .get("provider")
                .and_then(|s| s.as_str())
                .map(str::to_string);
            let model = msg
                .get("model")
                .and_then(|s| s.as_str())
                .map(str::to_string);

            match msg.get("content") {
                Some(serde_json::Value::String(s)) => {
                    content.push(ContentBlock {
                        block_type: "text".into(),
                        text: Some(s.clone()),
                        call_id: None,
                        tool: None,
                        arguments: None,
                        is_error: false,
                    });
                }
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
                            "toolCall" => content.push(ContentBlock {
                                block_type: "tool_call".into(),
                                text: None,
                                call_id: b.get("id").and_then(|t| t.as_str()).map(str::to_string),
                                tool: b.get("name").and_then(|t| t.as_str()).map(str::to_string),
                                arguments: b.get("arguments").cloned(),
                                is_error: false,
                            }),
                            "thinking" => {
                                losses.add(
                                    Some(node_id.clone()),
                                    "thinking_block",
                                    "provider_state_phase3 (signature no portable)",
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
            if role == "toolResult" {
                // contenido ya procesado como text; adjuntar metadatos de herramienta
                let cid = msg
                    .get("toolCallId")
                    .and_then(|t| t.as_str())
                    .map(str::to_string);
                let tname = msg
                    .get("toolName")
                    .and_then(|t| t.as_str())
                    .map(str::to_string);
                let is_err = msg
                    .get("isError")
                    .and_then(|t| t.as_bool())
                    .unwrap_or(false);
                for c in &mut content {
                    if c.call_id.is_none() {
                        c.call_id = cid.clone();
                    }
                    if c.tool.is_none() {
                        c.tool = tname.clone();
                    }
                    c.is_error = is_err;
                }
                if content.is_empty() {
                    content.push(ContentBlock {
                        block_type: "text".into(),
                        text: None,
                        call_id: cid,
                        tool: tname,
                        arguments: None,
                        is_error: is_err,
                    });
                }
            }

            let seq = graph.nodes.len() as u64;
            graph.nodes.push(CanonicalNode {
                node_id: node_id.clone(),
                parent_id,
                logical_parent_id: None,
                seq,
                timestamp_unix_ms: ts,
                kind,
                actor_role: actor_role.to_string(),
                actor_provider: provider,
                actor_model: model,
                content,
                usage,
                stop_reason,
                extensions: serde_json::json!({}),
            });
            if let Some(pid) = v.get("id").and_then(|i| i.as_str()) {
                id_map.insert(pid.to_string(), node_id.clone());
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
        let mut lines: Vec<String> = Vec::new();
        // header sesión: reutilizar cwd del primer nodo si existe en extensions; si no, "."
        let cwd = ".";
        lines.push(
            serde_json::json!({
                "type": "session",
                "version": 3,
                "id": uuid::Uuid::now_v7().to_string(),
                "timestamp": "2026-12-20T00:00:00.000Z",
                "cwd": cwd,
            })
            .to_string(),
        );
        // mapa node_id -> id Pi (hex8)
        let mut pi_ids: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        let mut prev_pi: Option<String> = None;
        for node in &graph.nodes {
            let pi_id = format!("{:08x}", (node.seq.wrapping_mul(2654435761) & 0xFFFF_FFFF));
            pi_ids.insert(node.node_id.clone(), pi_id.clone());
            let parent_pi: Option<String> = node
                .parent_id
                .as_ref()
                .and_then(|p| pi_ids.get(p).cloned())
                .or_else(|| prev_pi.clone());
            let msg = node_to_pi_message(node, &mut losses);
            lines.push(
                serde_json::json!({
                    "type": "message",
                    "id": pi_id,
                    "parentId": parent_pi,
                    "timestamp": ms_to_iso(node.timestamp_unix_ms),
                    "message": msg,
                })
                .to_string(),
            );
            prev_pi = Some(pi_id);
        }
        let body = lines.join("\n") + "\n";
        let dest = out.join("session.jsonl");
        std::fs::write(&dest, body).map_err(|e| UrsError::Io {
            path: dest,
            source: e,
        })?;
        Ok(losses)
    }
}

fn parse_usage(msg: &serde_json::Value) -> Usage {
    let mut u = Usage::default();
    if let Some(us) = msg.get("usage") {
        u.input_tokens = us.get("input").and_then(|v| v.as_i64()).unwrap_or(0);
        u.output_tokens = us.get("output").and_then(|v| v.as_i64()).unwrap_or(0);
        u.cache_read_tokens = us.get("cacheRead").and_then(|v| v.as_i64()).unwrap_or(0);
        u.cache_write_tokens = us.get("cacheWrite").and_then(|v| v.as_i64()).unwrap_or(0);
        u.reasoning_tokens = 0;
        u.cost_usd = us
            .get("cost")
            .and_then(|c| c.get("total"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
    }
    u
}

fn node_to_pi_message(node: &CanonicalNode, losses: &mut LossAccounting) -> serde_json::Value {
    match node.kind {
        Kind::UserMessage => {
            let blocks: Vec<serde_json::Value> = node
                .content
                .iter()
                .map(|c| {
                    serde_json::json!({"type":"text","text": c.text.clone().unwrap_or_default()})
                })
                .collect();
            serde_json::json!({"role":"user","content": blocks, "timestamp": node.timestamp_unix_ms})
        }
        Kind::AssistantMessage if node.actor_role == "system" => {
            let text = node
                .content
                .iter()
                .filter_map(|c| c.text.clone())
                .collect::<Vec<_>>()
                .join("");
            serde_json::json!({"role":"system","content": text, "timestamp": node.timestamp_unix_ms})
        }
        Kind::AssistantMessage => {
            let mut blocks: Vec<serde_json::Value> = Vec::new();
            for c in &node.content {
                match c.block_type.as_str() {
                    "text" => blocks.push(
                        serde_json::json!({"type":"text","text": c.text.clone().unwrap_or_default()}),
                    ),
                    "tool_call" => blocks.push(serde_json::json!({
                        "type":"toolCall",
                        "id": c.call_id.clone().unwrap_or_default(),
                        "name": c.tool.clone().unwrap_or_default(),
                        "arguments": c.arguments.clone().unwrap_or(serde_json::json!({})),
                    })),
                    other => {
                        losses.add(Some(node.node_id.clone()), other, "block not encodable to pi, counted");
                    }
                }
            }
            serde_json::json!({
                "role":"assistant",
                "content": blocks,
                "provider": node.actor_provider.clone().unwrap_or_default(),
                "model": node.actor_model.clone().unwrap_or_default(),
                "usage": {"input": node.usage.input_tokens, "output": node.usage.output_tokens,
                          "cacheRead": node.usage.cache_read_tokens, "cacheWrite": node.usage.cache_write_tokens,
                          "cost": {"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"total": node.usage.cost_usd}},
                "stopReason": node.stop_reason.clone().unwrap_or_default(),
                "timestamp": node.timestamp_unix_ms,
            })
        }
        Kind::ToolResult => {
            let first = node.content.first();
            let text = first.and_then(|c| c.text.clone()).unwrap_or_default();
            serde_json::json!({
                "role":"toolResult",
                "content": [{"type":"text","text": text}],
                "toolCallId": first.and_then(|c| c.call_id.clone()).unwrap_or_default(),
                "toolName": first.and_then(|c| c.tool.clone()).unwrap_or_default(),
                "isError": first.map(|c| c.is_error).unwrap_or(false),
                "timestamp": node.timestamp_unix_ms,
            })
        }
        Kind::ToolCall | Kind::Reasoning => {
            losses.add(
                Some(node.node_id.clone()),
                "kind",
                "kind folds into assistant blocks in pi, counted",
            );
            serde_json::json!({"role":"assistant","content":[],"timestamp": node.timestamp_unix_ms})
        }
    }
}

fn ms_to_iso(ms: i64) -> String {
    // ponytail: formateador ISO mínimo, upgrade = crate `time` si Fase 2 necesita otro formato
    let sec = ms / 1000;
    let msec = ms.rem_euclid(1000);
    let days = sec.div_euclid(86400);
    let sod = sec.rem_euclid(86400);
    let (h, mi, s) = (sod / 3600, (sod % 3600) / 60, sod % 60);
    // civil from days (Hinnant)
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{msec:03}Z")
}
