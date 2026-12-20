# ENV — inventario verificado (2026-12-20)

> Regla: cada fila se ejecutó. Sin salida real = `UNVERIFIED`, no se usa.

## 1. Skills invocables (host: OpenCode)

| Skill | Propósito | Útil Rust/tests/parsing/docs |
|---|---|---|
| rust-best-practices | Idiomático Rust: tipos, errores, traits, clippy | código Rust |
| rust-review | Revisión Rust priorizada con regla citada | revisión |
| rust-port | Portar a Rust idiomático con tests | código Rust |
| ponytail / ponytail-review / ponytail-audit | Lazy senior dev, revisión, auditoría | proceso |
| caveman / ultracave / megacave | Voz ultra-terse | respuestas |
| deep-research / web-search | Investigación web multi-fuente | docs/futuro |
| unslop-anything | UI genérica → nativa | no |
| customize-opencode | Config de opencode | no |
| rea-* / foundation-* / tear | Análisis, tool-design, CI audit | marginal |
| reverse-engineer-anything | Reverse engineering | parsing futuro (Antigravity/fx) |

Nota: `caveman ultra` cargó `ultracave` en esta sesión. La skill tool discrimina por ID exacto.

## 2. MCPs (OpenCode config: `~/.config/opencode/opencode.json`)

| Servidor | Estado | Uso |
|---|---|---|
| `engram` (local, `~/.local/bin/engram mcp --tools=agent`) | **único habilitado** | memoria persistente entre sesiones |
| `rea` | disabled | no usado |
| `browse` | disabled | no usado |
| `web-research` | disabled | no usado (sustituido por webfetch/websearch nativos) |
| `parallel` | disabled | no usado |
| `foundation` | disabled | no usado |

Filesystem/git/búsqueda/tests: tools nativas del host (`read`, `grep`, `glob`, `shell`, `subagent`). No MCP dedicado.

## 3. Subagentes

Existe tool `task` con tipos: `explore` (búsqueda read-only), `general` (multi-step), `deep-researcher`, `web-searcher`. Paralelizable sí (background por defecto). **No usado en Fase 0/1**: el único adaptador (Pi) se conoce de primera mano; delegar añadiría contexto sin reducir riesgo. Queda disponible para Fase 2.

## 4. Binarios (verificado con `command -v` + `--version`)

| Binario | Versión | Estado |
|---|---|---|
| cargo / rustc | 1.100.1 | OK |
| sqlite3 CLI | 3.55.0 | OK |
| zstd | 1.6.0 | OK (Fase 3) |
| git | 2.56.1 | OK (gh login: `Sr[redacted]`; email global sin fijar) |
| jq | jq-1.8.2 | OK |
| docker | 29.10.2 | OK (no usado en Fase 1) |
| opencode | v2.6.6 | OK — DB local es **v2** (`session_v2`/`session_message`/`session_part`), no v1 ver prompt §3 |
| pi | 1.10.0 | OK — sesión real disponible |
| kilo | 7.8.27 | OK (Fase 2) |
| fx | 0.0.20 | OK (Fase 3; `~/.fx/sessions/v2/` presente) |
| agy (Antigravity CLI) | 1.6.1 | OK (Fase 3) |
| claude | NOT_INSTALLED | **bloquea adaptador Claude Code en esta sesión** |
| dsh | NOT_INSTALLED | Fase 3 |
| hermes / qwen | NOT_INSTALLED | Fase 2 |

## 5. Sistema

- Void Linux, kernel 7.3.9_1, x86_64.
- RAM 16 GiB (MemTotal 16259296 kB), 4 núcleos, disco `/` 228G (80G libres, 63%).
- Docker presente, sin uso en Fase 1.
- `Proyectos` → symlink a `/mnt/disk/Proyectos`.

## 6. Planificación

No hay `TodoWrite` dedicado; se usa la lista de tareas de la sesión + este archivo + `docs/GATES.md`.

## 7. Corpus real verificado

| Harness | Sesiones reales | Ruta |
|---|---|---|
| Pi 1.10.0 | **1** (253K, 41 entradas: 1 session-header, 34 message, 2 model_change, 2 thinking_level_change, 2 thinking_level_change... censo: message=34) | copiada RO a `tests/corpus/pi/` |
| Claude Code | **0** (sin `~/.claude/`, sin binario) | bloqueado |
| OpenCode (v2 DB) | 420 sesiones / 59 132 mensajes en `opencode.db` (613M) | **no copiar**: DB viva; Fase 2 |

Censo Pi (python3, ejecutado): roles user=5, system=1, assistant=13, toolResult=15; bloques assistant: thinking×10, text×13, toolCall×15; thinking con `thinkingSignature` (provider state — Fase 3 por prompt).
