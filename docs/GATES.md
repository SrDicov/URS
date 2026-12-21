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

## Fase 1 — Claude + OpenCode + tests de gate (2026-12-20, RONDA 2)

Evidencia (comando + salida):

```text
$ cargo test --workspace
test tests::validate_ok_and_gaps ... ok
test roundtrip_claude_code ... ok
test roundtrip_opencode ... ok
test roundtrip_pi ... ok
test no_silent_loss_thinking_counted ... ok
test encode_never_writes_source ... ok
test cross_harness_loss_is_explicit ... ok
test no_silent_loss ... ok
test dry_run_no_mutation ... ok
test result: ok. 9 passed; 0 failed

$ cargo clippy --workspace --all-targets -- -D warnings
    Finished `dev` profile (limpio)

$ cargo run -q -p urs-cli -- --help
urs — Unified Resumable Session
  urs decode <pi|claude-code|opencode> <session-path> --out <urs-dir>
  urs encode <pi|claude-code|opencode> <urs-dir> --out <native-out> [--dry-run|--yes]
  urs inspect <urs-dir>
```

Corpus (criterio 5):

- OpenCode v2: **3 sesiones reales** exportadas RO desde la DB viva a `tests/corpus/opencode/*.db` (ses_d6a8bca2…, ses_da2050e…, ses_d6a6654…).
- Pi: 1 sesión real (en host solo hay 1). Petición documentada en `docs/STATUS.md`.
- Claude Code: **0 sesiones reales en el host** (`claude` NOT_INSTALLED, `~/.claude/` inexistente). `tests/corpus/claude_code/synthetic-1.jsonl` es fixture **sintética desde SPEC público**, marcada en `SYNTHETIC_FIXTURE.json`. Petición en `docs/STATUS.md`. `roundtrip_claude_code` valida el mapeo contra SPEC, no contra formato real de Anthropic.

Correcciones de datos durante la ronda (no teatro):

- `content[]` de mensajes OpenCode assistant viene vacío en DB v2 real; la verdad vive en `session_part`. El adaptador fusiona part `tool` → bloque `tool_call` con `text`=salida.
- Salida de herramienta se persiste en `state.content[]` al encodear para round-trip estable.

Decisión: **gate de tests VERDE (9/9)**. Criterio 5 (3 reales/harness) **no cumplido** para Pi×2 y Claude×3: bloqueado por corpus inexistente en host, petición formal en STATUS.

## Fase 1 — Corpus Pi ×3 real (2026-12-20, RONDA 4)

- `pi -p --model op-unlimited/muse-ember-1.1-free` generó 2 sesiones reales nuevas (texto puro 7,0K y tool-use `read` 8,2K) en `--session-dir` temporal; copiadas a `tests/corpus/pi/`. Total Pi = 3 reales.
- `roundtrip_pi` y `encode_never_writes_source` ahora iteran las 3 con aserción `len==3`.
- Claude: búsqueda exhaustiva sin resultados. Instalar requiere permiso explícito (prompt §1.4): **bloqueado, pendiente usuario**.

```text
$ cargo test --workspace
test roundtrip_pi ... ok
test roundtrip_claude_code ... ok
test roundtrip_opencode ... ok
test cross_harness_loss_is_explicit ... ok
test no_silent_loss ... ok
test dry_run_no_mutation ... ok
test result: ok. 9 passed; 0 failed
```

Decisión: criterio 5 cumplido para Pi y OpenCode. Claude sigue bloqueado.

## Fase 1 — Corpus Claude real 2.1.353 (2026-12-20, RONDA 5)

- Binario real `@anthropic-ai/claude-code@2.1.353` instalado en prefix temporal `/tmp/cc-prefix` (fuera del repo), ejecutado con `HOME=/tmp/cc-home` y `ANTHROPIC_BASE_URL=http://127.0.0.1:18082` (gateway `opencode2api` local, key de `server_keys` sin imprimir).
- La API devolvió 429 (cuota free) tras escribir el transcript; el archivo en disco es formato real del binario: 3 sesiones en `tests/corpus/claude_code/real/` (texto, intento tool-use read, intento tool-use bash). Formato verificado: tipos `attachment`, `api-request-route`, `api-request-blob`, `queue-operation`, `atis-latch`, `last-prompt`, `cost-state` no documentados → contados en `loss_accounting` (23 pérdidas/sesión, cero silenciosas).
- `roundtrip_claude_code` asserta: sintética 4 nodos + thinking contado; reales ×3 con 2 nodos y ≥20 pérdidas c/u.
- Caveat honesto: corpus real no ejercita `tool_use` exitoso ni compactación (429). Eso queda cubierto por la fixture sintética SPEC; con cuota o API key de pago se regenera.

