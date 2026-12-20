# STATUS (2026-12-20)

## Hecho

- `ENV.md`, `SPEC.md`, `README.md`, workspace `urs-core` + `urs-cli` compilan.
- `urs-core`: tipos canónicos, trait `Adapter`, IO JSONL con validación.
- Adaptador Pi v3 completo (decode+encode) sobre sesión real copiada a `tests/corpus/pi/`.
- `roundtrip_pi`, `no_silent_loss_thinking_counted`, `encode_never_writes_source` verdes.

## Bloqueos (requieren decisión/acción del usuario)

1. **Claude Code**: `claude` NOT_INSTALLED, `~/.claude/` inexistente, 0 transcripts en disco (incl. `/mnt/disk`). Sin eso no hay `adapter/claude_code` ni `roundtrip_claude_code` honestos. Acción: instalar `claude` CLI y/o proveer 1-3 `.jsonl` reales en `tests/corpus/claude_code/`.
2. **OpenCode**: la DB local (`opencode.db`, 613M) es esquema **v2** (`session_v2`), no v1 (`session`/`message`/`part`) que pide el prompt §3. El adaptador v1 no tiene corpus contra el que probarse. Acción: decidir si Fase 1 pasa a v2 o v2 va a Fase 2 según plan original.
3. **URS_Spec.md** no existe como archivo en el host; se usó la spec pegada en el chat anterior como referencia. Si hay archivo, copiarlo a `documents/`.

## Próxima acción

Proveer corpus Claude Code (o descartarlo de Fase 1) y confirmar si OpenCode va como v2 en Fase 1 o difiere a Fase 2.
