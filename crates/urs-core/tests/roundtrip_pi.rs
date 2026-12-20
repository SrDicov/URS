use std::path::PathBuf;
use urs_core::Adapter;
use urs_core::pi::PiAdapter;

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/pi")
}

fn corpus_files() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(corpus_dir())
        .expect("corpus pi dir")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    v.sort();
    assert_eq!(v.len(), 3, "esperadas 3 sesiones reales pi, hay: {v:?}");
    v
}

#[test]
fn roundtrip_pi() {
    let adapter = PiAdapter::new();
    for src in corpus_files() {
        let (g1, _losses1) = adapter.decode(&src).expect("decode corpus");
        assert!(!g1.nodes.is_empty(), "sin nodos: {}", src.display());

        let out = std::env::temp_dir().join(format!(
            "urs-rt-{}-{}",
            std::process::id(),
            src.file_name().unwrap().to_string_lossy()
        ));
        let _ = std::fs::remove_dir_all(&out);
        adapter.encode(&g1, &out).expect("encode staging");
        let (g2, _) = adapter
            .decode(&out.join("session.jsonl"))
            .expect("re-decode");

        assert_eq!(
            g1.nodes.len(),
            g2.nodes.len(),
            "conteo de nodos {}",
            src.display()
        );
        for (a, b) in g1.nodes.iter().zip(&g2.nodes) {
            assert_eq!(a.kind, b.kind, "kind seq={}", a.seq);
            assert_eq!(a.actor_role, b.actor_role, "role seq={}", a.seq);
            assert_eq!(a.content.len(), b.content.len(), "bloques seq={}", a.seq);
            for (ca, cb) in a.content.iter().zip(&b.content) {
                assert_eq!(ca.block_type, cb.block_type, "tipo seq={}", a.seq);
                assert_eq!(ca.text, cb.text, "texto seq={}", a.seq);
                assert_eq!(ca.call_id, cb.call_id, "call_id seq={}", a.seq);
                assert_eq!(ca.tool, cb.tool, "tool seq={}", a.seq);
            }
        }
        let _ = std::fs::remove_dir_all(&out);
    }
}

#[test]
fn no_silent_loss_thinking_counted() {
    let adapter = PiAdapter::new();
    // Sesión grande original (253K): 10 bloques thinking con firma = 10 asientos.
    let big =
        corpus_dir().join("2026-12-20T22-55-49-793Z_01a295ab-2020-773a-bd9b-9453f8775726.jsonl");
    let (_, losses) = adapter.decode(&big).expect("decode");
    let thinking = losses
        .losses
        .iter()
        .filter(|l| l.field == "thinking_block")
        .count();
    assert_eq!(thinking, 10, "10 bloques thinking en el corpus real");
}

#[test]
fn encode_never_writes_source() {
    let adapter = PiAdapter::new();
    for src in corpus_files() {
        let before = std::fs::metadata(&src).and_then(|m| m.modified()).unwrap();
        let (g, _) = adapter.decode(&src).expect("decode");
        let out = std::env::temp_dir().join(format!(
            "urs-nomut-{}-{}",
            std::process::id(),
            src.file_name().unwrap().to_string_lossy()
        ));
        let _ = adapter.encode(&g, &out);
        let after = std::fs::metadata(&src).and_then(|m| m.modified()).unwrap();
        assert_eq!(before, after, "decode/encode no mutan la fuente");
        let _ = std::fs::remove_dir_all(&out);
    }
}