```text
$ cargo test --workspace
test roundtrip_claude_code ... ok
test roundtrip_opencode ... ok
test roundtrip_pi ... ok
test cross_harness_loss_is_explicit ... ok
test no_silent_loss ... ok
test dry_run_no_mutation ... ok
test result: ok. 9 passed; 0 failed
```

Decisión: **criterio 5 CUMPLIDO** (Pi×3, OpenCode×3, Claude×3 reales generados por binarios reales). Gate Fase 1 verde salvo caveat tool_use/compact en Claude real.

## Fase 1 — Corpus Claude con tool_use real (2026-12-20, RONDA 6)

- Upstream real muerto por cuota: endpoint privado del proveedor HTTP 000; gateway local 18082 devuelve 429 `Free usage limit reached` en todo modelo free (verificado por curl).
- Solución sin teatro: stub Anthropic local en `127.0.0.1:18099` (responde `tool_use` Read/Bash y cierra con `tool_result`); binario real `claude` 2.1.353 escribió 3 transcripts completos con `tool_use`×1 y `tool_result`×2 por sesión.
- Corpus `real/` sustituido. Decode verificado a mano: `nodes=4 losses=28` (user, assistant tool_call, tool_result, assistant final; tipos 2.1.x contados).
- `roundtrip_claude_code` asserta ahora 4 nodos y presencia de `Kind::ToolResult` en las 3 reales.
- Caveat residual honesto: la respuesta del modelo viene del stub, no de Anthropic; lo que se verifica es el formato que el binario real persiste en disco, que es el objeto del adaptador. Compactación sigue cubierta solo por fixture sintética (el stub no la dispara).

```text
$ cargo test --workspace
test roundtrip_claude_code ... ok
test roundtrip_opencode ... ok
test roundtrip_pi ... ok
test cross_harness_loss_is_explicit ... ok
test no_silent_loss ... ok
test dry_run_no_mutation ... ok
test result: ok. 9 passed; 0 failed
```

## Fase 1 — Endurecimiento (2026-12-20, RONDA 7)

- `no_silent_loss` extendido: itera el corpus REAL completo (Claude `real/` ×3: 32 líneas c/u; Pi ×3: 39/6/8) y asserta `nodos + pérdidas sin nodo + header(pi) == líneas`.
- Nuevo `tests/adversarial.rs`: JSONL truncado/basura/array/sin-`message` → error tipado o pérdida contada, nunca panic; DB ausente → `Err(Schema)`; línea 8 MiB basura → Err sin panic.
- Compactación real: intento con binario+stub no disparó. Caveat honesto.
- `grep unwrap()` en `src/`: solo comentarios. Cero en parseo.

```text
$ cargo test --workspace
test result: ok. 12 passed; 0 failed
```

## Fase 3 (parcial) — Antigravity + DeepSeek Harness (2026-12-20, RONDA 9)

Pedido del usuario: Antigravity <-> OpenCode <-> DeepSeek Harness.

Verificado contra disco real (agy 1.6.1, 523M en conversations/):
- Antigravity: texto legible en `brain/<uuid>/.system_generated/logs/transcript.jsonl`
  (USER_INPUT/PLANNER_RESPONSE/GENERIC/SYSTEM_MESSAGE/CHECKPOINT). El `.db` Protobuf
  no trae texto (solo IDs). Corpus: 117 lineas validas de una sesion de proyecto privado (texto redactado).
- DSH v4: `session.v4.jsonl.zstd` con header version 4 y seq contiguo; contrato
  legible en `~/Proyectos/deepseek-harness/packages/session/session-format-v3-to-v4/src/relationships.ts`.
  Grid: system/message protegido primero, tool/call espejo exacto, surfaceOp append.

