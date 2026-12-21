//! Adaptador DeepSeek Harness v4 (`session.v4.jsonl.zstd`).
//!
//! Formato verificado contra disco real y contra el repo local
//! `~/Proyectos/deepseek-harness/packages/session/session-format-v3-to-v4/src/relationships.ts`:
//! - Header línea 1: `{"type":"session","version":4,"id","createdAt","cwd",...}` con claves estrictas.
//! - Eventos con `seq` contiguo desde 0, `time` ms Unix, `data` objeto.
//! - Superficie (system/user/developer/assistant/tool result) exige `surfaceOp:"append"`.
//! - `tool/call` debe coincidir exactamente con el `tool-call` anunciado en el
//!   `assistant/message` previo (mismo id/name/arguments como string JSON).
//! - Turn/step: `turn/start` abre turno N, `step/start` abre step 1..N, cierran con end.
//!
//! Decode: descomprime con el CLI `zstd` del sistema (verificado `/usr/bin/zstd` 1.6.0),
//! sin dependencia nueva. Encode: genera JSONL v4 válido por construcción y lo comprime
//! a staging (`<projkey>/<sessionId>/session.v4.jsonl.zstd`); nunca toca `~/.dsh/` sin `--yes`.
//!   ponytail: compresión vía CLI zstd del host, upgrade = crate `zstd` si Fase 2 lo exige;
//!   registro en `workspace.json` queda fuera (install real con app cerrada fría).

use crate::{
    Adapter, CanonicalGraph, CanonicalNode, ContentBlock, Kind, LossAccounting, UrsError, Usage,
};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

pub struct DeepSeekAdapter;

impl DeepSeekAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for DeepSeekAdapter {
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

/// Tope duro de salida descomprimida anti decompression-bomb.
/// ponytail: cap fijo 512 MiB, upgrade = configurable/streaming si el corpus supera sesiones de ese tamano.
const ZSTD_MAX_OUT: usize = 512 * 1024 * 1024;
/// Plazo de reloj para que el subproceso zstd termine; al expirar se mata.
const ZSTD_TIMEOUT_MS_DEFAULT: u64 = 30_000;

// Hooks de entorno para tests deterministicos (zstd falso/lento); en prod usan default.
fn zstd_bin() -> String {
    std::env::var("URS_ZSTD_BIN").unwrap_or_else(|_| "zstd".to_string())
}

fn zstd_timeout() -> Duration {
    let ms = std::env::var("URS_ZSTD_TIMEOUT_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(ZSTD_TIMEOUT_MS_DEFAULT);
    Duration::from_millis(ms)
}

fn zstd_max_out() -> usize {
    std::env::var("URS_ZSTD_MAX_OUT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(ZSTD_MAX_OUT)
}

fn zstd_decompress(path: &Path) -> Result<Vec<u8>, UrsError> {
    let mut child = Command::new(zstd_bin())
        .args(["-dc", "--stdout"])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| io_err(Path::new("zstd"), e))?;
    let stdout = child.stdout.take().ok_or(UrsError::Schema {
        field: "zstd",
        msg: "stdout no capturado".into(),
    })?;
    let max_out = zstd_max_out();
    // Lector en hilo aparte para que el hilo principal pueda imponer un deadline real.
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        let mut out = Vec::new();
        // Lee como maximo cap+1 bytes: si sobra, es bomba o archivo gigante.
        let res = stdout.take(max_out as u64 + 1).read_to_end(&mut out);
        let _ = tx.send((res, out));
    });
    let deadline = Instant::now() + zstd_timeout();
    let (res, out) = loop {
        match rx.try_recv() {
            Ok(v) => break v,
            Err(mpsc::TryRecvError::Disconnected) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(UrsError::Schema {
                    field: "zstd",
                    msg: "lector zstd termino anormalmente".into(),
                });
            }
            Err(mpsc::TryRecvError::Empty) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = reader.join();
                    return Err(UrsError::Schema {
                        field: "zstd",
                        msg: format!("timeout tras {} ms", zstd_timeout().as_millis()),
                    });
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
    };
    let _ = reader.join();
    res.map_err(|e| io_err(path, e))?;
    if out.len() > max_out {
        let _ = child.kill();
        let _ = child.wait();
        return Err(UrsError::Schema {
            field: "zstd",
            msg: format!("salida excede tope de {max_out} bytes"),
        });
    }
    let status = child.wait().map_err(|e| io_err(path, e))?;
    if !status.success() {
        return Err(UrsError::Schema {
            field: "zstd",
            msg: format!("zstd -dc fallo con {}", status.code().unwrap_or(-1)),
        });
    }
    Ok(out)
}

