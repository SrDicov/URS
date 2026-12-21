# FUTURE — diferido post-MVP (fases 2-4)

- Bóveda de Fidelidad Nativa (`vault/`, `native_envelope.zst`) — Fase 2+
- `provider_state.jsonl` (firmas thinking / encrypted_content / thoughtSignature) — Fase 3+
- Rehidratación de prefijos (`parent_urs_sha256`) — Fase 3
- OpenCode v2 (`session_v2`/`session_message`/`session_part`), OpenCode v1 si aparece
- ZCode, MiMo (checkpoint.md/MEMORY.md sidecar), Hermes (`parent_session_id` chain): **UNVERIFIED**, faltan sesiones reales en el host (búsqueda exhaustiva en RONDA 4 sin resultados)
- Kilo: decode+encode staging implementados (ver GATES RONDA 3); legado pendiente
- fx: decode+encode staging sobre `log.jsonl` implementados (ver GATES RONDA 3); blobs/artifacts completos y `session.json` offsets pendientes
- DSH v4: `workspace.json` atómico y validación schema implementados (GATES RONDA 4); falta binario `dsh` real para verificación end-to-end
- Antigravity install nativo (`~/.gemini/antigravity-cli/`: `brain/<uuid>/`, `conversations/<uuid>.db`, `conversation_summaries.db`, `jetbox_summaries_proto.pb`): decode/encode staging ya existen; oráculo `agy` en HOME aislado verificado (GATES RONDA 4), pero `steps.step_payload` es Protobuf opaco sin `.proto` y `agy` no importa sesiones -> UNVERIFIED
- Plugins WIT/WASM (`wasmtime` como dependencia nueva): host JSON-RPC/stdio ya implementado (GATES RONDA 4); MCP read-only y tokenización reversible de secretos implementados
- `blobs/<sha256>` para imágenes/tool-output grandes (>256KiB)
- Branching/DAG nativo en encode (Fase 1 aplana a ruta lineal por `parent_id`)
- Streaming iterator real para sesiones >256MiB (hoy `Vec<CanonicalNode>`)