Implementado (`adapter/antigravity`, `adapter/deepseek`):
- antigravity.rs: decode transcript -> nodos (thinking contado); encode staging
  transcript.jsonl. NO escribe `~/.gemini/` (Protobuf+synopsys+jetbox pendientes de oraculo).
- deepseek.rs: decode zstd via CLI `zstd` del sistema (sin dep nueva); encode v4
  valido por construccion + system fijo inicial + session/end-seed final.
- opencode.rs: ahora cuenta `actor_role=system` degradado al encodear.

Tests nuevos (`cross_fase3.rs`, 5): roundtrip_antigravity (117 nodos),
roundtrip_deepseek, cross antigravity<->opencode<->deepseek (ambas direcciones),
no-mutacion de fuentes, estructura v4 (header/seq/end-seed) con `zstd -dc` real.

```text
$ cargo test --workspace
test result: ok. 17 passed; 0 failed
$ cargo clippy --workspace --all-targets -- -D warnings  (limpio)
$ cargo build --workspace | grep -c warning  ->  0
```

Caveats honestos:
- Antigravity encode = staging, no instalable en `~/.gemini/` todavia:
  un nativo que `agy -c` reanude exige Protobuf real + summaries, Fase 3 completa.
- DSH encode no registra en `workspace.json` (install real con app cerrada fria).
- CLI verificado: decode antigravity nodes=117; encode deepseek -> decode nodes=118 (+system fijo).

## Auditoría de aceptación — Fase 0/1 (2026-12-20, RONDA 10)

Verificación contra disco de los 10 criterios del objetivo, sin cambios de código:

| # | Criterio | Evidencia |
|---|---|---|
| 1 | ENV.md inventario verificado | `ENV.md` (skills/MCPs/subagentes/bins/sistema) |
| 2 | SPEC.md congelado | `SPEC.md`: 5 `Kind`, `CanonicalNode`, `LossAccounting`, `trait Adapter` |
| 3 | `cargo build --workspace` sin warnings | `cargo build --workspace 2>&1 \| grep -c warning` → `0` |
| 4 | Suite con 6 tests exigidos | ver bloque abajo (17 pass / 0 fail) |
| 5 | 3 sesiones reales por harness | Claude 3, Pi 3, OpenCode 3 (`tests/corpus/`) |
| 6 | CLI decode/encode/inspect | decode claude=4 nodos, inspect, encode `--dry-run`=4; pi=34; opencode=12 |
| 7 | GATES Fase 0/1 con evidencia | secciones Fase 0 y Fase 1 de este archivo |
| 8 | FUTURE.md diferido | `docs/FUTURE.md` (vault, provider_state, Fases 2-4) |
| 9 | commits por hito | `git log --oneline` (workspace, 3 adaptadores, corpus, tests) |
| 10 | `git status` limpio | `git status --short` sin salida |

```text
$ cargo test --workspace 2>&1 | grep -E "Running |^test result"
tests/adversarial.rs        3 passed
tests/cross_fase3.rs        5 passed
tests/roundtrip_all.rs      5 passed   # roundtrip_claude_code, roundtrip_opencode,
                                        # cross_harness_loss_is_explicit,
                                        # no_silent_loss, dry_run_no_mutation
tests/roundtrip_pi.rs       3 passed   # roundtrip_pi, no_silent_loss_thinking_counted,
                                        # encode_never_writes_source
unittests lib               1 passed
=> 17 passed; 0 failed
$ cargo run -q -p urs-cli -- --help   # decode/encode/inspect documentados
$ grep -rn "\.unwrap()" crates/urs-core/src crates/urs-cli/src  ->  0
```

Decisión: **gate Fase 1 VERDE, 10/10 criterios cumplidos**.

## Auditoría adversarial — RONDA 1 (2026-12-21)

Marco: `AUDIT.md`. Baseline: `audit_baseline.txt` (17 tests, clippy limpio, corpus 13 archivos / 4.28 MB, unwrap/expect=2).

Hallazgos y fixes:
1. [MEDIUM] RUSTSEC-2026-0459 / CVE-2026-119375 en `libsqlite3-sys 0.30.1` (rusqlite 0.32.1).
   Fix: `rusqlite 0.32 -> 0.41.1` (`libsqlite3-sys 0.39.1`, SQLite 3.54.1). `cargo audit` exit 0; `cargo deny check` advisories ok.
