//! urs-core: grafo canónico URS v1, sin conocimiento de harnesses.
//!
//! Invariante: ningún descarte sin asiento en `LossAccounting`.

pub mod antigravity;
pub mod claude_code;
pub mod codex;
pub mod deepseek;
pub mod fx;
pub mod hermes;
pub mod kilo;
pub mod mimo;
pub mod opencode;
pub mod pi;
pub mod plugin;
pub mod qwen;
pub mod secrets;
pub mod sqlite_family;
pub mod zcode;

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

/// Error tipado del núcleo. Nunca `unwrap()` sobre datos externos.
#[derive(Debug)]
pub enum UrsError {
    Parse {
        line: usize,
        msg: String,
    },
    Validation {
        msg: String,
    },
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Schema {
        field: &'static str,
        msg: String,
    },
}

impl fmt::Display for UrsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse { line, msg } => write!(f, "parse error at line {line}: {msg}"),
            Self::Validation { msg } => write!(f, "validation error: {msg}"),
            Self::Io { path, source } => write!(f, "io error at {}: {source}", path.display()),
            Self::Schema { field, msg } => write!(f, "schema error in {field}: {msg}"),
        }
    }
}

impl std::error::Error for UrsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<std::io::Error> for UrsError {
    fn from(source: std::io::Error) -> Self {
        Self::Io {
            path: PathBuf::from("<stdin>"),
            source,
        }
    }
}

/// Los únicos 5 kinds portables de Fase 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    UserMessage,
    AssistantMessage,
    ToolCall,
    ToolResult,
    Reasoning,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentBlock {
    #[serde(rename = "type")]
    pub block_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<serde_json::Value>,
    #[serde(default)]
    pub is_error: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    pub reasoning_tokens: i64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanonicalNode {
    pub node_id: String,
    pub parent_id: Option<String>,
    pub logical_parent_id: Option<String>,
    pub seq: u64,
    pub timestamp_unix_ms: i64,
    pub kind: Kind,
    pub actor_role: String,
    #[serde(default)]
    pub actor_provider: Option<String>,
    #[serde(default)]
    pub actor_model: Option<String>,
    #[serde(default)]
    pub content: Vec<ContentBlock>,
    #[serde(default)]
    pub usage: Usage,
    #[serde(default)]
    pub stop_reason: Option<String>,
    #[serde(default)]
    pub extensions: serde_json::Value,
}

impl CanonicalNode {
    pub fn new_id_pub() -> String {
        uuid::Uuid::now_v7().to_string()
    }
}

/// Grafo completo en memoria (solo tests/Fase 1).
/// ponytail: Vec en memoria, upgrade = iterador streaming cuando haya sesiones >256MiB en corpus
#[derive(Debug, Clone)]
pub struct CanonicalGraph {
    pub nodes: Vec<CanonicalNode>,
}

impl CanonicalGraph {
    pub fn validate(&self) -> Result<(), UrsError> {
        let mut ids = HashSet::new();
        for (i, n) in self.nodes.iter().enumerate() {
            if n.seq != i as u64 {
                return Err(UrsError::Validation {
                    msg: format!("seq gap at index {i}: got {}, want {i}", n.seq),
                });
            }
            if let Some(p) = &n.parent_id
                && !ids.contains(p)
            {
                return Err(UrsError::Validation {
                    msg: format!("node {} references unknown parent {p}", n.node_id),
                });
            }
            ids.insert(n.node_id.clone());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LossEntry {
    pub node_id: Option<String>,
    pub field: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LossAccounting {
    pub losses: Vec<LossEntry>,
}

impl LossAccounting {
    pub fn add(&mut self, node_id: Option<String>, field: &str, reason: &str) {
        self.losses.push(LossEntry {
            node_id,
            field: field.to_string(),
            reason: reason.to_string(),
        });
    }
}

/// Contrato hub-and-spoke. `encode` escribe solo dentro de `out` (staging).
pub trait Adapter {
    fn harness_id(&self) -> &'static str;
    /// Lee `source` sin mutarlo. Nunca `unwrap()` sobre datos externos.
    fn decode(&self, source: &Path) -> Result<(CanonicalGraph, LossAccounting), UrsError>;
    /// Escribe el artefacto nativo solo dentro de `out`.
    fn encode(&self, graph: &CanonicalGraph, out: &Path) -> Result<LossAccounting, UrsError>;
}

/// Lee el grafo JSONL validando `seq` contiguo y `parent_id` existente.
pub fn read_graph(path: &Path) -> Result<CanonicalGraph, UrsError> {
    use std::io::BufRead;
    let file = std::fs::File::open(path).map_err(|source| UrsError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let mut reader = std::io::BufReader::new(file);
    let mut nodes = Vec::new();
    let mut line = String::new();
    let mut lineno = 0usize;
    loop {
        line.clear();
        let n = reader.read_line(&mut line).map_err(|source| UrsError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        if n == 0 {
            break;
        }
        lineno += 1;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let node: CanonicalNode = serde_json::from_str(trimmed).map_err(|e| UrsError::Parse {
            line: lineno,
            msg: e.to_string(),
        })?;
        nodes.push(node);
    }
    let graph = CanonicalGraph { nodes };
    graph.validate()?;
    Ok(graph)
}

/// Escribe el grafo JSONL (una línea por nodo).
pub fn write_graph(graph: &CanonicalGraph, path: &Path) -> Result<(), UrsError> {
    use std::io::Write;
    graph.validate()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| UrsError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let mut buf = Vec::new();
    for node in &graph.nodes {
        let s = serde_json::to_string(node).map_err(|e| UrsError::Parse {
            line: 0,
            msg: e.to_string(),
        })?;
        buf.extend_from_slice(s.as_bytes());
        buf.push(b'\n');
    }
    let mut f = std::fs::File::create(path).map_err(|source| UrsError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    f.write_all(&buf).map_err(|source| UrsError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(seq: u64, parent: Option<&str>) -> CanonicalNode {
        CanonicalNode {
            node_id: format!("n{seq}"),
            parent_id: parent.map(str::to_string),
            logical_parent_id: None,
            seq,
            timestamp_unix_ms: 0,
            kind: Kind::UserMessage,
            actor_role: "user".into(),
            actor_provider: None,
            actor_model: None,
            content: vec![],
            usage: Usage::default(),
            stop_reason: None,
            extensions: serde_json::json!({}),
        }
    }

    #[test]
    fn validate_ok_and_gaps() {
        let g = CanonicalGraph {
            nodes: vec![node(0, None), node(1, Some("n0"))],
        };
        assert!(g.validate().is_ok());
        let bad = CanonicalGraph {
            nodes: vec![node(0, None), node(9, Some("n0"))],
        };
        assert!(bad.validate().is_err());
        let orphan = CanonicalGraph {
            nodes: vec![node(0, Some("ghost"))],
        };
        assert!(desfase_err(&orphan));
    }

    fn desfase_err(g: &CanonicalGraph) -> bool {
        g.validate().is_err()
    }
}
