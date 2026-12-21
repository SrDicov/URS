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

fn zstd_compress_chunk(data: &[u8]) -> Result<Vec<u8>, UrsError> {
    let mut child = Command::new(zstd_bin())
        .args(["-q", "-c"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| io_err(Path::new("zstd"), e))?;
    let mut stdin = child.stdin.take().ok_or(UrsError::Schema {
        field: "zstd",
        msg: "stdin no capturado".into(),
    })?;
    let mut stdout = child.stdout.take().ok_or(UrsError::Schema {
        field: "zstd",
        msg: "stdout no capturado".into(),
    })?;
    let owned = data.to_vec();
    let writer = thread::spawn(move || {
        let _ = stdin.write_all(&owned);
    });
    let mut out = Vec::new();
    stdout
        .read_to_end(&mut out)
        .map_err(|e| io_err(Path::new("zstd"), e))?;
    let _ = writer.join();
    let status = child.wait().map_err(|e| io_err(Path::new("zstd"), e))?;
    if !status.success() {
        return Err(UrsError::Schema {
            field: "zstd",
            msg: format!("zstd -c fallo con {}", status.code().unwrap_or(-1)),
        });
    }
    Ok(out)
}

/// DSH exige que el primer frame zstd contenga exactamente la línea header
/// (`session`); el resto del log va en frames posteriores.
fn zstd_compress_frames_to(path: &Path, chunks: &[&[u8]]) -> Result<(), UrsError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
    }
    // ponytail: encode no parsea input externo; el timeout de reloj cubre decode (input no confiable).
    let mut out = Vec::new();
    for chunk in chunks {
        out.extend_from_slice(&zstd_compress_chunk(chunk)?);
    }
    std::fs::write(path, out).map_err(|e| io_err(path, e))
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
        let mut header_cwd: Option<String> = None;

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
                header_cwd = v.get("cwd").and_then(|c| c.as_str()).map(str::to_string);
                if v.get("id").and_then(|x| x.as_str()).is_some() {
                    losses.add(
                        None,
                        "session.id",
                        "id DSH se regenera al codificar, counted",
                    );
                }
                losses.add(
                    None,
                    "session.createdAt",
                    "createdAt DSH se reconstruye del primer nodo, counted",
                );
                if v.get("isSeeded").and_then(|x| x.as_bool()) != Some(false) {
                    losses.add(
                        None,
                        "session.isSeeded",
                        "isSeeded DSH no portable, counted",
                    );
                }
                if v.get("delegationDepth")
                    .and_then(|x| x.as_i64())
                    .unwrap_or(0)
                    != 0
                {
                    losses.add(
                        None,
                        "session.delegationDepth",
                        "delegationDepth DSH no portable, counted",
                    );
                }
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
                    let payload = if role == "user" {
                        data.clone()
                    } else {
                        data.get("message")
                            .cloned()
                            .unwrap_or(serde_json::json!({}))
                    };
                    let content = blocks_from_message(&payload);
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
        if let (Some(first), Some(cwd)) = (graph.nodes.first_mut(), header_cwd) {
            first.extensions["cwd"] = serde_json::Value::String(cwd);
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
            "createdAt": created, "cwd": cwd, "isSeeded": false, "delegationDepth": 0,
        }));
        let mut seq: i64 = 0;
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

        let first_is_system = graph
            .nodes
            .first()
            .is_some_and(|n| n.kind == Kind::AssistantMessage && n.actor_role == "system");

        let mut turn: i64 = 1;
        let step: i64 = 1;

        // v4: todo system/message exige turn/step positivos y ser el primer surface.
        emit(
            &mut events,
            &mut seq,
            "turn/start",
            created,
            serde_json::json!({"turn": turn}),
            false,
        );
        emit(
            &mut events,
            &mut seq,
            "step/start",
            created,
            serde_json::json!({"turn": turn, "step": step}),
            false,
        );
        if !first_is_system {
            emit(
                &mut events,
                &mut seq,
                "system/message",
                created,
                serde_json::json!({
                    "turn": turn, "step": step,
                    "message": {
                        "role": "system",
                        "content": [{"type": "text", "text": "You are a coding assistant."}],
                        "source": {"kind": "system-prompt"},
                        "id": uuid::Uuid::now_v7().to_string(),
                    },
                }),
                true,
            );
        }

        for node in &graph.nodes {
            match node.kind {
                Kind::UserMessage => {
                    emit(
                        &mut events,
                        &mut seq,
                        "step/end",
                        node.timestamp_unix_ms,
                        serde_json::json!({"turn": turn, "step": step}),
                        false,
                    );
                    emit(
                        &mut events,
                        &mut seq,
                        "turn/end",
                        node.timestamp_unix_ms,
                        serde_json::json!({"turn": turn}),
                        false,
                    );
                    turn += 1;
                    emit(
                        &mut events,
                        &mut seq,
                        "turn/start",
                        node.timestamp_unix_ms,
                        serde_json::json!({"turn": turn}),
                        false,
                    );
                    emit(
                        &mut events,
                        &mut seq,
                        "step/start",
                        node.timestamp_unix_ms,
                        serde_json::json!({"turn": turn, "step": step}),
                        false,
                    );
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
                            "message": {
                                "role": "system",
                                "content": blocks_to_dsh(&node.content, &mut losses, &node.node_id),
                                "source": {"kind": "system-prompt"},
                                "id": uuid::Uuid::now_v7().to_string(),
                            },
                        }),
                        true,
                    );
                }
                Kind::AssistantMessage => {
                    let blocks = blocks_to_dsh(&node.content, &mut losses, &node.node_id);
                    let provider = node
                        .actor_provider
                        .clone()
                        .unwrap_or_else(|| "deepseek".into());
                    let model = node
                        .actor_model
                        .clone()
                        .unwrap_or_else(|| "deepseek-flash".into());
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
                                "source": {"kind": "model", "provider": provider, "model": model},
                                "id": uuid::Uuid::now_v7().to_string(),
                            },
                            "stream": [],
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
                    let call_id = node
                        .content
                        .first()
                        .and_then(|c| c.call_id.clone())
                        .unwrap_or_default();
                    let is_err = node.content.iter().any(|c| c.is_error);
                    emit(
                        &mut events,
                        &mut seq,
                        "tool/result",
                        node.timestamp_unix_ms,
                        serde_json::json!({
                            "turn": turn, "step": step,
                            "message": {
                                "id": uuid::Uuid::now_v7().to_string(),
                                "role": "tool",
                                "source": {"kind": "tool", "callId": call_id},
                                "toolCallId": call_id,
                                "isError": is_err,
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
        emit(
            &mut events,
            &mut seq,
            "step/end",
            created,
            serde_json::json!({"turn": turn, "step": step}),
            false,
        );
        emit(
            &mut events,
            &mut seq,
            "turn/end",
            created,
            serde_json::json!({"turn": turn}),
            false,
        );
        emit(
            &mut events,
            &mut seq,
            "session/end-seed",
            created,
            serde_json::json!({}),
            false,
        );

        let header_frame = events.first().map(|e| format!("{e}\n")).unwrap_or_default();
        let body = events
            .iter()
            .skip(1)
            .map(|e| e.to_string())
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let key = project_key(&cwd);
        let rel = format!("{key}/{session_id}/session.v4.jsonl.zstd");
        let dest = out.join(&rel);
        zstd_compress_frames_to(&dest, &[header_frame.as_bytes(), body.as_bytes()])?;
        let ws_id = workspace_id_for(&cwd);
        let title = cwd
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .filter(|t| !t.is_empty())
            .unwrap_or("workspace");
        let created_iso = iso8601_ms(created);
        let ws = serde_json::json!({
            "unit": {"name": "workspace", "version": 2},
            "global": {
                "initialized": true,
                "workspaceIds": [&ws_id],
                "archivedSessionIds": [],
                "pinnedSessionIds": [],
                "defaultWorkspaceId": ws_id,
            },
            "tables": {
                "workspaces": {
                    ws_id: {
                        "path": cwd,
                        "title": title,
                        "sessionIds": [session_id],
                        "createdAt": created_iso,
                        "updatedAt": created_iso,
                    },
                },
            },
        });
        write_workspace_atomic(&out.join("workspace.json"), &ws)?;
        Ok(losses)
    }
}

/// UUID estable (formato v4) derivado de `sha256("urs-workspace-v1:" || cwd)`.
fn workspace_id_for(cwd: &str) -> String {
    let mut buf = b"urs-workspace-v1:".to_vec();
    buf.extend_from_slice(cwd.as_bytes());
    let h = crate::secrets::sha256(&buf);
    let mut b = [0u8; 16];
    b.copy_from_slice(&h[..16]);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0],
        b[1],
        b[2],
        b[3],
        b[4],
        b[5],
        b[6],
        b[7],
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15]
    )
}

