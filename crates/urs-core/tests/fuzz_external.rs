//! Fuzz determinista sin dependencias (L4) sobre los 10 parsers de input externo.
//!
//! Muta el corpus real y exige `Ok`/`Err` tipado, nunca panic. El numero de
//! iteraciones se controla con `URS_FUZZ_ITERS` (por defecto 128 para CI;
//! auditoria corre con 10000 por adaptador).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use urs_core::Adapter;
use urs_core::antigravity::AntigravityAdapter;
use urs_core::claude_code::ClaudeCodeAdapter;
use urs_core::codex::CodexAdapter;
use urs_core::deepseek::DeepSeekAdapter;
use urs_core::fx::FxAdapter;
use urs_core::hermes::HermesAdapter;
use urs_core::kilo::KiloAdapter;
use urs_core::mimo::MiMoAdapter;
use urs_core::opencode::OpenCodeAdapter;
use urs_core::pi::PiAdapter;
use urs_core::qwen::QwenAdapter;
use urs_core::zcode::ZCodeAdapter;

fn corpus(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../tests/corpus/{rel}"))
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

fn mutate(base: &[u8], rng: &mut Rng) -> Vec<u8> {
    let mut v = base.to_vec();
    match rng.below(8) {
        0 => {
            let n = rng.below(v.len() + 1);
            v.truncate(n);
        }
        1 => {
            if !v.is_empty() {
                let idx = rng.below(v.len());
                v[idx] ^= (rng.next() as u8) | 1;
            }
        }
        2 => {
            if !v.is_empty() {
                let i = rng.below(v.len());
                let maxn = (v.len() - i).min(64);
                let n = 1 + rng.below(maxn);
                v.drain(i..i + n);
            }
        }
        3 => {
            let i = rng.below(v.len() + 1);
            let n = rng.below(64);
            let filler: Vec<u8> = (0..n).map(|_| rng.next() as u8).collect();
            v.splice(i..i, filler);
        }
        4 => v.clear(),
        5 => {
            if !v.is_empty() {
                let i = rng.below(v.len());
                let n = (1 + rng.below(256)).min(v.len() - i);
                let dup = v[i..i + n].to_vec();
                let j = rng.below(v.len() + 1);
                v.splice(j..j, dup);
            }
        }
        6 => v.iter_mut().for_each(|b| *b = 0xFF),
        _ => {
            if !v.is_empty() {
                let i = rng.below(v.len());
                let n = (1 + rng.below(32)).min(v.len() - i);
                for b in &mut v[i..i + n] {
                    *b = rng.next() as u8;
                }
            }
        }
    }
    v
}

fn run_fuzz(adapter: &dyn Adapter, rel: &str, ext: &str, seed: u64) {
    assert!(seed != 0, "xorshift necesita semilla != 0");
    let base = std::fs::read(corpus(rel)).expect("leer corpus base");
    let iters: usize = std::env::var("URS_FUZZ_ITERS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(128);
    let dir = std::env::temp_dir().join(format!(
        "urs-fuzz-{}-{}",
        adapter.harness_id(),
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("tmp fuzz dir");
    let path = dir.join(format!("case.{ext}"));
    let mut rng = Rng(seed);
    let (mut ok, mut err) = (0usize, 0usize);
    for i in 0..iters {
        let bytes = mutate(&base, &mut rng);
        std::fs::write(&path, &bytes).expect("escribir caso");
        match catch_unwind(AssertUnwindSafe(|| adapter.decode(&path))) {
            Ok(Ok(_)) => ok += 1,
            Ok(Err(_)) => err += 1,
            Err(payload) => {
                let persist = corpus(&format!("fuzz/{}-{i}.{ext}", adapter.harness_id()));
                if let Some(parent) = persist.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(&persist, &bytes);
                let msg = payload
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "panic".into());
                panic!(
                    "PANIC en {} iter {i} (len {}): {msg}; repro en {}",
                    adapter.harness_id(),
                    bytes.len(),
                    persist.display()
                );
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    println!(
        "{}: {iters} iter, ok={ok} err={err} panic=0",
        adapter.harness_id()
    );
}

#[test]
fn fuzz_pi() {
    run_fuzz(
        &PiAdapter::new(),
        "pi/2026-12-20T22-55-49-793Z_01a295ab-2020-773a-bd9b-9453f8775726.jsonl",
        "jsonl",
        0x9E37_79B9_7F4A_7C15,
    );
}

#[test]
fn fuzz_claude_code() {
    run_fuzz(
        &ClaudeCodeAdapter::new(),
        "claude_code/real/29a7cac5-69b1-4cdb-9b5e-2b4cafe12a01.jsonl",
        "jsonl",
        0xD1B5_4A32_D192_ED03,
    );
}

#[test]
fn fuzz_antigravity() {
    run_fuzz(
        &AntigravityAdapter::new(),
        "antigravity/47ae68bb-b1ec-46b2-ac91-483f4d8f25bf/brain/47ae68bb-b1ec-46b2-ac91-483f4d8f25bf/.system_generated/logs/transcript.jsonl",
        "jsonl",
        0xA076_1D64_78BD_642F,
    );
}

#[test]
fn fuzz_opencode() {
    run_fuzz(
        &OpenCodeAdapter::new(),
        "opencode/ses_d6a66544dffevBef16fTzD68Mw.db",
        "db",
        0xE703_7ED1_A0B4_28DB,
    );
}

#[test]
fn fuzz_deepseek() {
    run_fuzz(
        &DeepSeekAdapter::new(),
        "deepseek/session-4410ca29/session.v4.jsonl.zstd",
        "zstd",
        0x8EBC_6AF0_9C88_C6E3,
    );
}

#[test]
fn fuzz_kilo() {
    run_fuzz(
        &KiloAdapter::new(),
        "kilo/kilo.db",
        "db",
        0x243F_6A88_85A3_08D3,
    );
}

#[test]
fn fuzz_fx() {
    run_fuzz(
        &FxAdapter::new(),
        "fx/log.jsonl",
        "jsonl",
        0x1319_8A2E_0370_7344,
    );
}

#[test]
fn fuzz_mimo() {
    run_fuzz(
        &MiMoAdapter::new(),
        "mimo/mimo.db",
        "db",
        0x325F_C71D_2B3E_4A91,
    );
}

#[test]
fn fuzz_zcode() {
    run_fuzz(
        &ZCodeAdapter::new(),
        "zcode/zcode.db",
        "db",
        0x6A3F_91C2_7D5B_4E08,
    );
}

#[test]
fn fuzz_hermes() {
    run_fuzz(
        &HermesAdapter::new(),
        "hermes/state.db",
        "db",
        0x44B1_8E27_C93A_5F60,
    );
}

#[test]
fn fuzz_codex() {
    run_fuzz(
        &CodexAdapter::new(),
        "codex/rollout.jsonl",
        "jsonl",
        0x5C3E_9A41_B2D7_6F08,
    );
}

#[test]
fn fuzz_qwen() {
    run_fuzz(
        &QwenAdapter::new(),
        "qwen/chat.jsonl",
        "jsonl",
        0x7D2A_4F63_E8B1_9C55,
    );
}