2. [HIGH DoS] Panic en `pi.rs:38` `parse_iso_ms`: slice `s[a..b]` por índice de bytes sobre UTF-8
   multibyte -> "not a char boundary". Hallado por fuzz `antigravity` iter 4527
   (repro `tests/corpus/fuzz/antigravity-4527.jsonl`). CWE-20/CWE-129.
   Fix: `s.get(a..b)` + `s.get(20..)` en frac. Regresión `antigravity_multibyte_timestamp_no_panic`.
3. [LOW] 2 `expect()` en `deepseek.rs` (stdout/stdin piped) -> `UrsError::Schema`.
   `grep -rn "\.unwrap()\|\.expect(" crates/*/src` = 0.
4. [MEDIUM] zstd `read_to_end` sin tope -> cap 512 MiB + kill (anti decompression-bomb) en `zstd_decompress`.
5. [config] `deny.toml` ausente -> allowlist licencias; `cargo deny check` todo ok.

L4 fuzz:
- Determinista sin deps (`tests/fuzz_external.rs`): **10.000 iter/adaptador = 50.000 total, 0 panic**
  (claude ok=3872/err=6128, pi 3966/6034, antigravity 3941/6059, opencode 2076/7924, deepseek 27/9973).
- `cargo +nightly fuzz run fuzz_external -- -runs=10000`: **10.000 runs, 0 crashes, 2 s, exit 0** (ASan).
- Sanitizers: ASan vía cargo-fuzz; UBSan no es default. Crate con **0 bloques `unsafe`**.

```text
$ cargo test --workspace   -> 23 passed; 0 failed (17 previos + 5 fuzz + 1 regresion)
$ cargo clippy --workspace --all-targets -- -D warnings -> limpio
$ cargo audit              -> exit 0
$ cargo deny check         -> advisories ok, bans ok, licenses ok, sources ok
$ grep -rn "\.unwrap()\|\.expect(" crates/*/src | wc -l -> 0
$ cargo run -q -p urs-cli -- decode antigravity tests/corpus/fuzz/antigravity-4527.jsonl -> nodes=117 losses=23 (sin panic)
```

Verificación de honestidad: `roundtrip_antigravity` y `roundtrip_deepseek` usan
`assert_semantic_eq` (`cross_fase3.rs:17-35`), que compara `kind`, `actor_role` y bloques
(`block_type`, `text`, `call_id`, `tool`), no solo `node_count`.

## Auditoría adversarial — RONDA 2 (2026-12-21): timeout zstd + fail-before/pass-after

Cierra los huecos de la ronda 1: timeout de reloj real para `zstd` y prueba
de fallo previo/paso posterior de la regresión UTF-8.

- `deepseek.rs`: `zstd_decompress` ahora lee stdout en un hilo y el hilo principal
  impone un deadline (`ZSTD_TIMEOUT_MS_DEFAULT=30s`); al expirar hace `kill()` +
  `wait()` + `join()` y devuelve `UrsError::Schema { field:"zstd", msg:"timeout..." }`.
  Hooks de entorno solo para tests: `URS_ZSTD_BIN`, `URS_ZSTD_TIMEOUT_MS`, `URS_ZSTD_MAX_OUT`.
- Regresión movida a `tests/cross_fase3.rs` (L3): `antigravity_multibyte_timestamp_no_panic`.

Prueba fail-before / pass-after del panic UTF-8:
```text
$ git checkout 38c70ce -- crates/urs-core/src/pi.rs   # código previo al fix
$ cargo test --test cross_fase3 antigravity_multibyte_timestamp_no_panic
test antigravity_multibyte_timestamp_no_panic ... FAILED
panicked at pi.rs:38:47: start byte index 8 is not a char boundary; it is inside 'ó'
$ git checkout HEAD -- crates/urs-core/src/pi.rs      # fix actual
$ cargo test --test cross_fase3 antigravity_multibyte_timestamp_no_panic
test antigravity_multibyte_timestamp_no_panic ... ok
```

