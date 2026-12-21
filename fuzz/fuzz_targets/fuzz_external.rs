#![no_main]
use libfuzzer_sys::fuzz_target;
use std::path::PathBuf;
use urs_core::antigravity::AntigravityAdapter;
use urs_core::claude_code::ClaudeCodeAdapter;
use urs_core::deepseek::DeepSeekAdapter;
use urs_core::opencode::OpenCodeAdapter;
use urs_core::pi::PiAdapter;
use urs_core::{Adapter, UrsError};

fuzz_target!(|data: &[u8]| {
    if data.is_empty() {
        return;
    }
    let sel = data[0] % 5;
    let payload = &data[1..];
    let ext = match sel {
        0..=2 => "jsonl",
        3 => "db",
        _ => "zstd",
    };
    let path: PathBuf = std::env::temp_dir().join(format!(
        "urs-fuzz-libfuzzer-{}.{ext}",
        std::process::id()
    ));
    if std::fs::write(&path, payload).is_err() {
        return;
    }
    let adapter: &dyn Adapter = match sel {
        0 => &PiAdapter::new(),
        1 => &ClaudeCodeAdapter::new(),
        2 => &AntigravityAdapter::new(),
        3 => &OpenCodeAdapter::new(),
        _ => &DeepSeekAdapter::new(),
    };
    let _: Result<_, UrsError> = adapter.decode(&path);
});
