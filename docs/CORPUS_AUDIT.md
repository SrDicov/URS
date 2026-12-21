# Auditoría y redacción del corpus — 2026-12-21

## Motivo

El repo es público. `tests/corpus/` contiene sesiones reales generadas por los
harnesses, y parte del corpus provenía de sesiones del host del autor: llevaba
rutas de usuario, nombre de usuario, teléfonos, nombres de empresas/clientes,
un endpoint privado y prosa completa de conversaciones y argumentos de tools.
Es información personal/de terceros y no debe publicarse, aunque los tests la
usen como formato real.

## Decisión

Redacción en sitio, sin inventar fixtures: se conserva la estructura real de
cada formato (claves, tipos, roles, nombres de tools, ids, secuencias, conteos
de nodos/bloques y cabeceras) y se sustituye **todo** texto libre, argumento,
ruta, título y metadato de contenido por placeholders (`[redacted]`,
`/workspace/project`, `[email]`, `[phone]`).

- Script idempotente: `scripts/redact_corpus.py` (`python3 scripts/redact_corpus.py .`).
- JSONL/JSON: redacción recursiva por clave; interpreta `arguments`/`arguments_json`/`parts_json`
  como JSON y redacta solo sus valores; cualquier cadena con espacios o >80
  caracteres se redacta; se hacen `scrub` de PII en cadenas estructurales.
- Zstd (DSH): descomprimir, redactar JSONL, recomprimir.
- SQLite (`opencode`, `kilo`, `mimo`, `zcode`, `hermes`): se conservan solo las
  tablas que leen los adaptadores; se eliminan tablas auxiliares con copias de
  texto (FTS/búsqueda/historial) y se redactan las columnas de contenido con
  `VACUUM`; se eliminan `*.db-wal`/`*.db-shm` (sidecars vacíos o regenerables).
- Docs/código con rutas o datos privados (`ENV.md`, `audit_baseline.txt`,
  `docs/GATES.md`, `docs/STATUS.md`, comentario de `hermes.rs`) se limpiaron.

Tamaño del corpus: ~7,2 MB → ~1,3 MB.

## Reproducir

```bash
python3 scripts/redact_corpus.py .
```

## Historial de git

Los commits anteriores a esta auditoría ya estaban publicados con el corpus sin
redactar. Se reescribió el historial con el mismo script en `git filter-branch
--tree-filter` (sobre todas las revisiones), se eliminaron refs originales y se
hizo force-push a `main`; el historial público no contiene los blobs antiguos.

## Verificación (proof bar)

- Escaneo de todos los archivos versionados (texto y binario) con patrones de
  usuario/rutas/emails/teléfonos/empresas/endpoint: solo quedan placeholders
  (`/home/user`, `[redacted]`, `[email]`, etc.); 0 datos reales.
- Escaneo de todas las cadenas JSON restantes: 0 cadenas con prosa/espacios.
- `tests/corpus/` ya no contiene `*.db-wal`/`*.db-shm`.
- `cargo test --workspace`: 50 pass / 0 fail; `cargo fmt --check`, `clippy -D
  warnings`, `cargo audit`, `cargo deny check` verdes.
- No se conservan copias locales de los blobs originales tras `gc`.