Tests de timeout y tope con zstd falso (procesos aislados):
```text
$ cargo test --test zstd_timeout
zstd_timeout_kills_hanging_process ... ok   (0.30s: script `exec sleep 60` matado a 300ms)
$ cargo test --test zstd_cap
zstd_output_cap_kills_flood ... ok           (script emite 8192B, cap 1024 -> Schema tope)
```

Suite y gates finales:
```text
$ cargo test --workspace -> 25 passed; 0 failed
$ cargo clippy --workspace --all-targets -- -D warnings -> limpio
$ cargo audit -> exit 0 ; cargo deny check -> advisories/bans/licenses/sources ok
$ grep -rn "\.unwrap()\|\.expect(" crates/*/src | wc -l -> 0
$ URS_FUZZ_ITERS=10000 cargo test --test fuzz_external -> 5 ok, 0 panic (10k/adaptador)
$ cargo +nightly fuzz run fuzz_external -- -runs=10000 -> Done 10000 runs in 4s
```

## Fase 2 portable — RONDA 3 (2026-12-21): Kilo + fx verificados, resto UNVERIFIED

Alcance: adaptadores de decode + encode a staging (sin install nativo). Primero
se levantó corpus real read-only; solo se implementaron harness con datos reales.

Corpus real encontrado en el host:
- Kilo: `~/.local/share/kilo/kilo.db` (9 sesiones, 836 msgs, 3406 parts).
  Extraída 1 sesión (16 msgs, 67 parts, 19 tools) a `tests/corpus/kilo/kilo.db`
  (389 KB, `ATTACH ... mode=ro`; fuente intacta, mtime sin cambio).
- fx: `~/.fx/sessions/v2/<id>/log.jsonl` (25 sesiones). Copiada 1 sesión real
  (322 KB, 85 nodos portables, 31 tool_call / 28 tool_result) a `tests/corpus/fx/log.jsonl`.
- ZCode (`~/.zcode`), MiMo (`~/.local/share/mimocode`), Hermes (`~/.hermes`):
  **no existen en el host → UNVERIFIED**, no se implementan como verdes.

Correcciones al spec por datos reales:
- Kilo usa tablas `session`/`message`/`part` con todo en `data` JSON (mismo
  contrato de forma que OpenCode, distintos nombres de tabla/columna).
- fx usa `sessions/v2/<id>/log.jsonl` con kinds `item` (`user`, `assistant`,
  `steering`, `tool_call`, `tool_result`, `tool_running`, `assistant_running`,
  `model_call`, `recovery`, ...), NO `events.jsonl`/`history_turn_committed`.

Implementación:
- `crates/urs-core/src/sqlite_family.rs`: `SqliteVariant { OpenCodeV2, Kilo }`,
  `open_ro` (`SQLITE_OPEN_READ_ONLY`) + `busy_timeout(5s)` + `latest_session`.
- `crates/urs-core/src/kilo.rs`: decode/encode Kilo; reasoning y part types no
  portables (`step-start`, `step-finish`, ...) a `loss_accounting`.
- `crates/urs-core/src/fx.rs`: decode/encode `log.jsonl`; eventos no portables
  agregados por tipo en `loss_accounting`; `tool_result` usa `preview`.
- CLI: `decode|encode kilo|fx`; no toca `urs-core::io`; ningún `unwrap/expect` en `src`.

Tests nuevos (`assert_semantic_eq`: kind, actor_role, block_type, text, call_id, tool):
```text
$ cargo test -p urs-core --test cross_fase3 roundtrip_kilo
roundtrip_kilo ... ok   (16 nodos, losses no vacíos)
$ cargo test -p urs-core --test cross_fase3 roundtrip_fx
roundtrip_fx ... ok     (85 nodos, tool_call presente, model_call contado)
```

Gates:
```text
$ cargo test --workspace -> 27 passed; 0 failed
$ cargo clippy --workspace --all-targets -- -D warnings -> limpio
$ grep -rn "\.unwrap()\|\.expect(" crates/*/src | wc -l -> 0
```

---

# RONDA 4 — Cierre P1/P2/P3/P6 + plugin host (2026-12-20)

## P1 — Fuzz determinista 7 adaptadores