fn zstd_compress_to(path: &Path, data: &[u8]) -> Result<(), UrsError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
    }
    // ponytail: encode no parsea input externo; el timeout de reloj cubre decode (input no confiable).
    let mut child = Command::new(zstd_bin())
        .args(["-q", "-f", "-o"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| io_err(Path::new("zstd"), e))?;
    let mut stdin = child.stdin.take().ok_or(UrsError::Schema {
        field: "zstd",
        msg: "stdin no capturado".into(),
    })?;
    stdin.write_all(data).map_err(|e| io_err(path, e))?;
    drop(stdin);
    let status = child.wait().map_err(|e| io_err(path, e))?;
    if !status.success() {
        return Err(UrsError::Schema {
            field: "zstd",
            msg: format!("zstd -o fallo con {}", status.code().unwrap_or(-1)),
        });
    }
    Ok(())
}

/// `--<projectKey(cwd)>--` estilo DSH: `/a/b` -> `--a-b--` (solo staging).
fn project_key(cwd: &str) -> String {
    let flat: String = cwd
        .trim_matches('/')
        .chars()
        .map(|c| if c == '/' { '-' } else { c })
        .collect();
    format!("--{flat}--")
}

impl Adapter for DeepSeekAdapter {
    fn harness_id(&self) -> &'static str {
        "deepseek"
    }

    /// `source` = ruta a `session.v4.jsonl.zstd` (comprimido) o a un `.jsonl` plano.
    fn decode(&self, source: &Path) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
        let raw: Vec<u8> = if source.extension().is_some_and(|e| e == "zstd") {
            zstd_decompress(source)?
        } else {
            std::fs::read(source).map_err(|e| io_err(source, e))?
        };
        let text = String::from_utf8_lossy(&raw);
        let mut graph = CanonicalGraph { nodes: Vec::new() };
        let mut losses = LossAccounting::default();
        let mut last_node: Option<String> = None;
        let mut expected_seq: i64 = 0;

        for (idx, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let v: serde_json::Value = serde_json::from_str(line).map_err(|e| UrsError::Parse {
                line: idx + 1,
                msg: e.to_string(),
            })?;
            let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
            if ty == "session" {
                continue;
            }
            // seq contiguo desde 0 (contrato v4); violación = error tipado, no panic.
            if let Some(seq) = v.get("seq").and_then(|s| s.as_i64()) {
                if seq != expected_seq {
                    return Err(UrsError::Validation {
                        msg: format!(
                            "seq no contiguo: linea {} seq={seq} esperado={expected_seq}",
                            idx + 1
                        ),
                    });
                }
                expected_seq += 1;
            }
            let data = v.get("data").cloned().unwrap_or(serde_json::json!({}));
            let ts = v.get("time").and_then(|t| t.as_i64()).unwrap_or(0);
            match ty {
                "user/message" | "system/message" | "developer/message" => {
                    let role = ty.trim_end_matches("/message");
                    let kind = if role == "user" {
                        Kind::UserMessage
                    } else {
                        Kind::AssistantMessage
                    };
                    let content = blocks_from_message(&data);
                    push(
                        &mut graph,
                        &mut last_node,
                        kind,
                        role,
                        None,
                        None,
                        content,
                        ts,
                    );
                }
                "assistant/message" => {
                    let msg = data
                        .get("message")
                        .cloned()
                        .unwrap_or(serde_json::json!({}));
                    let mut content = blocks_from_message(&msg);
                    // reasoning opaco: nunca cruza de proveedor; se cuenta.
                    content.retain(|c| {
                        if c.block_type == "thinking" {
                            losses.add(
                                last_node.clone(),
                                "reasoning_block",
                                "provider_state Fase 3 (reasoning DSH), counted",
                            );
                            false
                        } else {
                            true
                        }
                    });
                    push(
                        &mut graph,
                        &mut last_node,
                        Kind::AssistantMessage,
                        "assistant",
                        None,
                        None,
                        content,
                        ts,
                    );
                }
                "tool/result" => {
                    let msg = data
                        .get("message")
                        .cloned()
                        .unwrap_or(serde_json::json!({}));
                    let mut content = blocks_from_message(&msg);
                    for c in &mut content {
                        if c.call_id.is_none() {
                            c.call_id = msg
                                .get("toolCallId")
                                .and_then(|t| t.as_str())
                                .map(str::to_string);
                        }
                        if c.tool.is_none() {
                            c.tool = msg
                                .get("source")
                                .and_then(|s| s.get("name"))
                                .and_then(|t| t.as_str())
                                .map(str::to_string);
                        }
                    }
                    push(
                        &mut graph,
                        &mut last_node,
                        Kind::ToolResult,
                        "tool",
                        None,
                        None,
                        content,
                        ts,
                    );
                }
                "agent/inbox/spliced" => {
                    // Spawns “user” sintéticos del inbox: se proyectan como user solo si
                    // traen contenido visible; el resto se cuenta.
                    if let Some(ins) = data.get("inserted").and_then(|i| i.as_array()) {
                        for item in ins {
                            let content = blocks_from_message(item);
                            if content.is_empty() {
                                losses.add(None, "inbox_spliced", "item inbox vacio, counted");
                            } else {
                                push(
                                    &mut graph,
                                    &mut last_node,
                                    Kind::UserMessage,
                                    "user",
                                    None,
                                    None,
                                    content,
                                    ts,
                                );
                            }
                        }
                    } else {
                        losses.add(None, "agent/inbox/spliced", "sin inserted, counted");
                    }
                }
                _ => {
                    losses.add(None, ty, "evento v4 no portable (control/runtime), counted");
                }
            }
        }
        graph.validate()?;
        Ok((graph, losses))
    }

    fn encode(&self, graph: &CanonicalGraph, out: &Path) -> Result<LossAccounting, UrsError> {
        graph.validate()?;
        let mut losses = LossAccounting::default();
        let session_id = format!("session-{}", uuid::Uuid::now_v7());
        let cwd = graph
            .nodes
            .first()
            .and_then(|n| n.extensions.get("cwd"))
            .and_then(|c| c.as_str())
            .unwrap_or(".")
            .to_string();
        let created = graph
            .nodes
            .first()
            .map(|n| n.timestamp_unix_ms)
            .unwrap_or(0);

        let mut events: Vec<serde_json::Value> = Vec::new();
        events.push(serde_json::json!({
            "type": "session", "version": 4, "id": session_id,
            "createdAt": created, "cwd": cwd, "isSeeded": true, "delegationDepth": 0,
        }));
        let mut seq: i64 = 0;
        let mut turn: i64 = 0;
        let mut step: i64 = 0;
        let emit = |events: &mut Vec<serde_json::Value>,
                    seq: &mut i64,
                    ty: &str,
                    time: i64,
                    data: serde_json::Value,
                    surface: bool| {
            let mut e = serde_json::json!({"type": ty, "seq": *seq, "time": time, "data": data});
            if surface {
                e["surfaceOp"] = serde_json::Value::String("append".into());
            }
            events.push(e);
            *seq += 1;
        };

        // System inicial fijo y mínimo (protegido, debe ser el primer surface).
        emit(
            &mut events,
            &mut seq,
            "system/message",
            created,
            serde_json::json!({
                "turn": 0, "step": 0,
                "message": {"role": "system", "content": [{"type": "text", "text": "You are a coding assistant."}]},
            }),
            true,
        );

        let mut in_turn = false;
        let mut in_step = false;
        for node in &graph.nodes {
            match node.kind {
                Kind::UserMessage => {
                    if in_step {
                        emit(
                            &mut events,
                            &mut seq,
                            "step/end",
                            node.timestamp_unix_ms,
                            serde_json::json!({"turn": turn, "step": step}),
                            false,
                        );
                    }
                    if in_turn {
                        emit(
                            &mut events,
                            &mut seq,
                            "turn/end",
                            node.timestamp_unix_ms,
                            serde_json::json!({"turn": turn}),
                            false,
                        );
                    }
                    turn += 1;
                    emit(
                        &mut events,
                        &mut seq,
                        "turn/start",
                        node.timestamp_unix_ms,
                        serde_json::json!({"turn": turn}),
                        false,
                    );
                    in_turn = true;
                    step = 1;
                    emit(
                        &mut events,
                        &mut seq,
                        "step/start",
                        node.timestamp_unix_ms,
                        serde_json::json!({"turn": turn, "step": step}),
                        false,
                    );
                    in_step = true;
                    emit(
                        &mut events,
                        &mut seq,
                        "user/message",
                        node.timestamp_unix_ms,
                        serde_json::json!({
                            "content": blocks_to_dsh(&node.content, &mut losses, &node.node_id),
                            "source": {"kind": "user"},
                            "role": "user",
                            "id": uuid::Uuid::now_v7().to_string(),
                        }),
                        true,
                    );
                }
                Kind::AssistantMessage if node.actor_role == "system" => {
                    emit(
                        &mut events,
                        &mut seq,
                        "system/message",
                        node.timestamp_unix_ms,
                        serde_json::json!({
                            "turn": turn, "step": step,
                            "message": {"role": "system", "content": blocks_to_dsh(&node.content, &mut losses, &node.node_id)},
                        }),
                        true,
                    );
                }
                Kind::AssistantMessage => {
                    if !in_turn {
                        turn += 1;
                        emit(
                            &mut events,
                            &mut seq,
                            "turn/start",
                            node.timestamp_unix_ms,
                            serde_json::json!({"turn": turn}),
                            false,
                        );
                        in_turn = true;
                    }
                    if !in_step {
                        step += 1;
                        emit(
                            &mut events,
                            &mut seq,
                            "step/start",
                            node.timestamp_unix_ms,
                            serde_json::json!({"turn": turn, "step": step}),
                            false,
                        );
                        in_step = true;
                    }
                    let blocks = blocks_to_dsh(&node.content, &mut losses, &node.node_id);
                    emit(
                        &mut events,
                        &mut seq,
                        "assistant/message",
                        node.timestamp_unix_ms,
                        serde_json::json!({
                            "turn": turn, "step": step,
                            "message": {
                                "role": "assistant",
                                "content": blocks,
                                "provider": node.actor_provider.clone().unwrap_or_else(|| "deepseek".into()),
                                "model": node.actor_model.clone().unwrap_or_else(|| "deepseek-flash".into()),
                            },
                        }),
                        true,
                    );
                    // tool/call espejo exacto de cada tool-call anunciado (relación v4 obligatoria)
                    for c in &node.content {
                        if c.block_type == "tool_call" {
                            emit(
                                &mut events,
                                &mut seq,
                                "tool/call",
                                node.timestamp_unix_ms,
                                serde_json::json!({
                                    "turn": turn, "step": step,
                                    "callId": c.call_id.clone().unwrap_or_default(),
                                    "name": c.tool.clone().unwrap_or_default(),
                                    "arguments": arguments_string(c),
                                }),
                                false,
                            );
                        }
                    }
                }
                Kind::ToolResult => {
                    if !in_turn || !in_step {
                        losses.add(
                            Some(node.node_id.clone()),
                            "tool_result",
                            "resultado sin turno/step abierto en destino, counted",
                        );
                        continue;
                    }
                    emit(
                        &mut events,
                        &mut seq,
                        "tool/result",
                        node.timestamp_unix_ms,
                        serde_json::json!({
                            "turn": turn, "step": step,
                            "message": {
                                "role": "tool",
                                "source": {"kind": "tool", "callId": node.content.first().and_then(|c| c.call_id.clone()).unwrap_or_default()},
                                "toolCallId": node.content.first().and_then(|c| c.call_id.clone()).unwrap_or_default(),
                                "content": blocks_to_dsh(&node.content, &mut losses, &node.node_id),
                            },
                        }),
                        true,
                    );
                }
                Kind::ToolCall | Kind::Reasoning => {
                    losses.add(
                        Some(node.node_id.clone()),
                        "kind",
                        "kind se pliega en assistant/message DSH, counted",
                    );
                }
            }
        }
        if in_step {
            emit(
                &mut events,
                &mut seq,
                "step/end",
                created,
                serde_json::json!({"turn": turn, "step": step}),
                false,
            );
        }
        if in_turn {
            emit(
                &mut events,
                &mut seq,
                "turn/end",
                created,
                serde_json::json!({"turn": turn}),
                false,
            );
        }
        emit(
            &mut events,
            &mut seq,
            "session/end-seed",
            created,
            serde_json::json!({}),
            false,
        );

        let body = events
            .iter()
            .map(|e| e.to_string())
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let dest = out
            .join(project_key(&cwd))
            .join(&session_id)
            .join("session.v4.jsonl.zstd");
        zstd_compress_to(&dest, body.as_bytes())?;
        Ok(losses)
    }
}

