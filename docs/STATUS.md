# STATUS — MVP Fase 0/1 COMPLETO (2026-12-20, RONDA 10)

## Estado: gate Fase 1 VERDE (10/10 criterios)

- `ENV.md`: inventario verificado (skills, MCPs, subagentes, bins, sistema).
- `SPEC.md`: congelado — 5 `Kind`, `CanonicalNode`, `LossAccounting`, `trait Adapter`.
- `cargo build --workspace`: 0 warnings.
- `cargo test --workspace`: **27 pass / 0 fail** (25 audit + `roundtrip_kilo` + `roundtrip_fx`).
- zstd con timeout de reloj real (kill al expirar) y tope 512 MiB, ambos con test aislado.
- Auditoría adversarial (`AUDIT.md`): fuzz 50k iter (10k/adaptador) 0 panic;
  cargo-fuzz ASan 10k runs 0 crash; CVE SQLite cerrado; panic UTF-8 en `parse_iso_ms` corregido;
  unwrap/expect en `src` = 0. Evidencia en `audit_baseline.txt` y `docs/GATES.md`.
- Tests de gate: `roundtrip_claude_code`, `roundtrip_pi`, `roundtrip_opencode`,
  `cross_harness_loss_is_explicit`, `no_silent_loss`, `dry_run_no_mutation`.
- CLI: `decode`, `encode --dry-run|--yes`, `inspect`, `--help` funcionales.
- Sin `unwrap()` en parseo de datos externos (`crates/urs-core/src`, `urs-cli/src`).
- `git status` limpio; commit por hito.

## Corpus (3 reales/harness)

| Harness | Reales | Origen |
|---|---|---|
| Pi 1.10.0 | **3 ✓** | 1 original + 2 generadas con `pi -p` |
| Claude Code 2.1.353 | **3 ✓** | binario real vía prefix temporal + stub local (upstream 429; ver GATES ronda 6); con `tool_use`/`tool_result` |
| OpenCode v2 | **3 ✓** | exportadas RO de la DB viva |
| Kilo | **1 ✓** | sesión real extraída RO de `~/.local/share/kilo/kilo.db` |
| fx | **1 ✓** | sesión real de `~/.fx/sessions/v2/<id>/log.jsonl` |

**UNVERIFIED (sin corpus real en el host)**: ZCode, MiMo, Hermes. No se
implementan hasta tener al menos 1 sesión real; no se marcan verdes.

La fixture `claude_code/synthetic-1.jsonl` se conserva para fijar tipos.

## Fuera de alcance (diferido)

Bóveda de Fidelidad Nativa, `provider_state.jsonl`, `parent_urs_sha256`,
plugins WIT/JSON-RPC, servidor MCP, tokenización de secretos, y resto de
harnesses (ZCode, MiMo, Hermes, Antigravity nativo, DSH install).
Lista completa en `docs/FUTURE.md`.

Nota: Antigravity y DeepSeek Harness ya tienen adaptadores de decode + encode
en staging (Fase 3 parcial, ver GATES ronda 9); su *install* nativo sigue
pendiente (Protobuf/`workspace.json`).

## Decisiones tomadas (no reabrir sin pedido)

- OpenCode implementado contra **v2** (`session_v2`/`session_message`/`session_part`),
  el formato vivo verificado (420 sesiones), no contra v1 del prompt.
- `content[]` vacío en assistant OpenCode v2: verdad en `session_part`; el
  adaptador fusiona part `tool` → bloque `tool_call`.

## Próxima acción

Ninguna requerida para Fase 1. Fase 2+ solo con pedido explícito.