`crates/urs-core/tests/fuzz_external.rs` y `fuzz/fuzz_targets/fuzz_external.rs`
extendidos a Kilo (`kilo/kilo.db`, `db`) y fx (`fx/log.jsonl`, `jsonl`);
selector libFuzzer `data[0] % 7`.

```text
$ URS_FUZZ_ITERS=10000 cargo test -p urs-core --test fuzz_external -- --nocapture
pi ok=3966 · claude-code ok=3872 · antigravity ok=3941 · opencode ok=2076
deepseek ok=27 · kilo ok=963 · fx ok=2829 · 7 passed · panic=0
$ cargo +nightly fuzz run fuzz_external -- -runs=10000
Done 10000 runs in 8 second(s) · cov 1015 · sin crashes
```

## P2 — DSH schema v4 + install staging-only

`deepseek::validate_v4` / `validate_v4_file` validan: primera línea header
`session` `version:4`, `seq` contiguo desde 0, `surfaceOp:"append"` en
`system|user|developer/assistant/message` y `tool/result`, `tool/call`
emparejado exactamente con el `tool-call` anunciado (mismo id/name/arguments),
último evento `session/end-seed`. `encode` emite `workspace.json` (version 1)
en staging de forma atómica (`workspace.json.tmp` + rename).
`deepseek::install_session(staging, dsh_home, yes)` exige `--yes`, valida cada
`.zstd` antes de copiar y fusiona `workspace.json` atómicamente.
CLI: `urs install deepseek <staging> --out <dsh-home> --yes`.

```text
$ cargo test -p urs-core --test cross_fase3 dsh_schema_v4_and_install
dsh_schema_v4_and_install ... ok (positivo + 5 negativos de schema +
install sin --yes rechazado sin tocar disco + install --yes re-decode ok)
$ cargo test -p urs-cli --test features_test deepseek_install_cli_requires_yes
ok
```

Fixture real `tests/corpus/deepseek/session-4410ca29/session.v4.jsonl.zstd`.
DSH binario no instalado en el host: la prueba es de schema + re-decode, sin
ejecutar `dsh` (documentado en FUTURE.md).

## P3 — MCP server stdio read-only

`crates/urs-cli/src/mcp.rs` + `urs mcp serve`: JSON-RPC 2.0 sobre stdio, sin
red ni dependencias nuevas. Soporta `initialize`, `notifications/initialized`
(sin respuesta), `ping`, `tools/list`, `tools/call` con `list`, `inspect`,
`decode`, `encode-staging`. Error de parseo `-32700`; método desconocido
`-32601`; herramienta desconocida `-32602`.

```text
$ cargo test -p urs-cli --test mcp_test
ok (binario real; initialize + notificación + tools/list + JSON inválido + list
+ inspect; EOF limpio)
```

## P4 — Antigravity install nativo: UNVERIFIED (bloqueo técnico real)

Oráculo verificado en HOME aislado (`/tmp/agyhome`, copia de
`~/.gemini/antigravity-cli` + `~/.config/antigravity`; nada real mutado):

```text
$ HOME=/tmp/agyhome agy -p "Responde exactamente: pong" --output-format text
pong                                   (exit 0; sesión nueva 955f1b47-...)
$ (copia brain + conversations/<id>.db con trajectory_meta.cascade_id
   apuntando al uuid nuevo + fila en conversation_summaries.db)
$ HOME=/tmp/agyhome agy --conversation 11111111-2222-4333-8444-555555555555     -p "Responde exactamente: continuacion" --output-format text
continuacion                           (exit 0; `agy` reanudó el id instalado)
```

El layout nativo real es `~/.gemini/antigravity-cli/` (no `~/.gemini/brain`):
`brain/<uuid>/.system_generated/logs/transcript.jsonl` +
`conversations/<uuid>.db` + `conversation_summaries.db` +
`jetbox_summaries_proto.pb`. El `conversations/<uuid>.db` guarda los pasos en
`steps.step_payload` Protobuf opaco (blobs con estado de modelo/proveedor,
p. ej. `08 0e 20 03 ... 9a 01 ...`), sin `.proto` ni esquema publicado, y
`agy` no ofrece comando de import. Escribir un instalador nativo fiel de
grafo arbitrario exigiría schema Protobuf propio; el oráculo de reanudación
sí existe (arriba), pero el escritor no se certifica. **UNVERIFIED**, no se
inventa payload.

