#![no_main]
use libfuzzer_sys::fuzz_target;
use std::path::PathBuf;
use urs_core::antigravity::AntigravityAdapter;
use urs_core::claude_code::ClaudeCodeAdapter;
use urs_core::codex::CodexAdapter;
use urs_core::deepseek::DeepSeekAdapter;
use urs_core::fx::FxAdapter;
use urs_core::kilo::KiloAdapter;
use urs_core::hermes::HermesAdapter;
use urs_core::mimo::MiMoAdapter;
use urs_core::qwen::QwenAdapter;
use urs_core::zcode::ZCodeAdapter;
use urs_core::opencode::OpenCodeAdapter;
use urs_core::pi::PiAdapter;
use urs_core::{Adapter, UrsError};

fuzz_target!(|data: &[u8]| {
    if data.is_empty() {
        return;
    }
    let sel = data[0] % 12;
    let payload = &data[1..];
    let ext = match sel {
        0..=2 | 9..=11 => "jsonl",
        3 => "db",
        4 => "zstd",
        5 => "db",
        6 => "db",
        7 => "db",
        8 => "db",
        _ => "jsonl",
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
        4 => &DeepSeekAdapter::new(),
        5 => &KiloAdapter::new(),
        6 => &MiMoAdapter::new(),
        7 => &ZCodeAdapter::new(),
        8 => &HermesAdapter::new(),
        9 => &FxAdapter::new(),
        10 => &CodexAdapter::new(),
        _ => &QwenAdapter::new(),
    };
    let _: Result<_, UrsError> = adapter.decode(&path);
});
