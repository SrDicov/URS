# SPEC — URS v1 canónico (Fase 1, congelado)

## Invariantes (ley, prompt §2)

1. Hub-and-spoke. A→B directo prohibido. `urs-core` no conoce harnesses.
2. Grafo JSONL append-only, una línea por nodo, `seq` contiguo desde 0, streaming O(1).
3. `loss_accounting` obligatorio. Descarte sin asiento = bug bloqueante.
4. Lectura sobre sesiones reales siempre RO. Tests sobre copia en `tests/corpus/`.
5. `encode` escribe solo en staging (`.urs-out/<harness>/...`). `install` separado, Fase 2+.
6. `urs-core` no importa `adapters/`. Dependencia unidireccional.

## Formato bundle (.urs dir)

```
<urs-dir>/
  manifest.json     # LossAccounting + proveniencia (sin cuerpos sensibles)
  graph.jsonl       # un CanonicalNode por línea
  blobs/            # Fase 2+
```

`manifest.json`:
```json
{
  "urs_version": "1.0",
  "source_harness": "pi",
  "source_harness_version": "1.10.0",
  "source_session_id": "01a295ab-...",
  "losses": [ {"node_id": null, "field": "thinking_level_change", "reason": "non-portable kind, counted"} ]
}
```

## CanonicalNode

```json
{
  "node_id": "uuidv7",
  "parent_id": "uuidv7|null",
  "logical_parent_id": "uuidv7|null",
  "seq": 0,
  "timestamp_unix_ms": 0,
  "kind": "user_message|assistant_message|tool_call|tool_result|reasoning",
  "actor_role": "user|assistant|system|tool",
  "actor_provider": "string|null",
  "actor_model": "string|null",
  "content": [ {"type":"text|thinking|tool_call|tool_result|image","text":"...","call_id":"...","tool":"...","is_error":false} ],
  "usage": {"input_tokens":0,"output_tokens":0,"cache_read_tokens":0,"cache_write_tokens":0,"reasoning_tokens":0,"cost_usd":0.0},
  "stop_reason": "string|null",
  "extensions": {}
}
```

Reglas:
- Solo 5 `Kind`. Todo lo demás → `loss_accounting` con `{node_id|null, field, reason}`.
- `parent_id` debe existir en el grafo o ser `null` (raíz). `logical_parent_id` = enlace post-compactación estilo Claude; en Fase 1 Pi no comprime, siempre `null`.
- `seq` contiguo 0..N-1 en orden de escritura. Validación al leer: hueco o duplicado = error tipado.
- Streaming: lector por líneas (`BufRead::read_line`), nunca carga el archivo entero. `CanonicalGraph` en memoria = `Vec<Node>` solo para sesiones de test; API real = iterador. (Fase 1: `Vec` aceptable bajo `// ponytail:`.)

## Trait Adapter

```rust
pub trait Adapter {
    fn harness_id(&self) -> &'static str;
    fn decode(&self, source: &Path) -> Result<CanonicalGraph, UrsError>;
    fn encode(&self, graph: &CanonicalGraph, out: &Path) -> Result<LossAccounting, UrsError>;
}
```

- `decode` nunca muta `source`.
- `encode` escribe solo dentro de `out` (staging). Nunca `~/.pi/`, `~/.claude/`, `~/.local/share/opencode/`.
- Sin `unwrap()` sobre datos externos: `Result<UrsError>` siempre.

## Errores

`UrsError` enum tipado (este módulo solo): `Parse { line, msg }`, `Validation { msg }`, `Io { path, source }`, `Schema { field, msg }`. `Display` minúsculas sin puntuación final.

## Pi v3 (verificado contra 1 sesión real, 2026-12-20)

- Header: `{"type":"session","version":3,"id","timestamp","cwd"}`.
- Entradas: `id` hex-8 o uuid, `parentId`, `timestamp` ISO8601. Mensaje interno `timestamp` = ms Unix.
- Roles: system (content string + `sections`), user (content: bloques text), assistant (content: thinking/text/toolCall, + usage/stopReason/provider/model), toolResult (text, isError, toolCallId, toolName).
- Tipos entrada no-mensaje (`model_change`, `thinking_level_change`, `usage`, `compaction`, …): a `loss_accounting`.

## Mapeo Pi → URS (Fase 1)

| Pi | URS node |
|---|---|
| message/user | `user_message` (bloques text) |
| message/assistant | `assistant_message` (content tal cual; thinking → bloque `thinking`, ver abajo) |
| message/toolResult | `tool_result` |
| message/system | `assistant_message` actor_role=system (Fase 1: `sections.preamble` es el prompt real; se proyecta como texto) |
| thinking block | **a `loss_accounting`** (`field=thinking_block`, reason=`provider_state_phase3`) — firmas `thinkingSignature` cruzan mal entre proveedores; prompt §3 lo difiere a Fase 3 |
| otros tipos entrada | `loss_accounting`, `node_id=null` |

## Mapeo URS → Pi (encode, staging)

- `user_message` → `message` role=user. `assistant_message` → role=assistant (toolCall blocks desde `content[type=tool_call]`). `tool_result` → role=toolResult (toolCallId desde bloque).
- Raíz: header `type=session,version=3` + primer nodo `parentId=null`; cadena lineal por `parent_id`.
- `// ponytail: encode Fase 1 solo ida lineal; branching/DAG nativo Pi se aplana a su ruta activa, upgrade = preservar parentId tal cual en Fase 2`

## Tests obligatorios (proof bar)

- `roundtrip_pi`: decode(corpus) → encode(staging) → decode(staging) → `assert_semantic_eq` (roles, orden, textos, call/result emparejados). Diferencias solo en campos contabilizados.
- `no_silent_loss`: todo descarte en decode tiene asiento en `loss_accounting`.
- `graph_jsonl_validation`: seq contiguo + parent válido; fixture corrupta → error tipado, no panic.
