#!/usr/bin/env python3
"""Redacta contenido privado del corpus real sin cambiar su estructura.

Uso: redact_corpus.py <repo-root>
Idempotente. Conserva claves estructurales (tipos, roles, herramientas, ids),
sustituye texto libre/argumentos/rutas por placeholders y elimina tablas SQLite
no usadas por los adaptadores. También limpia PII residual en docs/código.
"""
import json
import os
import re
import sqlite3
import subprocess
import sys

REDACTED = "[redacted]"
PATH_VALUE = "/workspace/project"

PRESERVE_KEYS = {
    "type", "kind", "role", "parentId", "parentUuid", "uuid", "id", "sessionId",
    "session_id", "thread_id", "turn_id", "root_turn_id", "call_id", "callID",
    "tool_call_id", "toolCallId", "tool_name", "toolName", "tool", "name",
    "status", "source", "subtype", "provenance", "created_at", "timestamp",
    "createdAt", "ts", "time", "step_index", "ordinal", "seq", "turn", "step",
    "version", "v", "model", "modelId", "modelID", "provider", "providerID",
    "providerId", "authType", "approvalMode", "surfaceOp", "isError", "is_error",
    "thought", "synthetic", "truncated_fields", "executionStatus", "errorType",
    "finish_reason", "stopReason", "rawStopReason", "thinkingLevel",
    "originator", "cli_version", "model_provider", "completeness",
    "argument_integrity", "userType", "isSidechain", "api", "entrypoint",
    "requestedModel", "toolResultScreened", "isCompactSummary", "tokens",
}

REDACT_KEYS = {
    "text", "thinking", "thinkingSignature", "output", "raw_content",
    "aggregated_output", "summary_text", "command", "cmd", "preview",
    "partial_text", "prompt", "title", "summary", "last_agent_message",
    "encrypted_content", "after_content", "previous_content", "toolSummary",
    "query", "questions", "steps", "CommandLine", "Content", "Path",
    "reasoning", "reasoning_content", "reasoning_details", "_compressed_summary",
    "system_prompt", "systemPrompt", "resultDisplay", "error", "patch", "diff",
    "addedLines", "removedLines", "messages", "message", "description",
    "oldText", "newText", "old_string", "new_string", "oldString", "newString",
    "content", "file_path", "filePath", "gitBranch", "cwd", "directory",
    "workspace", "root", "path", "display_name", "last_activity_description",
    "handoff_error", "compression_failure_error", "filename", "fileName",
    "repo_root", "git_repo_root", "new_path", "workingDirectory", "cliPrefix",
    "commit", "pr", "url",
}

DEEP_KEYS = {
    "arguments", "args", "input", "response", "sections", "toolUseResult",
    "display", "metadata", "partMetadata",
}

JSON_STR_KEYS = {"arguments", "arguments_json", "parts_json"}

PATH_KEYS = {
    "cwd", "directory", "workspace", "root", "path", "Path", "file_path",
    "filePath", "workingDirectory", "repo_root", "git_repo_root", "new_path",
    "changedDirectory", "old_path",
}

SQL_KEEP = {
    "session_v2", "session_message", "session_part",
    "session", "message", "part",
    "sessions", "messages", "system_prompts",
}
SQL_KEEP_COLS = {
    "id", "session_id", "message_id", "parent_id", "project_id", "role",
    "type", "tool", "tool_name", "tool_call_id", "tool_calls", "call_id",
    "status", "state", "model", "provider", "billing_provider", "source",
    "subtype", "slug", "version", "time_created", "time_updated", "timestamp",
    "started_at", "ended_at", "created_at", "seq", "ordinal", "sequence",
    "active", "compacted", "_compressed_summary", "chat_type", "session_key",
    "runtime_revision", "runtime_generation", "message_count", "tool_call_count",
    "model_config", "origin_json", "finish_reason", "token_count", "platform",
    "provenance", "auth_type", "approval_mode", "is_error", "isError",
}
SQL_PATH_COLS = {
    "cwd", "directory", "path", "owner_project_path", "git_repo_root",
    "workspace_id",
}
SQL_PLACEHOLDER_COLS = {
    "title", "display_name", "system_prompt", "content", "reasoning",
    "reasoning_content", "_compressed_summary", "api_content", "prompt",
    "last_activity_description", "handoff_error", "compression_failure_error",
    "summary_diffs", "metadata", "prompt", "description", "text",
}