fn arguments_string(c: &ContentBlock) -> String {
    match &c.arguments {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
        None => "{}".to_string(),
    }
}

fn blocks_from_message(msg: &serde_json::Value) -> Vec<ContentBlock> {
    let mut out = Vec::new();
    let content = match msg.get("content") {
        Some(serde_json::Value::Array(a)) => a.clone(),
        Some(serde_json::Value::String(s)) => {
            return vec![ContentBlock {
                block_type: "text".into(),
                text: Some(s.clone()),
                call_id: None,
                tool: None,
                arguments: None,
                is_error: false,
            }];
        }
        _ => return out,
    };
    for b in &content {
        let ty = b.get("type").and_then(|t| t.as_str()).unwrap_or("");
        match ty {
            "text" => out.push(ContentBlock {
                block_type: "text".into(),
                text: b.get("text").and_then(|t| t.as_str()).map(str::to_string),
                call_id: None,
                tool: None,
                arguments: None,
                is_error: false,
            }),
            "tool-call" | "tool_call" | "tool_use" => {
                let args_raw = b.get("arguments").cloned().unwrap_or(serde_json::json!({}));
                let args = match &args_raw {
                    serde_json::Value::String(s) => {
                        serde_json::from_str(s).unwrap_or(args_raw.clone())
                    }
                    other => other.clone(),
                };
                out.push(ContentBlock {
                    block_type: "tool_call".into(),
                    text: None,
                    call_id: b.get("id").and_then(|t| t.as_str()).map(str::to_string),
                    tool: b.get("name").and_then(|t| t.as_str()).map(str::to_string),
                    arguments: Some(args),
                    is_error: false,
                });
            }
            "reasoning" | "thinking" => {
                let t = b.get("text").and_then(|t| t.as_str()).unwrap_or("");
                if t == "[redacted thinking]" {
                    out.push(ContentBlock {
                        block_type: "thinking".into(),
                        text: Some("[redacted thinking]".into()),
                        call_id: None,
                        tool: None,
                        arguments: None,
                        is_error: false,
                    });
                } else {
                    // se conserva como bloque thinking para que el caller lo cuente y lo descarte
                    out.push(ContentBlock {
                        block_type: "thinking".into(),
                        text: Some(t.to_string()),
                        call_id: None,
                        tool: None,
                        arguments: None,
                        is_error: false,
                    });
                }
            }
            _ => out.push(ContentBlock {
                block_type: ty.to_string(),
                text: b.get("text").and_then(|t| t.as_str()).map(str::to_string),
                call_id: b.get("id").and_then(|t| t.as_str()).map(str::to_string),
                tool: b.get("name").and_then(|t| t.as_str()).map(str::to_string),
                arguments: b.get("arguments").cloned(),
                is_error: false,
            }),
        }
    }
    out
}

fn blocks_to_dsh(
    content: &[ContentBlock],
    losses: &mut LossAccounting,
    node_id: &str,
) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    for c in content {
        match c.block_type.as_str() {
            "text" => out.push(
                serde_json::json!({"type": "text", "text": c.text.clone().unwrap_or_default()}),
            ),
            "tool_call" => out.push(serde_json::json!({
                "type": "tool-call",
                "id": c.call_id.clone().unwrap_or_default(),
                "name": c.tool.clone().unwrap_or_default(),
                "arguments": arguments_string(c),
            })),
            "thinking" => {
                losses.add(
                    Some(node_id.to_string()),
                    "thinking_block",
                    "provider_state: thinking no cruza a DSH, counted",
                );
            }
            other => {
                losses.add(
                    Some(node_id.to_string()),
                    other,
                    "bloque no encodable a DSH, counted",
                );
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn push(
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
