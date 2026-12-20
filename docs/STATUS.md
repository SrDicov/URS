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

## PETICIÓN AL USUARIO — corpus faltante (criterio 5)

El criterio 5 exige mínimo 3 sesiones reales por harness. En este host:

| Harness | Reales disponibles | Falta |
|---|---|---|
| Pi 1.10.0 | **3 ✓** (1 original 253K + 2 generadas con `pi -p` 2026-12-20: texto puro y tool-use `read`; aserción `v.len()==3` en test) | nada |
| Claude Code | 0 (`claude` NOT_INSTALLED en todo el host — búsqueda exhaustiva `/home/user` + `/mnt/disk`, sin `~/.claude/`) | **instalar `claude` CLI (requiere permiso; prompt §1.4)** y proveer 3 `.jsonl` de `~/.claude/projects/<cwd>/` |
| OpenCode v2 | 3 ✓ (exportadas RO de la DB viva) | nada |

Hasta recibir ese corpus, `roundtrip_claude_code` corre sobre fixture sintética
marcada (`SYNTHETIC_FIXTURE.json`) y NO cuenta como verificación contra formato real.
No se inventan sesiones Claude/Pi.

## Decisiones ya tomadas (no reabrir sin pedido)

- OpenCode se implementó contra **v2** (`session_v2`/`session_message`/`session_part`),
  que es el formato vivo verificado (`opencode v2.6.6`, 420 sesiones / 59 132 mensajes),
  no contra v1 del prompt original. Sin corpus v1 en el host, adaptador v1 = teatro.
- `content[]` vacío en mensajes assistant OpenCode v2: la verdad está en `session_part`;
  el adaptador fusiona part `tool` → bloque `tool_call` (ver GATES ronda 2).

## Próxima acción

Recibir corpus Claude (×3) y Pi (×2). Con eso: correr los mismos tests, reemplazar
la fixture sintética, commitear `corpus: sesiones reales claude_code/pi`, cerrar gate.
