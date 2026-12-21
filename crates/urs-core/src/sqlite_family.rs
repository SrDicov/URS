//! Núcleo compartido de la familia SQLite (OpenCode v2, Kilo, MiMo, ZCode).
//!
//! Las tablas y columnas difieren por variante (`session_v2/session_message/session_part`
//! vs `session/message/part`), así que solo se comparte lo común: apertura read-only,
//! `busy_timeout` y selección de la última sesión. Cada adaptador aporta su SQL.

use crate::UrsError;
use rusqlite::{Connection, OpenFlags};
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Copy)]
pub enum SqliteVariant {
    OpenCodeV2,
    Kilo,
    MiMo,
    ZCode,
}

impl SqliteVariant {
    fn session_table(self) -> &'static str {
        match self {
            Self::OpenCodeV2 => "session_v2",
            Self::Kilo | Self::MiMo | Self::ZCode => "session",
        }
    }
}

/// Abre la DB siempre en `mode=ro` con `busy_timeout`. Nunca escribe la sesión viva.
pub fn open_ro(path: &Path) -> Result<Connection, UrsError> {
    let con = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| {
        UrsError::Schema {
            field: "sqlite",
            msg: e.to_string(),
        }
    })?;
    con.busy_timeout(Duration::from_secs(5))
        .map_err(|e| UrsError::Schema {
            field: "busy_timeout",
            msg: e.to_string(),
        })?;
    Ok(con)
}

/// Última sesión por `time_created`. El nombre de tabla sale del enum, nunca del input.
pub fn latest_session(con: &Connection, variant: SqliteVariant) -> Result<String, UrsError> {
    let sql = format!(
        "SELECT id FROM {} ORDER BY time_created DESC LIMIT 1",
        variant.session_table()
    );
    con.query_row(&sql, [], |r| r.get(0))
        .map_err(|e| UrsError::Schema {
            field: "sqlite",
            msg: e.to_string(),
        })
}