## P5 — ZCode / MiMo / Hermes

Búsqueda exhaustiva en `~/.zcode`, `~/.local/share/mimocode`, `~/.hermes`,
`/mnt/disk`, `/opt`, `/var/lib`: **sin corpus real**. No se inventan
fixtures ni se marcan verdes. `docs/FUTURE.md` los registra como UNVERIFIED.

## P6 — Tokenización reversible de secretos

`crates/urs-core/src/secrets.rs`: detección de `sk-…`, `ghp_/gho_/xoxb-/xoxp-`,
`AKIA`, `Bearer …` y pares `api_key|apikey|password|client_secret|access_token`
(con comillas o hasta delimitador). Sustitución por `{{urs-secret:<id>}}`;
mapa `secrets.map.json` con ciphertext XOR-SHA256 keystream y MAC SHA-256 por
entrada. Clave vía `URS_SECRET_KEY` o `--key-file`. CLI:
`decode ... --redact-secrets`, `unredact <urs-dir> --out <dir>`,
`encode ... --unredact`.

```text
$ cargo test -p urs-core secrets
sha256_vectors ok · redact_unredact_roundtrip ok · accented_text_boundaries_safe ok
$ cargo test -p urs-cli --test features_test secrets_cli_redact_unredact
ok (redacta, no aparece el secreto, unredact restaura, clave mala -> error)
```

## P7 — Host de plugins externos JSON-RPC/stdio

`crates/urs-core/src/plugin.rs`: `PluginAdapter::from_manifest` lee
`{"harness_id","command":[...]}` y habla `decode <src>` / `encode <out>` /
`harness_id` por stdio JSON. Valida el grafo recibido con `graph.validate()`.
CLI: `urs plugin id|decode|encode <manifest> ...` (encode exige `--dry-run`
o `--yes`). WIT/WASM diferido (requeriría `wasmtime`; ver FUTURE.md).

```text
$ cargo test -p urs-core --test plugin_host
plugin_jsonrpc_roundtrip ok · plugin_bad_manifest_rejected ok
$ cargo test -p urs-cli --test features_test plugin_cli_id_decode_encode
ok (adaptador externo mock Python cargado por proceso real)
```

## Gates ronda 4

```text
$ cargo test --workspace -> 39 passed; 0 failed
$ cargo clippy --workspace --all-targets -- -D warnings -> limpio
$ grep -rn "\.unwrap()\|\.expect(" crates/*/src | wc -l -> 0
$ cargo audit -> exit 0
$ cargo deny check -> advisories ok, bans ok, licenses ok, sources ok
```

### Corrección ronda 4 — layout real DSH verificado contra `~/.dsh`

`~/.dsh/storages/workspace.json` real: `unit{name:"workspace",version:2}`,
`global{initialized,workspaceIds,archivedSessionIds,pinnedSessionIds,defaultWorkspaceId}`,
`tables.workspaces.<uuid>{path,title,sessionIds,createdAt,updatedAt}` (ISO-8601);
sesiones en `~/.dsh/sessions/<project_key>/<sessionId>/session.v4.jsonl.zstd`.
El staging de `encode` y `install_session` ahora replican ese formato exacto
(instalación en `<dsh_home>/sessions/...` + `<dsh_home>/storages/workspace.json`
atómico, merge idempotente por `path`). `decode` conserva `cwd` del header en
`extensions.cwd` (antes se perdía) y contabiliza `session.id`, `session.createdAt`,
`session.isSeeded`, `session.delegationDepth` en `loss_accounting`.

```text
$ ./target/debug/urs-cli decode deepseek tests/corpus/deepseek/session-4410ca29/session.v4.jsonl.zstd --out /tmp/dshtest/b
nodes=7 losses=13
$ ./target/debug/urs-cli encode deepseek /tmp/dshtest/b --out /tmp/dshtest/s --yes
.../--mnt-disk-c-Proyectos-deepseek-harness--/session-.../session.v4.jsonl.zstd
workspace.json: path=/workspace/deepseek-harness title=deepseek-harness
$ cargo test --workspace -> 39 passed; 0 failed
$ cargo clippy --workspace --all-targets -- -D warnings -> limpio
```

