# URS — Unified Resumable Session

[![CI](https://github.com/SrDicov/URS/actions/workflows/ci.yml/badge.svg)](https://github.com/SrDicov/URS/actions/workflows/ci.yml)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue.svg)](LICENSE)

Convierte sesiones entre harnesses agénticos vía un grafo canónico DAG en JSONL, con contabilidad explícita de pérdidas. Hub-and-spoke: núcleo sin harnesses, un adaptador por archivo.

## Estado

- 12 adaptadores con corpus real verificado y roundtrip: `pi`, `claude-code`, `codex`, `qwen`, `opencode`, `kilo`, `mimo`, `zcode`, `hermes`, `fx`, `antigravity`, `deepseek`.
- `cargo test --workspace`: 50 pass / 0 fail; fuzz determinista 12 × 10.000 iteraciones sin panic.
- `tests/corpus/` está redactado (se conserva la estructura real de cada formato; contenido y PII en placeholders). Ver `docs/CORPUS_AUDIT.md`.
- `encode` escribe solo staging; `install` solo existe para DeepSeek Harness y exige `--yes`; nunca muta sesiones reales.

## Arquitectura

- `crates/urs-core` — `CanonicalGraph`, `CanonicalNode`, `Kind`, `LossAccounting`, trait `Adapter`, validación de DAG, secretos reversibles y host de plugins JSON-RPC.
- `crates/urs-core/src/<harness>.rs` — un adaptador por archivo; `sqlite_family.rs` comparte apertura RO (`mode=ro`, `busy_timeout`, PRAGMA).
- `crates/urs-cli` — `decode`, `encode`, `inspect`, `install`, `unredact`, servidor MCP stdio y plugins.
- `tests/corpus/` — corpus real generado en sandboxes con HOME aislado (redactado).
- `fuzz/` — target cargo-fuzz y fuzzer determinista (`tests/fuzz_external.rs`).

## Uso

```bash
# decode (con redacción opcional de secretos; clave en URS_SECRET_KEY o --key-file)
URS_SECRET_KEY=clave cargo run -p urs-cli -- decode pi <session.jsonl> --out .urs-out/demo --redact-secrets
cargo run -p urs-cli -- unredact .urs-out/demo --out .urs-out/demo-back
cargo run -p urs-cli -- inspect .urs-out/demo

# encode a staging (nunca toca el harness real)
cargo run -p urs-cli -- encode pi .urs-out/demo --out .urs-out/pi-out --dry-run

# DSH: staging con workspace.json + install explícito con --yes
cargo run -p urs-cli -- encode deepseek .urs-out/demo --out .urs-out/dsh-stage --yes
cargo run -p urs-cli -- install deepseek .urs-out/dsh-stage --out /tmp/dsh-home --yes

# MCP server read-only por stdio
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' | cargo run -p urs-cli -- mcp serve

# plugin externo JSON-RPC/stdio (manifest: {"harness_id":"x","command":["python3","plugin.py"]})
cargo run -p urs-cli -- plugin id plugin.json
cargo run -p urs-cli -- plugin decode plugin.json <source> --out .urs-out/plugin
cargo run -p urs-cli -- plugin encode plugin.json .urs-out/plugin --out .urs-out/plugin-out --dry-run

# verificación
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo audit && cargo deny check
URS_FUZZ_ITERS=10000 cargo test --release -p urs-core --test fuzz_external -- --test-threads=1
```

## Docs

- `SPEC.md` — esquema canónico congelado.
- `docs/STATUS.md` — estado actual, corpus y verificación nativa.
- `docs/GATES.md` — gates con evidencia (rondas 1–5).
- `docs/FUTURE.md` — diferido / UNVERIFIED.
- `docs/CORPUS_AUDIT.md` — auditoría y redacción de PII del corpus.

## Licencia

GPL-3.0-only. Ver [LICENSE](LICENSE).
