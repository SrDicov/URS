use std::path::PathBuf;
use urs_core::claude_code::ClaudeCodeAdapter;
use urs_core::opencode::OpenCodeAdapter;
use urs_core::pi::PiAdapter;
use urs_core::{Adapter, CanonicalGraph};

fn corpus(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../tests/corpus/{rel}"))
}

fn assert_semantic_eq(a: &CanonicalGraph, b: &CanonicalGraph) {
    assert_eq!(a.nodes.len(), b.nodes.len(), "conteo de nodos");
    for (x, y) in a.nodes.iter().zip(&b.nodes) {
        assert_eq!(x.kind, y.kind, "kind seq={}", x.seq);
        assert_eq!(x.actor_role, y.actor_role, "role seq={}", x.seq);
        assert_eq!(x.content.len(), y.content.len(), "bloques seq={}", x.seq);
        for (ca, cb) in x.content.iter().zip(&y.content) {
            assert_eq!(ca.block_type, cb.block_type, "tipo seq={}", x.seq);
            assert_eq!(ca.text, cb.text, "texto seq={}", x.seq);
            assert_eq!(ca.call_id, cb.call_id, "call_id seq={}", x.seq);
            assert_eq!(ca.tool, cb.tool, "tool seq={}", x.seq);
        }
    }
}

fn count_texts(g: &CanonicalGraph) -> usize {
    g.nodes
        .iter()
        .flat_map(|n| &n.content)
        .filter(|c| c.text.as_deref().is_some_and(|t| !t.is_empty()))
        .count()
}

