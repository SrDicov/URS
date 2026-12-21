//! Servidor MCP read-only sobre stdio (JSON-RPC 2.0, una línea por mensaje).
//! Solo herramientas de lectura/staging: nunca toca sesiones vivas.

use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use urs_core::antigravity::AntigravityAdapter;
use urs_core::claude_code::ClaudeCodeAdapter;
use urs_core::codex::CodexAdapter;
use urs_core::deepseek::DeepSeekAdapter;
use urs_core::fx::FxAdapter;
use urs_core::hermes::HermesAdapter;
use urs_core::kilo::KiloAdapter;
use urs_core::mimo::MiMoAdapter;
use urs_core::opencode::OpenCodeAdapter;
use urs_core::pi::PiAdapter;
use urs_core::qwen::QwenAdapter;
use urs_core::zcode::ZCodeAdapter;
use urs_core::{Adapter, CanonicalGraph, LossAccounting, UrsError, read_graph, write_graph};

const PROTOCOL_VERSION: &str = "2024-11-05";

const HARNESSES: [(&str, &str); 12] = [
    ("pi", "JSONL de sesión Pi v3 (árbol)"),
    ("claude-code", "JSONL de proyecto Claude Code"),
    ("codex", "rollout JSONL de Codex"),
    ("qwen", "chat JSONL de Qwen Code"),
    ("opencode", "SQLite session_v2 (RO)"),
    ("kilo", "SQLite session/message/part (RO)"),
    ("mimo", "SQLite session/message/part (RO, MiMo Code)"),
    ("zcode", "SQLite session/message/part (RO, ZCode)"),
    ("hermes", "SQLite sessions/messages (RO, Hermes Agent)"),
    ("fx", "log.jsonl de sesión fx"),
    ("antigravity", "transcript.jsonl de Antigravity"),
    ("deepseek", "session.v4.jsonl(.zstd) de DeepSeek"),
];

fn adapter(name: &str) -> Option<Box<dyn Adapter>> {
    Some(match name {
        "pi" => Box::new(PiAdapter::new()),
        "claude-code" => Box::new(ClaudeCodeAdapter::new()),
        "codex" => Box::new(CodexAdapter::new()),
        "qwen" => Box::new(QwenAdapter::new()),
        "opencode" => Box::new(OpenCodeAdapter::new()),
        "kilo" => Box::new(KiloAdapter::new()),
        "mimo" => Box::new(MiMoAdapter::new()),
        "zcode" => Box::new(ZCodeAdapter::new()),
        "hermes" => Box::new(HermesAdapter::new()),
        "fx" => Box::new(FxAdapter::new()),
        "antigravity" => Box::new(AntigravityAdapter::new()),
        "deepseek" => Box::new(DeepSeekAdapter::new()),
        _ => return None,
    })
}

/// Arranca el servidor: lee líneas de stdin hasta EOF, escribe una respuesta por línea.
pub fn serve() -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(resp) = handle_line(&line) {
            writeln!(stdout, "{resp}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

fn handle_line(line: &str) -> Option<String> {
    match serde_json::from_str::<Value>(line) {
        Ok(msg) => {
            let id = msg.get("id").cloned();
            let method = msg.get("method").and_then(Value::as_str);
            // notificación (sin id) o método no soportado: sin respuesta
            let id = id?;
            let Some(method) = method else {
                return Some(reply(
                    &id,
                    Err((-32600, "falta method en la petición".to_string())),
                ));
            };
            Some(reply(&id, dispatch(method, &msg)))
        }
        Err(_) => Some(
            json!({"jsonrpc": "2.0", "id": Value::Null,
            "error": {"code": -32700, "message": "JSON inválido"}})
            .to_string(),
        ),
    }
}

fn reply(id: &Value, result: Result<Value, (i64, String)>) -> String {
    match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}).to_string(),
        Err((code, message)) => {
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
                .to_string()
        }
    }
}

fn dispatch(method: &str, msg: &Value) -> Result<Value, (i64, String)> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "urs", "version": env!("CARGO_PKG_VERSION")},
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tool_defs()})),
        "tools/call" => {
            let params = msg.get("params");
            let name = params
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                .ok_or((-32602, "params.name requerido".to_string()))?;
            let args = params
                .and_then(|p| p.get("arguments"))
                .cloned()
                .unwrap_or_else(|| json!({}));
            let out = match name {
                "list" => Ok(json!({
                    "harnesses": HARNESSES
                        .iter()
                        .map(|(id, desc)| json!({"harness": id, "description": desc}))
                        .collect::<Vec<_>>(),
                })),
                "inspect" => tool_inspect(&args),
                "decode" => tool_decode(&args),
                "encode-staging" => tool_encode_staging(&args),
                _ => Err((-32602, format!("herramienta desconocida: {name}"))),
            };
            let (text, is_error) = match out {
                Ok(v) => (v.to_string(), false),
                Err((_, m)) => (json!({"error": m}).to_string(), true),
            };
            Ok(json!({"content": [{"type": "text", "text": text}], "isError": is_error}))
        }
        _ => Err((-32601, format!("método no soportado: {method}"))),
    }
}

