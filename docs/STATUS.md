# STATUS — URS (2026-12-21)

## Estado: 12 adaptadores con corpus real y roundtrip verde

- `cargo test --workspace`: **50 pass / 0 fail**.
- `cargo clippy --workspace --all-targets -- -D warnings`: limpio.
- `grep -rn "\.unwrap()\|\.expect(" crates/*/src | wc -l`: **0**.
- `cargo audit`: exit 0. `cargo deny check`: advisories/bans/licenses/sources ok.
- Fuzz determinista: **12 adaptadores x 10.000 iteraciones, 0 panic**
  (`URS_FUZZ_ITERS=10000 cargo test --release -p urs-core --test fuzz_external -- --test-threads=1`;
  evidencia en `/tmp/urs-fuzz-12.log`, 121.82 s).
- Corpus redactado (PII/prosa en placeholders, estructura intacta) con `scripts/redact_corpus.py`; detalle en `docs/CORPUS_AUDIT.md`.
- Hub-and-spoke: `urs-core` no importa adaptadores; un archivo por harness;
  `assert_semantic_eq` en cada roundtrip; pérdidas siempre en `LossAccounting`.
- SQLite RO (`mode=ro`, `busy_timeout`, PRAGMA defensivo); encode solo staging;
  `install` exige `--yes`; nunca se mutan sesiones reales de `~/*`.

## Adaptadores y corpus reales

| Harness | Adaptador | Corpus real | Roundtrip | Fuzz 10k |
|---|---|---|---|---|
| Pi 1.10.0 | `pi.rs` | `tests/corpus/pi/` | ✓ | ✓ |
| Claude Code 2.1.353 | `claude_code.rs` | `tests/corpus/claude_code/` + 3 reales | ✓ | ✓ |
| OpenCode v2 | `opencode.rs` | `tests/corpus/opencode/` | ✓ | ✓ |
| Kilo | `kilo.rs` | `tests/corpus/kilo/kilo.db` | ✓ | ✓ |
| fx | `fx.rs` | `tests/corpus/fx/log.jsonl` | ✓ | ✓ |
| Antigravity | `antigravity.rs` | `tests/corpus/antigravity/` (117 nodos) | ✓ | ✓ |
| DeepSeek Harness v4 | `deepseek.rs` | `tests/corpus/deepseek/session-4410ca29/` y `session-b386eae6/` | ✓ + resume nativo | ✓ |
| MiMo Code 0.1.18 | `mimo.rs` (`sqlite_family`) | `tests/corpus/mimo/mimo.db` | ✓ | ✓ |
| ZCode 0.18.4 | `zcode.rs` (`sqlite_family`) | `tests/corpus/zcode/zcode.db` | ✓ | ✓ |
| Hermes Agent | `hermes.rs` | `tests/corpus/hermes/state.db` (tool `read_file`) | ✓ | ✓ |
| Codex 0.179.0 | `codex.rs` | `tests/corpus/codex/rollout.jsonl` (reasoning + tool `shell`) | ✓ | ✓ |
| Qwen Code 0.30.9 | `qwen.rs` | `tests/corpus/qwen/chat.jsonl` (thought + functionCall/Response) | ✓ | ✓ |

MiMo, ZCode, Hermes, Codex y Qwen se generaron en sandboxes con HOME aislado
(`/tmp/urs-*`), usando binarios reales de npm/dev y una key de proveedor solo en
configuración temporal (nunca copiada al repo). No hay fixtures inventadas.

## Verificación nativa DSH (DeepSeek Harness)

Resume nativo real contra `dsh --profile headless --session-id <sid>` en HOME
aislado `/tmp/urs-dshtest*`:

```text
$ urs-cli decode deepseek tests/corpus/deepseek/session-4410ca29/session.v4.jsonl.zstd --out bundle
$ urs-cli encode deepseek bundle --out stage --yes
$ urs-cli install deepseek stage --out /tmp/urs-dshtest/dsh-home --yes
$ DSH_HOME=/tmp/urs-dshtest/dsh-home ... dsh --profile headless --session-id <sid> "Responde exactamente: reanudado"
reanudado
exit=0
```

También se verificó una sesión real con tool calls
(`session-b386eae6`: `read` + `tool/call`/`tool/result`), reanudada con
`reanudado-tool` y `exit=0`. El fix incluye `isSeeded:false`, `stream:[]` en
`assistant/message`, turn/step v4 y frame zstd 0 con solo la línea header.

## UNVERIFIED

- **Antigravity install nativo**: `steps.step_payload` es Protobuf opaco sin
  `.proto`; `agy` exige OAuth/keyring y catálogo de modelos por red; no hay
  oráculo hermético. decode+encode staging y roundtrip sí están verdes.
- **Plugins WIT/WASM**: requiere `wasmtime` como dependencia nueva; host
  JSON-RPC/stdio ya está implementado y probado.
- **Install nativo de Codex/Qwen**: encode es staging-only; no hay comando
  `install` ni resume oráculo en este repo (corpus y roundtrip sí verificados).

Detalle en `docs/FUTURE.md` y `docs/GATES.md`.

## Decisiones tomadas (no reabrir sin pedido)

- OpenCode implementado contra **v2** (`session_v2`/`session_message`/`session_part`).
- `sqlite_family::SqliteVariant` (`OpenCodeV2`, `Kilo`, `MiMo`, `ZCode`)
  reutiliza el esquema `session` para Kilo/MiMo/ZCode.
- `install` solo existe para DeepSeek Harness (layout `storages/workspace.json`
  + `sessions/<project>/<sid>/session.v4.jsonl.zstd`, atómico, `--yes`).