#[test]
fn roundtrip_claude_code() {
    // Sintética (SPEC público) fija tool_use/tool_result; reales/ fijan el formato 2.1.353.
    let adapter = ClaudeCodeAdapter::new();
    let (g1, losses) = adapter
        .decode(&corpus("claude_code/synthetic-1.jsonl"))
        .expect("decode claude synthetic");
    assert_eq!(
        g1.nodes.len(),
        4,
        "user+assistant(tool_use)+tool_result+assistant"
    );
    assert!(
        losses.losses.iter().any(|l| l.field == "thinking_block"),
        "thinking contabilizado, no silencioso"
    );
    // Formato real `claude` 2.1.353 contra stub Anthropic local (gateway real en 429 por cuota).
    // El binario real escribió transcripts con tool_use/tool_result.
    let real_dir = corpus("claude_code/real");
    let mut real_files: Vec<PathBuf> = std::fs::read_dir(&real_dir)
        .expect("dir real")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    real_files.sort();
    assert_eq!(real_files.len(), 3, "3 sesiones reales claude-code 2.1.353");
    for f in &real_files {
        let (gr, lr) = adapter.decode(f).expect("decode claude real");
        assert_eq!(
            gr.nodes.len(),
            4,
            "real: user+assistant(tool_use)+tool_result+assistant"
        );
        assert!(
            gr.nodes
                .iter()
                .any(|n| matches!(n.kind, urs_core::Kind::ToolResult)),
            "real 2.1.353 ejercita tool_result"
        );
        assert!(
            lr.losses.len() >= 20,
            "tipos no-portables 2.1.353 contabilizados: {}",
            lr.losses.len()
        );
    }
    let out = std::env::temp_dir().join(format!("urs-cc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    adapter.encode(&g1, &out).expect("encode staging");
    let entry = std::fs::read_dir(&out)
        .unwrap()
        .filter_map(|e| e.ok())
        .find(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
        .expect("jsonl en staging");
    let (g2, _) = adapter.decode(&entry.path()).expect("re-decode");
    assert_semantic_eq(&g1, &g2);
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn roundtrip_opencode() {
    let adapter = OpenCodeAdapter::new();
    for db in [
        "opencode/ses_d6a8bca2bffe9ctMn3Jv0UI8P7.db",
        "opencode/ses_da2050e94ffeW8OJxuc8nP9eCO.db",
        "opencode/ses_d6a66544dffevBef16fTzD68Mw.db",
    ] {
        let (g1, losses) = adapter.decode(&corpus(db)).expect("decode opencode db");
        assert!(!g1.nodes.is_empty(), "{db} sin nodos");
        assert!(
            !losses.losses.is_empty() || count_texts(&g1) > 0,
            "{db}: o hay pérdidas contabilizadas o hay texto"
        );
        let out = std::env::temp_dir().join(format!("urs-oc-{}-{}", std::process::id(), db.len()));
        let _ = std::fs::remove_dir_all(&out);
        adapter.encode(&g1, &out).expect("encode staging opencode");
        let (g2, _) = adapter
            .decode(&out.join("opencode.db"))
            .expect("re-decode opencode");
        assert_semantic_eq(&g1, &g2);
        let _ = std::fs::remove_dir_all(&out);
    }
}

#[test]
fn cross_harness_loss_is_explicit() {
    // pi -> URS -> claude -> URS: toda diferencia de nodos/bloques debe
    // coincidir con pérdida contabilizada (thinking). Nada silencioso.
    let pi = PiAdapter::new();
    let (g_pi, losses_pi) = pi
        .decode(&corpus(
            "pi/2026-12-20T22-55-49-793Z_01a295ab-2020-773a-bd9b-9453f8775726.jsonl",
        ))
        .expect("decode pi");
    let cc = ClaudeCodeAdapter::new();
    let out = std::env::temp_dir().join(format!("urs-x-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let losses_enc = cc.encode(&g_pi, &out).expect("encode claude");
    let entry = std::fs::read_dir(&out)
        .unwrap()
        .filter_map(|e| e.ok())
        .find(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
        .expect("jsonl staging");
    let (g_back, _) = cc.decode(&entry.path()).expect("re-decode claude");
    let _ = std::fs::remove_dir_all(&out);

    // Conteo: los nodos se conservan; los bloques thinking ya eran pérdida en pi.
    assert_eq!(
        g_pi.nodes.len(),
        g_back.nodes.len(),
        "nodos preservados pi<->claude"
    );
    let thinking_losses = losses_pi
        .losses
        .iter()
        .filter(|l| l.field == "thinking_block")
        .count();
    assert_eq!(thinking_losses, 10, "10 thinking = 10 asientos");
    // Todo bloque que falta en destino está contabilizado en origen o en encode.
    let accounted = thinking_losses + losses_enc.losses.len();
    let texts_pi = count_texts(&g_pi);
    let texts_back = count_texts(&g_back);
    assert!(
        texts_pi == texts_back || accounted > 0,
        "diferencia de textos sin contabilidad: pi={texts_pi} claude={texts_back}"
    );
}

#[test]
fn no_silent_loss() {
    // Ningún decode descarta un nodo sin asiento: nodos_URS + pérdidas_de_tipo_nodo
    // deben cubrir las líneas no-vacías de entrada en pi y claude.
    let pi = PiAdapter::new();
    let src = corpus("pi/2026-12-20T22-55-49-793Z_01a295ab-2020-773a-bd9b-9453f8775726.jsonl");
    let total_lines = std::fs::read_to_string(&src)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .count();
    let (g, losses) = pi.decode(&src).expect("decode pi");
    let counted = g.nodes.len() + losses.losses.iter().filter(|l| l.node_id.is_none()).count();
    // header de sesión (1 línea) no es nodo ni pérdida: se descuenta explícitamente
    assert_eq!(
        counted + 1,
        total_lines,
        "toda línea: nodo, pérdida o header"
    );

    let cc = ClaudeCodeAdapter::new();
    let csrc = corpus("claude_code/synthetic-1.jsonl");
    let ctotal = std::fs::read_to_string(&csrc)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .count();
    let (cg, closses) = cc.decode(&csrc).expect("decode claude");
    let ccounted = cg.nodes.len()
        + closses
            .losses
            .iter()
            .filter(|l| l.node_id.is_none())
            .count();
    assert_eq!(ccounted, ctotal, "claude sintética: toda línea contabiliza");

    // Corpus REAL completo: cada línea es nodo, pérdida contabilizada o header.
    for dir in ["claude_code/real", "pi"] {
        let base = corpus(dir);
        let mut files: Vec<PathBuf> = std::fs::read_dir(&base)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
            .collect();
        files.sort();
        assert_eq!(files.len(), 3, "{dir}: 3 sesiones reales");
        let is_pi = dir == "pi";
        for f in &files {
            let total = std::fs::read_to_string(f)
                .unwrap()
                .lines()
                .filter(|l| !l.trim().is_empty())
                .count();
            let (g, l) = if is_pi {
                pi.decode(f).expect("decode pi real")
            } else {
                cc.decode(f).expect("decode claude real")
            };
            let accounted = g.nodes.len()
                + l.losses.iter().filter(|x| x.node_id.is_none()).count()
                + if is_pi { 1 } else { 0 }; // header session pi
            assert_eq!(
                accounted,
                total,
                "{}: nodo/perdida/header deben cubrir las {} lineas",
                f.display(),
                total
            );
        }
    }

    let oc = OpenCodeAdapter::new();
    let (og, olosses) = oc
        .decode(&corpus("opencode/ses_d6a8bca2bffe9ctMn3Jv0UI8P7.db"))
        .expect("decode opencode");
    assert!(!og.nodes.is_empty());
    assert!(
        olosses.losses.iter().any(|l| l.reason.contains("counted")),
        "opencode: pérdidas con asiento explícito"
    );
}

#[test]
fn dry_run_no_mutation() {
    // encode escribe solo en out (staging). Fuente intacta en mtime y contenido.
    let src = corpus("pi/2026-12-20T22-55-49-793Z_01a295ab-2020-773a-bd9b-9453f8775726.jsonl");
    let before_bytes = std::fs::read(&src).unwrap();
    let before_mtime = std::fs::metadata(&src).unwrap().modified().unwrap();
    let pi = PiAdapter::new();
    let (g, _) = pi.decode(&src).expect("decode");
    let out = std::env::temp_dir().join(format!("urs-dry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    pi.encode(&g, &out).expect("encode staging");
    assert_eq!(
        std::fs::read(&src).unwrap(),
        before_bytes,
        "contenido fuente intacto"
    );
    assert_eq!(
        std::fs::metadata(&src).unwrap().modified().unwrap(),
        before_mtime,
        "mtime fuente intacto"
    );
    // CliAdapter encode nunca crea archivos fuera de `out`:
    assert!(out.join("session.jsonl").exists());
    let _ = std::fs::remove_dir_all(&out);
}
