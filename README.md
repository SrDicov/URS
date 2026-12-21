# URS — Unified Resumable Session

Convierte sesiones entre harnesses agénticos vía un grafo canónico DAG en JSONL, con contabilidad explícita de pérdidas. Hub-and-spoke: núcleo sin harnesses, un adaptador por archivo.

## Fase 1 (esta sesión)

- `crates/urs-core` — `CanonicalGraph`, `Node`, `Kind` (5), `LossAccounting`, trait `Adapter`, IO JSONL streaming con validación de `seq`/`parent_id`.
- `crates/urs-core/src/pi.rs` — adaptador Pi v3 decode+encode (único con sesión real en este host).
- `crates/urs-cli` — `decode`, `encode` (staging, `--dry-run|--yes` obligatorio), `inspect`.

Bloqueado: Claude Code (`claude` NOT_INSTALLED, 0 sesiones en `~/.claude/`). OpenCode local es DB **v2**, no v1: adaptador difiere a Fase 2. Ver `docs/STATUS.md`.

## Uso

```bash
cargo run -p urs-cli -- decode pi <session.jsonl> --out .urs-out/demo
cargo run -p urs-cli -- inspect .urs-out/demo
cargo run -p urs-cli -- encode pi .urs-out/demo --out .urs-out/pi-out --dry-run
cargo test --workspace
```

`encode` nunca escribe fuera de staging en Fase 1. `install` (con backup) llega en Fase 2.

## Docs

- `SPEC.md` — esquema canónico congelado + mapeo Pi.
- `ENV.md` — inventario verificado del host.
- `docs/GATES.md` — gates con evidencia. `docs/FUTURE.md` — diferido. `docs/STATUS.md` — estado y bloqueos.

## Ronda 4 — quickstart ampliado

Adaptadores: `pi`, `claude-code`, `codex`, `qwen`, `opencode`, `kilo`, `mimo`, `zcode`, `hermes`, `fx`, `antigravity`, `deepseek`.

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

# fuzz determinista (10k por adaptador, 12 adaptadores)
URS_FUZZ_ITERS=10000 cargo test --release -p urs-core --test fuzz_external -- --test-threads=1
```

Ver `docs/GATES.md` (RONDAS 1-4), `docs/STATUS.md`, `docs/FUTURE.md`.

## Licencia

GPL-3.0-only. Ver [LICENSE](LICENSE).
