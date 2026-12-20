# GATES

## Fase 0 — Discovery y esqueleto (2026-12-20)

- Evidencia: `ENV.md` creado tras ejecutar versiones, censo de corpus y esquema DB.
- `cargo build` y `cargo test` corren tras crear workspace.
- Decisión: **verde con salvedad**. Claude Code bloqueado (sin binario ni sesiones). OpenCode local = v2, no v1 del prompt.

## Fase 1 — Núcleo + Pi (2026-12-20, parcial)

Invariante: cero regresiones (repo nuevo), cero pérdida silenciosa, fuente nunca mutada.

- Baseline: repo nuevo, sin suite previa. Métricas base = conteos del corpus Pi real: 41 líneas fuente, 34 nodos URS, 14 pérdidas contabilizadas (4 meta-entradas + 10 thinking).
- Proof bar ejecutado:
  - `cargo clippy --workspace --all-targets -- -D warnings` → limpio.
  - `cargo test --workspace` → 4 pass (validate + 3 integración), 0 fail.
  - `roundtrip_pi` → decode→encode→decode, `assert_semantic_eq` verde (kind/role/textos/call_id/tool).
  - `no_silent_loss_thinking_counted` → 10 thinking = 10 asientos.
  - `encode_never_writes_source` → mtime de fuente intacto.
  - CLI: `decode` → `nodes=34 losses=14`; `encode --dry-run` → staging, 35 líneas (header+34).
- Decisión: **parcial**. Falta: adaptador Claude Code (sin corpus), OpenCode (DB es v2), `cross_harness_loss_is_explicit` y `dry_run_no_mutation` con strace. Ver `docs/STATUS.md`.
