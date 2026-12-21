//! Test aislado (proceso propio): un zstd falso que inunda stdout debe ser
//! cortado por el tope de salida y devolver UrsError::Schema, no OOM.

use urs_core::deepseek::DeepSeekAdapter;
use urs_core::{Adapter, UrsError};

#[test]
fn zstd_output_cap_kills_flood() {
    let pid = std::process::id();
    let script = std::env::temp_dir().join(format!("urs-fake-zstd-flood-{pid}.sh"));
    std::fs::write(&script, "#!/bin/sh\nhead -c 8192 /dev/zero\n").expect("write fake zstd");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("chmod fake zstd");
    }
    let input = std::env::temp_dir().join(format!("urs-fake-zstd-flood-in-{pid}.zstd"));
    std::fs::write(&input, b"cualquier cosa").expect("write input");

    // SAFETY: binario de test con un solo test; no hay concurrencia sobre el env.
    unsafe {
        std::env::set_var("URS_ZSTD_BIN", &script);
        std::env::set_var("URS_ZSTD_MAX_OUT", "1024");
        std::env::set_var("URS_ZSTD_TIMEOUT_MS", "5000");
    }
    let r = DeepSeekAdapter::new().decode(&input);
    let _ = std::fs::remove_file(&script);
    let _ = std::fs::remove_file(&input);

    match r {
        Err(UrsError::Schema { field: "zstd", msg }) => {
            assert!(msg.contains("excede tope"), "msg debe nombrar tope: {msg}");
        }
        other => panic!("esperado Schema de tope, got: {other:?}"),
    }
}
