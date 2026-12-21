//! Parseo adversarial: datos externos rotos -> error tipado, nunca panic/unwrap.

use std::io::Write;
use urs_core::claude_code::ClaudeCodeAdapter;
use urs_core::opencode::OpenCodeAdapter;
use urs_core::pi::PiAdapter;
use urs_core::{Adapter, UrsError};

fn tmpfile(name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("urs-adv-{name}-{}", std::process::id()));
    let mut f = std::fs::File::create(&p).unwrap();
    f.write_all(bytes).unwrap();
    p
}

#[test]
fn truncated_and_malformed_jsonl_errors_are_typed() {
    let cases: Vec<(&str, &[u8])> = vec![
        ("empty", b""),
        ("blank", b"\n\n"),
        ("truncated", b"{\"type\":\"message\",\"id\":\"ab"),
        ("garbage", b"esto no es json\n"),
        ("no-message-field", b"{\"type\":\"message\",\"id\":\"x\"}\n"),
        ("array-line", b"[1,2,3]\n"),
    ];
    for (name, bytes) in cases {
        let p = tmpfile(name, bytes);
        for r in [
            format!(
                "{:?}",
                PiAdapter::new().decode(&p).map(|(g, _)| g.nodes.len())
            ),
            format!(
                "{:?}",
                ClaudeCodeAdapter::new()
                    .decode(&p)
                    .map(|(g, _)| g.nodes.len())
            ),
        ] {
            // Err esperado en todos excepto empty/blank (grafo vacio valido).
            if name == "empty" || name == "blank" {
                assert!(r.contains("Ok(0)"), "{name}: {r}");
            } else if name == "no-message-field" || name == "array-line" {
                // pi: cuenta como perdida no-portable (Ok). claude: Err(Schema).
                // Ambos validos; lo prohibido es panic o descarte silencioso.
                assert!(r.contains("Ok(0)") || r.contains("Err"), "{name}: {r}");
            } else {
                assert!(r.contains("Err"), "{name}: {r}");
            }
        }
        let _ = std::fs::remove_file(&p);
    }
}

#[test]
fn opencode_missing_db_is_typed_error() {
    let ghost = std::env::temp_dir().join("urs-adv-noexiste-xyz.db");
    let _ = std::fs::remove_file(&ghost);
    let r = OpenCodeAdapter::new().decode(&ghost);
    assert!(matches!(r, Err(UrsError::Schema { .. })));
}

#[test]
fn antigravity_multibyte_timestamp_no_panic() {
    // Regresion L3 (fuzz iter 4527): 'ó' ocupa bytes 7..9 y el slice [8..10]
    // caia a mitad de char UTF-8 -> panic en parse_iso_ms (antes del fix).
    use urs_core::antigravity::AntigravityAdapter;
    let line = r#"{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","created_at":"1234567ó123456789012","content":"<USER_REQUEST>\nhola\n</USER_REQUEST>"}"#;
    let p = tmpfile("ag-multibyte", format!("{line}\n").as_bytes());
    let r = AntigravityAdapter::new().decode(&p);
    let _ = std::fs::remove_file(&p);
    assert!(
        r.is_ok(),
        "timestamp UTF-8 multibyte debe dar Ok/Err tipado, nunca panic: {r:?}"
    );
}

#[test]
fn huge_line_does_not_panic() {
    // 8 MiB en una sola linea invalida: error tipado o vacio, nunca panic.
    let mut bytes = vec![b'{'; 8 * 1024 * 1024];
    bytes.extend_from_slice(b"\n");
    let p = tmpfile("huge", &bytes);
    let r = PiAdapter::new().decode(&p);
    assert!(r.is_err(), "linea gigante basura debe ser Err");
    let _ = std::fs::remove_file(&p);
}
