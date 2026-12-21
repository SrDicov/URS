//! Adaptador ZCode (SQLite RO: `session`/`message`/`part`, `data` JSON).
//!
//! Verificado contra `zcode-app-cli` 0.18.4 real (`~/.zcode` con
//! `ZCODE_SESSION_DB_PATH`). ZCode comparte forma con Kilo/OpenCode:
//! `message.data` trae `role` y `part.data` trae `type`/`state`.
//! Reutiliza el lector/escritor Kilo con `SqliteVariant::ZCode`.

use crate::sqlite_family::SqliteVariant;
use crate::{Adapter, CanonicalGraph, LossAccounting, UrsError};
use std::path::Path;

pub struct ZCodeAdapter;

impl ZCodeAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ZCodeAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl Adapter for ZCodeAdapter {
    fn harness_id(&self) -> &'static str {
        "zcode"
    }

    fn decode(&self, source: &Path) -> Result<(CanonicalGraph, LossAccounting), UrsError> {
        crate::kilo::decode_db(source, SqliteVariant::ZCode)
    }

    fn encode(&self, graph: &CanonicalGraph, out: &Path) -> Result<LossAccounting, UrsError> {
        crate::kilo::encode_db(graph, out, "zcode.db")
    }
}
