//! Host de plugins externos por JSON-RPC/stdio (sin red, sin dependencias).
//!
//! Un plugin es un proceso que habla el contrato URS:
//! - `harness_id` -> `{"ok":true,"harness_id":"..."}`
//! - `decode <source>` -> `{"ok":true,"graph":{"nodes":[...]},"losses":{"losses":[...]}}`
//! - `encode <out>` (recibe `{"nodes":[...]}` por stdin) -> `{"ok":true,"losses":{...}}`
//!
//! WIT/WASM queda diferido (exigiría `wasmtime` como dependencia nueva); este
//! host carga adaptadores externos reales por proceso.
//! ponytail: `harness_id()` estático se filtra con `Box::leak` una vez por instancia.

use crate::{Adapter, CanonicalGraph, CanonicalNode, LossAccounting, UrsError};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    pub harness_id: String,
    pub command: Vec<String>,
}

fn schema(field: &'static str, msg: impl Into<String>) -> UrsError {
    UrsError::Schema {
        field,
        msg: msg.into(),
    }
}

fn parse_reply(stdout: &[u8], field: &'static str) -> Result<serde_json::Value, UrsError> {
    let v: serde_json::Value =
        serde_json::from_slice(stdout).map_err(|e| schema(field, e.to_string()))?;
    if v.get("ok").and_then(|x| x.as_bool()) != Some(true) {
        let msg = v
            .get("error")
            .and_then(|x| x.as_str())
            .unwrap_or("plugin devolvio ok!=true");
        return Err(schema(field, msg));
    }
    Ok(v)
}

pub struct PluginAdapter {
    manifest: PluginManifest,
}

impl PluginAdapter {
    pub fn from_manifest(path: &Path) -> Result<Self, UrsError> {
        let body = std::fs::read_to_string(path).map_err(|e| UrsError::Io {
            path: path.to_path_buf(),
            source: e,
        })?;
        let manifest: PluginManifest =
            serde_json::from_str(&body).map_err(|e| UrsError::Parse {
                line: 1,
                msg: e.to_string(),
            })?;
        if manifest.command.is_empty() || manifest.harness_id.is_empty() {
            return Err(schema("plugin", "manifest requiere harness_id y command"));
        }
        Ok(Self { manifest })
    }

    fn spawn(&self, args: &[&str]) -> Result<std::process::Child, UrsError> {
        let mut cmd = Command::new(&self.manifest.command[0]);
        cmd.args(&self.manifest.command[1..])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        cmd.spawn().map_err(|e| UrsError::Io {
            path: Path::new(&self.manifest.command[0]).to_path_buf(),
            source: e,
        })
    }
}

impl Adapter for PluginAdapter {
    fn harness_id(&self) -> &'static str {
        Box::leak(self.manifest.harness_id.clone().into_boxed_str())
    }

    fn decode(&self, source: &Path) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
        let src = source.to_string_lossy().to_string();
        let out = self
            .spawn(&["decode", &src])?
            .wait_with_output()
            .map_err(|e| schema("plugin", e.to_string()))?;
        let v = parse_reply(&out.stdout, "plugin.decode")?;
        let nodes: Vec<CanonicalNode> = serde_json::from_value(
            v.pointer("/graph/nodes")
                .cloned()
                .unwrap_or_else(|| serde_json::json!([])),
        )
        .map_err(|e| schema("plugin.decode", e.to_string()))?;
        let graph = CanonicalGraph { nodes };
        graph.validate()?;
        let losses: LossAccounting = serde_json::from_value(
            v.get("losses")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({"losses":[]})),
        )
        .map_err(|e| schema("plugin.decode", e.to_string()))?;
        Ok((graph, losses))
    }

    fn encode(&self, graph: &CanonicalGraph, out: &Path) -> Result<LossAccounting, UrsError> {
        graph.validate()?;
        let dest = out.to_string_lossy().to_string();
        let mut child = self.spawn(&["encode", &dest])?;
        let payload = serde_json::json!({"nodes": graph.nodes}).to_string();
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(payload.as_bytes())
                .map_err(|e| schema("plugin.encode", e.to_string()))?;
        }
        let output = child
            .wait_with_output()
            .map_err(|e| schema("plugin.encode", e.to_string()))?;
        let v = parse_reply(&output.stdout, "plugin.encode")?;
        let losses: LossAccounting = serde_json::from_value(
            v.get("losses")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({"losses":[]})),
        )
        .map_err(|e| schema("plugin.encode", e.to_string()))?;
        Ok(losses)
    }
}
