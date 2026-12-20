# FUTURE — diferido post-MVP (fases 2-4)

- Bóveda de Fidelidad Nativa (`vault/`, `native_envelope.zst`) — Fase 2+
- `provider_state.jsonl` (firmas thinking / encrypted_content / thoughtSignature) — Fase 3+
- Rehidratación de prefijos (`parent_urs_sha256`) — Fase 3
- OpenCode v2 (`session_v2`/`session_message`/`session_part`), OpenCode v1 si aparece
- Kilo (moderno + legado), ZCode, MiMo (checkpoint.md/MEMORY.md sidecar), Hermes (`parent_session_id` chain)
- fx (sobre estricto, `session.json` offsets), DSH v4 (doble frame Zstd, `workspace.json` atómico)
- Antigravity (Protobuf clean-room, `brain/<uuid>/`, `conversation_summaries.db`)
- Plugins WIT/JSON-RPC, servidor MCP de lectura, tokenización reversible de secretos
- `blobs/<sha256>` para imágenes/tool-output grandes (>256KiB)
- Branching/DAG nativo en encode (Fase 1 aplana a ruta lineal por `parent_id`)
- Streaming iterator real para sesiones >256MiB (hoy `Vec<CanonicalNode>`)
