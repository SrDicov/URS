//! Adaptador MiMo Code (SQLite RO: `session`/`message`/`part`, `data` JSON).
//!
//! Verificado contra `@mimo-ai/cli` 0.1.18 real (`~/.local/share/mimocode/mimocode.db`).
//! MiMo es un fork de OpenCode: `message`/`part` traen `data` JSON igual que Kilo;
//! `session` añade columnas (`agent_id` default, triggers de título) pero las
//! columnas usadas por decode/encode coinciden. Reutiliza el lector/escritor
//! Kilo con `SqliteVariant::MiMo` (tabla `session`).

use crate::sqlite_family::SqliteVariant;
use crate::{Adapter, CanonicalGraph, LossAccounting, UrsError};
use std::path::Path;

pub struct MiMoAdapter;

impl MiMoAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for MiMoAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl Adapter for MiMoAdapter {
    fn harness_id(&self) -> &'static str {
        "mimo"
    }

    fn decode(&self, source: &Path) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
        crate::kilo::decode_db(source, SqliteVariant::MiMo)
    }

    fn encode(&self, graph: &CanonicalGraph, out: &Path) -> Result<LossAccounting, UrsError> {
        crate::kilo::encode_db(graph, out, "mimo.db")
    }
}