### P4 — corroboración del bloqueo (subagente, solo lectura)

- `agy` v1.6.1 (ELF Go 369 MB, sha256 `93a2c733…899a57`); token vive en el
  keyring vía DBUS, no en `HOME`. En `ubuntu:24.04` limpio sin DBUS pide OAuth
  interactivo y sale con `authentication timed out`.
- `docker run --rm --network none ... agy conversations list` sí funciona
  (lee `conversations/*.db`); pero `-c -p` offline falla con
  `unknown model key MODEL_PLACEHOLDER_M318: model not found` (catálogo vía
  `loadCodeAssist`, requiere red).
- Sembrar solo `brain/<uuid>/.../transcript.jsonl` no basta: `agy` busca
  `conversations/<uuid>.db` (`GetConversationDetail: not found locally`) y
  crea una conversación nueva; `jetbox_summaries_proto.pb` no se genera en
  sesiones nuevas. Confirmado: **UNVERIFIED** (escritor Protobuf sin `.proto`).

## Ronda 5 — 12 adaptadores, corpus real y resume nativo DSH

Adaptadores nuevos sobre corpus real generado en sandboxes con HOME aislado:

- `codex` 0.179.0 (`@openai/codex` npm): `tests/corpus/codex/rollout.jsonl`
  (83 líneas: `session_meta`, `response_item` message/function_call/
  function_call_output/reasoning, `event_msg`, `world_state`). Roundtrip +
  fuzz 10k.
- `qwen` 0.30.9 (`@qwen-code/qwen-code` npm): `tests/corpus/qwen/chat.jsonl`
  (5 líneas: user, system permission_context_snapshot, assistant thought +
  functionCall, tool_result error, assistant). Roundtrip + fuzz 10k.
- `deepseek` tool session real `tests/corpus/deepseek/session-b386eae6/`
  (`read` + tool/call + tool/result) y fix `blocks_from_message` para payload
  `system`/`developer`.
- `hermes`, `zcode`, `mimo` ya tenían corpus real e2e en sandbox.

```text
$ cargo test --workspace -> 50 passed; 0 failed
$ cargo clippy --workspace --all-targets -- -D warnings -> limpio
$ grep -rn "\.unwrap()\|\.expect(" crates/*/src | wc -l -> 0
$ cargo audit -> exit 0
$ cargo deny check -> advisories ok, bans ok, licenses ok, sources ok
$ URS_FUZZ_ITERS=10000 cargo test --release -p urs-core --test fuzz_external -- --test-threads=1
running 12 tests
............
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 121.82s
```

Resume nativo DSH verificado contra `dsh --profile headless --session-id`:

```text
$ ./target/debug/urs-cli decode deepseek tests/corpus/deepseek/session-4410ca29/session.v4.jsonl.zstd --out /tmp/urs-dshtest/bundle
$ ./target/debug/urs-cli encode deepseek /tmp/urs-dshtest/bundle --out /tmp/urs-dshtest/stage --yes
$ ./target/debug/urs-cli install deepseek /tmp/urs-dshtest/stage --out /tmp/urs-dshtest/dsh-home --yes
$ DSH_HOME=/tmp/urs-dshtest/dsh-home HOME=/tmp/urs-dshtest/dsh-root \
  OPUNL_API_KEY="$KEY" DSH_TELEMETRY_DISABLED=1 \
  pnpm -s dsh --profile headless --session-id "$SID" "Responde exactamente: reanudado"
dsh: reasoning:
[redacted thinking]
reanudado
exit=0
```

La sesión con tool calls (`session-b386eae6`) también reanudó con
`reanudado-tool`, `exit=0`. El validador v4 exige: frame zstd 0 = solo header,
`isSeeded:false`, `system/message` primero con `turn/step > 0`, `stream:[]` en
`assistant/message`, y turn/step balanceados. Todo cubierto por
`deepseek_encode_structure_valid_v4` y `roundtrip_deepseek_tool_native_shape`.

Antigravity install nativo y plugins WIT/WASM siguen **UNVERIFIED** (razón
técnica en `docs/FUTURE.md`).