URL_RE = re.compile(r"https?://[^\s\"'<>]+")
EMAIL_RE = re.compile(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}")
HOME_RE = re.compile(r"/(?:home|Users)/[A-Za-z0-9._-]+")
WINHOME_RE = re.compile(r"C:\\\\?Users\\\\?[^\\\"\s]+")
PHONE_RE = re.compile(r"(?<![A-Za-z0-9])58\d{9,10}(?![A-Za-z0-9])")
PII_SCAN_RE = re.compile(
    r"/home/[A-Za-z0-9._-]+|/Users/[A-Za-z0-9._-]+"
    r"|[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}"
    r"|(?<![A-Za-z0-9])58\d{9,10}(?![A-Za-z0-9])"
)


def scrub(s: str) -> str:
    if not s:
        return s
    s = URL_RE.sub("https://example.invalid", s)
    s = EMAIL_RE.sub("[email]", s)
    s = HOME_RE.sub("/home/user", s)
    s = WINHOME_RE.sub("C:\\\\Users\\\\user", s)
    s = PHONE_RE.sub("[phone]", s)
    return s


def deep_redact(obj):
    if isinstance(obj, dict):
        return {k: deep_redact(v) for k, v in obj.items()}
    if isinstance(obj, list):
        return [deep_redact(v) for v in obj]
    if isinstance(obj, str):
        return REDACTED if obj else obj
    return obj


def try_json(s: str):
    t = s.strip()
    if not t or t[0] not in "[{":
        return None
    try:
        return json.loads(t)
    except Exception:
        return None


def redact_str(s: str, key) -> str:
    if key in JSON_STR_KEYS:
        parsed = try_json(s)
        if parsed is not None:
            return json.dumps(deep_redact(parsed), ensure_ascii=False, separators=(",", ":"))
        return REDACTED
    if key in PATH_KEYS:
        return PATH_VALUE
    if key in REDACT_KEYS:
        return REDACTED if s != "" else s
    if s == "":
        return s
    if any(ch.isspace() for ch in s):
        return REDACTED
    if key in PRESERVE_KEYS:
        return REDACTED if len(s) > 128 else scrub(s)
    if len(s) > 80:
        return REDACTED
    return scrub(s)


def redact_json(obj, key=None):
    if isinstance(obj, dict):
        if key in DEEP_KEYS:
            return deep_redact(obj)
        return {k: redact_json(v, k) for k, v in obj.items()}
    if isinstance(obj, list):
        if key in DEEP_KEYS:
            return deep_redact(obj)
        return [redact_json(v, key) for v in obj]
    if isinstance(obj, str):
        return redact_str(obj, key)
    return obj


def sanitize_jsonl_text(text: str) -> str:
    out = []
    for line in text.splitlines():
        if not line.strip():
            continue
        try:
            v = json.loads(line)
            out.append(json.dumps(redact_json(v), ensure_ascii=False, separators=(",", ":")))
        except Exception:
            out.append(scrub(line))
    return "\n".join(out) + ("\n" if out else "")


def sanitize_jsonl(path: str):
    with open(path, "r", encoding="utf-8", errors="replace") as f:
        text = f.read()
    new = sanitize_jsonl_text(text)
    with open(path, "w", encoding="utf-8") as f:
        f.write(new)


def sanitize_zstd(path: str):
    raw = subprocess.run(["zstd", "-dc", path], check=True, capture_output=True).stdout
    text = raw.decode("utf-8", errors="replace")
    new = sanitize_jsonl_text(text)
    comp = subprocess.run(["zstd", "-q", "-c"], input=new.encode("utf-8"), check=True, capture_output=True).stdout
    with open(path, "wb") as f:
        f.write(comp)


