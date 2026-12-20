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
