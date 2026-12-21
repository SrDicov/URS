//! Test aislado (proceso propio): un zstd falso que cuelga debe ser matado
//! al vencer el plazo y devolver UrsError::Schema, sin bloquear el decode.

use urs_core::deepseek::DeepSeekAdapter;
use urs_core::{Adapter, UrsError};

#[test]
fn zstd_timeout_kills_hanging_process() {
    let pid = std::process::id();
    let script = std::env::temp_dir().join(format!("urs-fake-zstd-{pid}.sh"));
    std::fs::write(&script, "#!/bin/sh\nexec sleep 60\n").expect("write fake zstd");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("chmod fake zstd");
    }
    let input = std::env::temp_dir().join(format!("urs-fake-zstd-in-{pid}.zstd"));
    std::fs::write(&input, b"cualquier cosa").expect("write input");

    // SAFETY: binario de test con un solo test; no hay concurrencia sobre el env.
    unsafe {
        std::env::set_var("URS_ZSTD_BIN", &script);
        std::env::set_var("URS_ZSTD_TIMEOUT_MS", "300");
    }
    let t0 = std::time::Instant::now();
    let r = DeepSeekAdapter::new().decode(&input);
    let elapsed = t0.elapsed();
    let _ = std::fs::remove_file(&script);
    let _ = std::fs::remove_file(&input);

    assert!(
        elapsed < std::time::Duration::from_secs(10),
        "el proceso colgado debe morir al timeout, no esperar 60s (elapsed={elapsed:?})"
    );
    match r {
        Err(UrsError::Schema { field: "zstd", msg }) => {
            assert!(msg.contains("timeout"), "msg debe nombrar timeout: {msg}");
        }
        other => panic!("esperado Schema timeout, got: {other:?}"),
    }
}
