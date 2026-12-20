# STATUS (2026-12-20, RONDA 3)

## Hecho y verificado

- `ENV.md`, `SPEC.md`, `README.md`, workspace `urs-core` + `urs-cli` compilan sin warnings.
- `urs-core`: tipos canónicos, trait `Adapter`, IO JSONL con validación de `seq`/`parent_id`.
- 3 adaptadores, un archivo cada uno: `pi.rs`, `claude_code.rs`, `opencode.rs` (v2 SQLite RO).
- Tests (9 pass / 0 fail): `roundtrip_pi`, `roundtrip_claude_code`, `roundtrip_opencode`,
  `cross_harness_loss_is_explicit`, `no_silent_loss`, `no_silent_loss_thinking_counted`,
  `dry_run_no_mutation`, `encode_never_writes_source`, `validate_ok_and_gaps`.
- CLI: `decode`, `encode --dry-run|--yes`, `inspect`, `--help` funcionales.
- Corpus OpenCode: 3 sesiones reales v2 en `tests/corpus/opencode/*.db`.

## Corpus (criterio 5) — CUMPLIDO

| Harness | Reales | Origen |
|---|---|---|
| Pi 1.10.0 | **3 ✓** | 1 original + 2 generadas con `pi -p` (texto, tool-use) |
| Claude Code 2.1.353 | **3 ✓** en `tests/corpus/claude_code/real/` | binario real `@anthropic-ai/claude-code@2.1.353` vía npm prefix temporal, contra gateway local 18082. Caveat: 429 por cuota free tras escribir transcript; no ejercita tool_use exitoso ni compact — cubierto por fixture sintética SPEC |
| OpenCode v2 | **3 ✓** | exportadas RO de la DB viva |

La fixture sintética `claude_code/synthetic-1.jsonl` se conserva para fijar
`tool_use`/`tool_result`/`thinking`; ya no es el único corpus Claude.

## Decisiones ya tomadas (no reabrir sin pedido)

- OpenCode se implementó contra **v2** (`session_v2`/`session_message`/`session_part`),
  que es el formato vivo verificado (`opencode v2.6.6`, 420 sesiones / 59 132 mensajes),
  no contra v1 del prompt original. Sin corpus v1 en el host, adaptador v1 = teatro.
- `content[]` vacío en mensajes assistant OpenCode v2: la verdad está en `session_part`;
  el adaptador fusiona part `tool` → bloque `tool_call` (ver GATES ronda 2).

## Próxima acción

Gate Fase 1 verde. Siguiente (Fase 2, solo con orden): OpenCode v1 si aparece corpus,
o regenerate Claude con cuota para ejercitar tool_use/compactación reales.
