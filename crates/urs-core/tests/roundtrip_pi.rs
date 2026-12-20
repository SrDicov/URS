use std::path::PathBuf;
use urs_core::Adapter;
use urs_core::pi::PiAdapter;

fn corpus() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
        "../../tests/corpus/pi/2026-12-20T22-55-49-793Z_01a295ab-2020-773a-bd9b-9453f8775726.jsonl",
    )
}

#[test]
fn roundtrip_pi() {
    let adapter = PiAdapter::new();
    let (g1, losses1) = adapter.decode(&corpus()).expect("decode corpus");
    assert!(g1.nodes.len() >= 30, "nodos={}", g1.nodes.len());
    assert!(
        !losses1.losses.is_empty(),
        "thinking/meta deben contabilizarse"
    );

    let out = std::env::temp_dir().join(format!("urs-rt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let losses2 = adapter.encode(&g1, &out).expect("encode staging");
    let _ = losses2;
    let (g2, _) = adapter
        .decode(&out.join("session.jsonl"))
        .expect("re-decode");

    assert_eq!(g1.nodes.len(), g2.nodes.len(), "conteo de nodos");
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

#[test]
fn no_silent_loss_thinking_counted() {
    let adapter = PiAdapter::new();
    let (_, losses) = adapter.decode(&corpus()).expect("decode");
    let thinking = losses
        .losses
        .iter()
        .filter(|l| l.field == "thinking_block")
        .count();
    assert_eq!(thinking, 10, "10 bloques thinking en el corpus real");
}

#[test]
fn encode_never_writes_source() {
    let src = corpus();
    let before = std::fs::metadata(&src).and_then(|m| m.modified()).unwrap();
    let adapter = PiAdapter::new();
    let (g, _) = adapter.decode(&src).expect("decode");
    let out = std::env::temp_dir().join(format!("urs-nomut-{}", std::process::id()));
    let _ = adapter.encode(&g, &out);
    let after = std::fs::metadata(&src).and_then(|m| m.modified()).unwrap();
    assert_eq!(before, after, "decode/encode no mutan la fuente");
    let _ = std::fs::remove_dir_all(&out);
}
