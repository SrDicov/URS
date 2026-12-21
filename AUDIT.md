# AUDIT — contrato de auditoría adversarial (URS)

Marco operativo para auditar URS contra input externo malformado.
Cada ronda declara `RONDA N`, captura evidencia y avanza un solo gate.

## Superficie de ataque (solo parsing de datos externos → `CanonicalNode`)

| Adaptador | Input | Parser |
|---|---|---|
| `claude_code` | JSONL | `serde_json` + lógica propia |
| `pi` | JSONL árbol | `serde_json` + lógica propia |
| `antigravity` | JSONL transcript | `serde_json` + lógica propia |
| `opencode` | SQLite (`-wal`) | `rusqlite` RO + `busy_timeout` |
| `deepseek` | `*.zstd` → JSONL v4 | CLI `zstd` + `serde_json` |

El núcleo (`urs-core::io`, `CanonicalGraph`) es código propio determinista y
queda fuera de esta superficie.

## Invariantes duros

- Los tests previos pasan igual o mejor; cobertura no baja.
- Cero `unwrap()`/`expect()` en parsing de input externo (verificable con grep).
- SQLite siempre `mode=ro` + `busy_timeout`.
- zstd con tope de salida (anti decompression-bomb); fallo = error tipado.
- Sin dependencias nuevas sin justificación escrita (bytes, superficie, alternativa std).
- Errores tipados y deterministas. Nunca mutar sesiones reales; solo corpus/staging.

## Proof bar

- `audit_baseline.txt` con `cargo test`, `cargo clippy`, `cargo audit`/`cargo deny`,
  conteo de corpus y grep de `unwrap/expect`.
- L4: fuzzing determinista de cada adaptador contra mutaciones del corpus real
  (al menos 10.000 iteraciones/adaptador, cero panic/hang).
- L3: cada bug confirmado → test permanente que falla antes y pasa después.
- `docs/GATES.md` con evidencia (comando + salida) por ronda.

## Reality check

"100 % de bugs" es inalcanzable. El objetivo es atrapar lo que el proof bar
cubre; el resto se declara `NO VERIFICADO`. Una palanca que no mueve métrica se
revierte y se reporta como dato.
