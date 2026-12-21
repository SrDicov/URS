# FUTURE — diferido post-MVP

- Antigravity install nativo (`~/.gemini/antigravity-cli/`: `brain/<uuid>/`,
  `conversations/<uuid>.db`, `conversation_summaries.db`,
  `jetbox_summaries_proto.pb`): decode/encode staging y roundtrip verdes; el
  install nativo sigue **UNVERIFIED** porque `steps.step_payload` es Protobuf
  opaco sin `.proto`, `agy` exige OAuth/keyring y catálogo de modelos por red.
- Plugins WIT/WASM (`wasmtime` como dependencia nueva): host JSON-RPC/stdio ya
  implementado y probado; MCP read-only y tokenización reversible de secretos
  implementados.
- Install nativo y resume oráculo para Codex (`~/.codex/sessions/...`) y Qwen
  (`~/.qwen/projects/<proj>/chats/`): adaptadores decode/encode staging y
  roundtrip verificados sobre corpus real; falta comando `install`/verificación
  de resume con binario real en este repo.
- Bóveda de Fidelidad Nativa (`vault/`, `native_envelope.zst`) — Fase 2+.
- `provider_state.jsonl` (firmas thinking / encrypted_content / thoughtSignature) — Fase 3+.
- Rehidratación de prefijos (`parent_urs_sha256`) — Fase 3.
- Kilo: legado pendiente (el formato actual está cubierto).
- fx: `preview` de `tool_result` (blobs completos en `blobs/`), artifacts y
  `session.json` offsets pendientes.
- `blobs/<sha256>` para imágenes/tool-output grandes (>256KiB).
- Branching/DAG nativo en encode (Fase 1 aplana a ruta lineal por `parent_id`).
- Streaming iterator real para sesiones >256MiB (hoy `Vec<CanonicalNode>`).