def sanitize_sqlite(path: str):
    con = sqlite3.connect(path)
    dirty = False
    con.execute("PRAGMA foreign_keys=OFF")
    for typ in ("trigger", "view"):
        for (name,) in con.execute(
            "SELECT name FROM sqlite_master WHERE type=? AND name NOT LIKE 'sqlite_%'", (typ,)
        ).fetchall():
            con.execute(f'DROP {typ.upper()} IF EXISTS "{name}"')
            dirty = True
    meta = con.execute(
        "SELECT name, COALESCE(sql,'') FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'"
    ).fetchall()
    virtual = [n for n, sql in meta if sql.upper().startswith("CREATE VIRTUAL")]
    for t in virtual:
        if t not in SQL_KEEP:
            try:
                con.execute(f'DROP TABLE IF EXISTS "{t}"')
                dirty = True
            except sqlite3.Error:
                pass
    meta = con.execute(
        "SELECT name, COALESCE(sql,'') FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'"
    ).fetchall()
    tables = [n for n, _ in meta]
    for t in tables:
        if t not in SQL_KEEP:
            try:
                con.execute(f'DROP TABLE IF EXISTS "{t}"')
                dirty = True
            except sqlite3.Error:
                pass
    meta = con.execute(
        "SELECT name, COALESCE(sql,'') FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'"
    ).fetchall()
    tables = [n for n, _ in meta]
    for t in tables:
        if t not in SQL_KEEP:
            continue
        cols = [r[1] for r in con.execute(f'PRAGMA table_info("{t}")')]
        rows = con.execute(f'SELECT rowid, * FROM "{t}"').fetchall()
        for row in rows:
            rowid, vals = row[0], row[1:]
            updates, params = [], []
            for c, v in zip(cols, vals):
                if not isinstance(v, str) or v == "":
                    continue
                new = None
                if c in SQL_PLACEHOLDER_COLS:
                    new = REDACTED
                elif c in SQL_PATH_COLS:
                    new = PATH_VALUE
                else:
                    parsed = try_json(v)
                    if parsed is not None:
                        new = json.dumps(redact_json(parsed), ensure_ascii=False, separators=(",", ":"))
                    elif c in SQL_KEEP_COLS:
                        new = scrub(v)
                    elif "\n" in v or len(v) > 80 or (" " in v and len(v) > 20):
                        new = REDACTED
                    else:
                        new = scrub(v)
                if new is not None and new != v:
                    updates.append(f'"{c}"=?')
                    params.append(new)
            if updates:
                params.append(rowid)
                con.execute(f'UPDATE "{t}" SET {", ".join(updates)} WHERE rowid=?', params)
                dirty = True
    con.commit()
    if dirty:
        try:
            con.execute("PRAGMA journal_mode=DELETE")
            con.execute("VACUUM")
        except Exception:
            pass
    con.close()
    for side in ("-wal", "-shm"):
        if os.path.exists(path + side):
            os.remove(path + side)


def sanitize_corpus(root: str):
    base = os.path.join(root, "tests", "corpus")
    if not os.path.isdir(base):
        return
    for dirpath, _dirs, files in os.walk(base):
        for name in sorted(files):
            p = os.path.join(dirpath, name)
            if name.endswith(("-wal", "-shm")):
                if os.path.exists(p):
                    os.remove(p)
            elif name.endswith(".jsonl"):
                sanitize_jsonl(p)
            elif name.endswith(".json"):
                try:
                    with open(p, "r", encoding="utf-8", errors="replace") as f:
                        v = json.load(f)
                    with open(p, "w", encoding="utf-8") as f:
                        json.dump(redact_json(v), f, ensure_ascii=False, indent=2)
                        f.write("\n")
                except Exception:
                    pass
            elif name.endswith(".zstd"):
                sanitize_zstd(p)
            elif name.endswith(".db"):
                sanitize_sqlite(p)


TEXT_FILES = [
    "ENV.md", "audit_baseline.txt", "crates/urs-core/src/hermes.rs",
    "docs/GATES.md", "docs/STATUS.md", "docs/FUTURE.md",
]


def sanitize_text_files(root: str):
    for rel in TEXT_FILES:
        p = os.path.join(root, rel)
        if not os.path.isfile(p):
            continue
        with open(p, "r", encoding="utf-8", errors="replace") as f:
            text = f.read()
        lines = []
        for line in text.splitlines(keepends=True):
            lines.append(scrub(line) if PII_SCAN_RE.search(line) else line)
        new = "".join(lines)
        if new != text:
            with open(p, "w", encoding="utf-8") as f:
                f.write(new)


def main():
    if len(sys.argv) != 2:
        print("uso: redact_corpus.py <repo-root>", file=sys.stderr)
        sys.exit(2)
    root = sys.argv[1]
    sanitize_corpus(root)
    sanitize_text_files(root)


if __name__ == "__main__":
    main()