fn tool_defs() -> Vec<Value> {
    let object = |props: Value, required: &[&str]| json!({"type": "object", "properties": props, "required": required});
    vec![
        json!({
            "name": "list",
            "description": "Lista los harnesses soportados por el CLI.",
            "inputSchema": object(json!({}), &[]),
        }),
        json!({
            "name": "inspect",
            "description": "Lee manifest.json y valida graph.jsonl de un bundle .urs.",
            "inputSchema": object(json!({"urs_dir": {"type": "string"}}), &["urs_dir"]),
        }),
        json!({
            "name": "decode",
            "description": "Decodifica una sesión nativa a staging (graph+manifest). No muta la fuente.",
            "inputSchema": object(
                json!({
                    "harness": {"type": "string"},
                    "source": {"type": "string"},
                    "out": {"type": "string"},
                }),
                &["harness", "source", "out"],
            ),
        }),
        json!({
            "name": "encode-staging",
            "description": "Codifica un bundle .urs a formato nativo solo dentro de out (staging).",
            "inputSchema": object(
                json!({
                    "harness": {"type": "string"},
                    "urs_dir": {"type": "string"},
                    "out": {"type": "string"},
                }),
                &["harness", "urs_dir", "out"],
            ),
        }),
    ]
}

fn arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, (i64, String)> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or((-32602, format!("argumento requerido: {key}")))
}

fn adapter_arg(name: &str) -> Result<Box<dyn Adapter>, (i64, String)> {
    adapter(name).ok_or((-32602, format!("harness desconocido: {name}")))
}

fn tool_err(e: UrsError) -> (i64, String) {
    (-32603, e.to_string())
}

fn summary(graph: &CanonicalGraph, losses: &LossAccounting, harness: &str) -> Value {
    json!({
        "harness": harness,
        "node_count": graph.nodes.len(),
        "losses": losses.losses.len(),
        "loss_detail": losses.losses,
    })
}

fn tool_inspect(args: &Value) -> Result<Value, (i64, String)> {
    let dir = PathBuf::from(arg(args, "urs_dir")?);
    let manifest_raw = std::fs::read_to_string(dir.join("manifest.json"))
        .map_err(|e| (-32603, format!("manifest.json: {e}")))?;
    let manifest: Value = serde_json::from_str(&manifest_raw)
        .map_err(|e| (-32603, format!("manifest.json inválido: {e}")))?;
    let graph = read_graph(&dir.join("graph.jsonl")).map_err(tool_err)?;
    let losses = manifest.get("losses").cloned().unwrap_or_else(|| json!([]));
    Ok(json!({
        "node_count": graph.nodes.len(),
        "source_harness": manifest.get("source_harness").cloned().unwrap_or(Value::Null),
        "losses": losses,
    }))
}

fn tool_decode(args: &Value) -> Result<Value, (i64, String)> {
    let harness = arg(args, "harness")?;
    let source = PathBuf::from(arg(args, "source")?);
    let out = staging_dir(args)?;
    let ad = adapter_arg(harness)?;
    let (graph, losses) = ad.decode(&source).map_err(tool_err)?;
    std::fs::create_dir_all(&out)
        .map_err(|e| (-32603, format!("no puedo crear {}: {e}", out.display())))?;
    let manifest = json!({
        "urs_version": "1.0",
        "source_harness": harness,
        "source_session_path": source.display().to_string(),
        "node_count": graph.nodes.len(),
        "losses": losses.losses,
    });
    let manifest_text =
        serde_json::to_string_pretty(&manifest).map_err(|e| (-32603, format!("manifest: {e}")))?;
    std::fs::write(out.join("manifest.json"), manifest_text)
        .map_err(|e| (-32603, format!("manifest.json: {e}")))?;
    write_graph(&graph, &out.join("graph.jsonl")).map_err(tool_err)?;
    Ok(summary(&graph, &losses, harness))
}

fn tool_encode_staging(args: &Value) -> Result<Value, (i64, String)> {
    let harness = arg(args, "harness")?;
    let urs_dir = PathBuf::from(arg(args, "urs_dir")?);
    let out = staging_dir(args)?;
    let graph = read_graph(&urs_dir.join("graph.jsonl")).map_err(tool_err)?;
    let ad = adapter_arg(harness)?;
    let losses = ad.encode(&graph, &out).map_err(tool_err)?;
    Ok(summary(&graph, &losses, harness))
}

/// `out` obligatorio: rechaza rutas vacías y la raíz del filesystem.
fn staging_dir(args: &Value) -> Result<PathBuf, (i64, String)> {
    let raw = arg(args, "out")?;
    let out = Path::new(raw);
    if out.parent().is_none() {
        return Err((-32602, format!("out inválido para staging: {raw}")));
    }
    Ok(out.to_path_buf())
}
