# FUTURE — diferido post-MVP (fases 2-4)

- Bóveda de Fidelidad Nativa (`vault/`, `native_envelope.zst`) — Fase 2+
- `provider_state.jsonl` (firmas thinking / encrypted_content / thoughtSignature) — Fase 3+
- Rehidratación de prefijos (`parent_urs_sha256`) — Fase 3
- OpenCode v2 (`session_v2`/`session_message`/`session_part`), OpenCode v1 si aparece
- ZCode, MiMo (checkpoint.md/MEMORY.md sidecar), Hermes (`parent_session_id` chain): **UNVERIFIED**, faltan sesiones reales en el host
- Kilo: decode+encode staging implementados (ver GATES RONDA 3); legado pendiente
- fx: decode+encode staging sobre `log.jsonl` implementados (ver GATES RONDA 3); blobs/artifacts completos y `session.json` offsets pendientes
- DSH v4 (doble frame Zstd, `workspace.json` atómico)
- Antigravity (Protobuf clean-room, `brain/<uuid>/`, `conversation_summaries.db`)
- Plugins WIT/JSON-RPC, servidor MCP de lectura, tokenización reversible de secretos
- `blobs/<sha256>` para imágenes/tool-output grandes (>256KiB)
- Branching/DAG nativo en encode (Fase 1 aplana a ruta lineal por `parent_id`)
- Streaming iterator real para sesiones >256MiB (hoy `Vec<CanonicalNode>`)