/// Ms Unix -> ISO-8601 UTC (`2026-12-01T01:16:31.589Z`), sin dependencias.
fn iso8601_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}.{millis:03}Z")
}

fn write_workspace_atomic(path: &Path, ws: &serde_json::Value) -> Result<(), UrsError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
    }
    let tmp = path.with_extension("json.tmp");
    let body = serde_json::to_string_pretty(ws).map_err(|e| UrsError::Schema {
        field: "workspace.json",
        msg: e.to_string(),
    })?;
    std::fs::write(&tmp, body).map_err(|e| io_err(&tmp, e))?;
    std::fs::rename(&tmp, path).map_err(|e| io_err(path, e))?;
    Ok(())
}

fn arg_str(v: Option<&serde_json::Value>) -> String {
    match v {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

/// Valida el contrato DSH v4 sobre JSONL ya descomprimido:
/// header `session` v4, `seq` contiguo desde 0, `surfaceOp:"append"` en eventos
/// de superficie, `tool/call` emparejado con el `tool-call` anunciado, y
/// `session/end-seed` como último evento.
pub fn validate_v4(text: &str) -> Result<(), UrsError> {
    const SURFACE: [&str; 5] = [
        "system/message",
        "user/message",
        "developer/message",
        "assistant/message",
        "tool/result",
    ];
    let mut saw_header = false;
    let mut expected_seq: i64 = 0;
    let mut last_type = String::new();
    let mut announced: Vec<(String, String, String)> = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let v: serde_json::Value = serde_json::from_str(line).map_err(|e| UrsError::Parse {
            line: idx + 1,
            msg: e.to_string(),
        })?;
        let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        if !saw_header {
            if ty != "session" {
                return Err(UrsError::Validation {
                    msg: format!(
                        "linea {}: primera linea debe ser session, got {ty}",
                        idx + 1
                    ),
                });
            }
            let ver = v.get("version").and_then(|x| x.as_i64()).unwrap_or(-1);
            if ver != 4 {
                return Err(UrsError::Validation {
                    msg: format!("session version {ver}, se exige 4"),
                });
            }
            saw_header = true;
            last_type = ty.to_string();
            continue;
        }
        let seq = v
            .get("seq")
            .and_then(|s| s.as_i64())
            .ok_or_else(|| UrsError::Validation {
                msg: format!("linea {}: evento {ty} sin seq", idx + 1),
            })?;
        if seq != expected_seq {
            return Err(UrsError::Validation {
                msg: format!(
                    "seq no contiguo en linea {}: {seq} != {expected_seq}",
                    idx + 1
                ),
            });
        }
        expected_seq += 1;
        if SURFACE.contains(&ty) && v.get("surfaceOp").and_then(|x| x.as_str()) != Some("append") {
            return Err(UrsError::Validation {
                msg: format!("linea {}: {ty} exige surfaceOp=append", idx + 1),
            });
        }
        if ty == "assistant/message"
            && let Some(blocks) = v
                .pointer("/data/message/content")
                .and_then(|c| c.as_array())
        {
            {
                for b in blocks {
                    let bt = b.get("type").and_then(|x| x.as_str()).unwrap_or("");
                    if matches!(bt, "tool-call" | "tool_call" | "tool_use") {
                        announced.push((
                            b.get("id")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            b.get("name")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            arg_str(b.get("arguments")),
                        ));
                    }
                }
            }
        }
        if ty == "tool/call" {
            let d = v.get("data").cloned().unwrap_or_default();
            let call = (
                d.get("callId")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                d.get("name")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                arg_str(d.get("arguments")),
            );
            let Some(pos) = announced.iter().position(|a| *a == call) else {
                return Err(UrsError::Validation {
                    msg: format!("tool/call sin tool-call anunciado: {}", call.0),
                });
            };
            announced.remove(pos);
        }
        last_type = ty.to_string();
    }
    if !saw_header {
        return Err(UrsError::Validation {
            msg: "vacio: falta header session".into(),
        });
    }
    if !announced.is_empty() {
        return Err(UrsError::Validation {
            msg: format!("{} tool-call anunciados sin tool/call", announced.len()),
        });
    }
    if last_type != "session/end-seed" {
        return Err(UrsError::Validation {
            msg: format!("ultimo evento {last_type}, se exige session/end-seed"),
        });
    }
    Ok(())
}

/// Igual que `validate_v4` pero leyendo `.zstd` o `.jsonl` de disco.
pub fn validate_v4_file(path: &Path) -> Result<(), UrsError> {
    let raw = if path.extension().is_some_and(|e| e == "zstd") {
        zstd_decompress(path)?
    } else {
        std::fs::read(path).map_err(|e| io_err(path, e))?
    };
    validate_v4(&String::from_utf8_lossy(&raw))
}

/// Instala en `dsh_home` (p. ej. `~/.dsh`) la sesión generada en `staging_out`.
/// Exige `yes=true`; sin él no toca disco. Layout real DSH:
/// `sessions/<project_key>/<session_id>/session.v4.jsonl.zstd` y
/// `storages/workspace.json` (unidad `workspace` v2) escritos atómicamente.
pub fn install_session(staging_out: &Path, dsh_home: &Path, yes: bool) -> Result<(), UrsError> {
    if !yes {
        return Err(UrsError::Validation {
            msg: "install requiere --yes".into(),
        });
    }
    let ws_src = staging_out.join("workspace.json");
    let ws_text = std::fs::read_to_string(&ws_src).map_err(|e| io_err(&ws_src, e))?;
    let ws: serde_json::Value = serde_json::from_str(&ws_text).map_err(|e| UrsError::Parse {
        line: 1,
        msg: e.to_string(),
    })?;
    let src_workspaces = ws
        .pointer("/tables/workspaces")
        .and_then(|w| w.as_object())
        .ok_or_else(|| UrsError::Schema {
            field: "workspace.json",
            msg: "falta tables.workspaces".into(),
        })?;
    let dst_ws = dsh_home.join("storages").join("workspace.json");
    let mut merged = if dst_ws.exists() {
        std::fs::read_to_string(&dst_ws)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .filter(|v| v.pointer("/tables/workspaces").is_some())
            .unwrap_or_else(empty_workspace_unit)
    } else {
        empty_workspace_unit()
    };
    let mut copied = 0usize;
    for (ws_id, wsrc) in src_workspaces {
        let path = wsrc
            .get("path")
            .and_then(|p| p.as_str())
            .ok_or_else(|| UrsError::Schema {
                field: "workspace.json",
                msg: format!("workspace {ws_id} sin path"),
            })?;
        let sids = wsrc
            .get("sessionIds")
            .and_then(|s| s.as_array())
            .cloned()
            .unwrap_or_default();
        let key = project_key(path);
        for sid_v in &sids {
            let Some(sid) = sid_v.as_str() else {
                continue;
            };
            let rel = format!("{key}/{sid}/session.v4.jsonl.zstd");
            let src = staging_out.join(&rel);
            validate_v4_file(&src)?;
            let dst = dsh_home.join("sessions").join(&rel);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
            }
            let bytes = std::fs::read(&src).map_err(|e| io_err(&src, e))?;
            std::fs::write(&dst, bytes).map_err(|e| io_err(&dst, e))?;
            copied += 1;
        }
        let dst_entry = merged
            .pointer_mut("/tables/workspaces")
            .and_then(|w| w.as_object_mut())
            .ok_or_else(|| UrsError::Schema {
                field: "workspace.json",
                msg: "tables.workspaces no es objeto".into(),
            })?;
        let existing = dst_entry
            .iter()
            .find(|(_id, v)| v.get("path").and_then(|p| p.as_str()) == Some(path))
            .map(|(id, _)| id.clone());
        if let Some(id) = existing {
            let entry = dst_entry.get_mut(&id).ok_or_else(|| UrsError::Schema {
                field: "workspace.json",
                msg: "entrada workspace desaparecio".into(),
            })?;
            let mut ids = entry
                .get("sessionIds")
                .and_then(|s| s.as_array())
                .cloned()
                .unwrap_or_default();
            for sid in &sids {
                if !ids.contains(sid) {
                    ids.push(sid.clone());
                }
            }
            entry["sessionIds"] = serde_json::Value::Array(ids);
            if let Some(u) = wsrc.get("updatedAt") {
                entry["updatedAt"] = u.clone();
            }
            if let Some(g) = merged
                .pointer_mut("/global/workspaceIds")
                .and_then(|w| w.as_array_mut())
                && !g.contains(&serde_json::Value::String(id.clone()))
            {
                g.push(serde_json::Value::String(id));
            }
        } else {
            dst_entry.insert(ws_id.clone(), wsrc.clone());
            if let Some(g) = merged
                .pointer_mut("/global/workspaceIds")
                .and_then(|w| w.as_array_mut())
                && !g.contains(&serde_json::Value::String(ws_id.clone()))
            {
                g.push(serde_json::Value::String(ws_id.clone()));
            }
            if merged
                .pointer("/global/defaultWorkspaceId")
                .is_none_or(|d| d.is_null())
                && let Some(g) = merged.pointer_mut("/global")
                && let Some(obj) = g.as_object_mut()
            {
                obj.insert(
                    "defaultWorkspaceId".into(),
                    serde_json::Value::String(ws_id.clone()),
                );
            }
        }
    }
    if copied == 0 {
        return Err(UrsError::Schema {
            field: "workspace.json",
            msg: "sin sesiones a instalar".into(),
        });
    }
    if let Some(g) = merged
        .pointer_mut("/global")
        .and_then(|g| g.as_object_mut())
    {
        g.insert("initialized".into(), serde_json::Value::Bool(true));
    }
    write_workspace_atomic(&dst_ws, &merged)?;
    Ok(())
}

fn empty_workspace_unit() -> serde_json::Value {
    serde_json::json!({
        "unit": {"name": "workspace", "version": 2},
        "global": {
            "initialized": true,
            "workspaceIds": [],
            "archivedSessionIds": [],
            "pinnedSessionIds": [],
        },
        "tables": {"workspaces": {}},
    })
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
