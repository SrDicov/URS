use std::path::PathBuf;
use std::process::exit;
use urs_core::antigravity::AntigravityAdapter;
use urs_core::claude_code::ClaudeCodeAdapter;
use urs_core::deepseek::DeepSeekAdapter;
use urs_core::fx::FxAdapter;
use urs_core::kilo::KiloAdapter;
use urs_core::opencode::OpenCodeAdapter;
use urs_core::pi::PiAdapter;
use urs_core::{Adapter, read_graph, write_graph};

const HELP: &str = "urs — Unified Resumable Session
uso:
  urs decode <pi|claude-code|opencode|kilo|fx|antigravity|deepseek> <session-path> --out <urs-dir>
  urs encode <pi|claude-code|opencode|kilo|fx|antigravity|deepseek> <urs-dir> --out <native-out> [--dry-run|--yes]
  urs inspect <urs-dir>
  urs --help
encode escribe solo en staging (--out). --yes reserva install futuro (Fase 2).
";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 || args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{HELP}");
        exit(if args.len() < 2 { 2 } else { 0 });
    }
    match args[1].as_str() {
        "decode" => {
            let harness = args.get(2).map(String::as_str).unwrap_or("");
            let src = args.get(3).map(PathBuf::from).unwrap_or_default();
            let out = flag_path(&args, "--out").unwrap_or_else(|| PathBuf::from(".urs-out"));
            let result: Result<
                (urs_core::CanonicalGraph, urs_core::LossAccounting),
                urs_core::UrsError,
            > = match harness {
                "pi" => PiAdapter::new().decode(&src),
                "claude-code" => ClaudeCodeAdapter::new().decode(&src),
                "opencode" => OpenCodeAdapter::new().decode(&src),
                "kilo" => KiloAdapter::new().decode(&src),
                "fx" => FxAdapter::new().decode(&src),
                "antigravity" => AntigravityAdapter::new().decode(&src),
                "deepseek" => DeepSeekAdapter::new().decode(&src),
                _ => {
                    eprintln!(
                        "harness no soportado en Fase 1: {harness} (pi|claude-code|opencode)"
                    );
                    exit(2);
                }
            };
            match result {
                Ok((graph, losses)) => {
                    let loss_count = losses.losses.len();
                    let _ = std::fs::create_dir_all(&out);
                    let manifest = serde_json::json!({
                        "urs_version": "1.0",
                        "source_harness": harness,
                        "source_session_path": src.display().to_string(),
                        "node_count": graph.nodes.len(),
                        "losses": losses.losses,
                    });
                    let _ = std::fs::write(
                        out.join("manifest.json"),
                        serde_json::to_string_pretty(&manifest).unwrap_or_default(),
                    );
                    match write_graph(&graph, &out.join("graph.jsonl")) {
                        Ok(()) => println!("nodes={} losses={loss_count}", graph.nodes.len()),
                        Err(e) => {
                            eprintln!("{e}");
                            exit(1);
                        }
                    }
                }
                Err(e) => {
                    eprintln!("{e}");
                    exit(1);
                }
            }
        }
        "encode" => {
            let harness = args.get(2).map(String::as_str).unwrap_or("");
            let urs_dir = args.get(3).map(PathBuf::from).unwrap_or_default();
            let out = flag_path(&args, "--out").unwrap_or_else(|| PathBuf::from(".urs-out/pi"));
            let dry = args.iter().any(|a| a == "--dry-run");
            let yes = args.iter().any(|a| a == "--yes");
            if !dry && !yes {
                eprintln!("encode exige --dry-run o --yes (Fase 1: solo staging)");
                exit(2);
            }
            let graph_path = urs_dir.join("graph.jsonl");
            match read_graph(&graph_path) {
                Ok(graph) => {
                    // ponytail: Fase 1 encode siempre a staging; install real = Fase 2 con backup+confirmación
                    let result = match harness {
                        "pi" => PiAdapter::new().encode(&graph, &out),
                        "claude-code" => ClaudeCodeAdapter::new().encode(&graph, &out),
                        "opencode" => OpenCodeAdapter::new().encode(&graph, &out),
                        "kilo" => KiloAdapter::new().encode(&graph, &out),
                        "fx" => FxAdapter::new().encode(&graph, &out),
                        "antigravity" => AntigravityAdapter::new().encode(&graph, &out),
                        "deepseek" => DeepSeekAdapter::new().encode(&graph, &out),
                        _ => {
                            eprintln!("harness no soportado en Fase 1: {harness}");
                            exit(2);
                        }
                    };
                    match result {
                        Ok(losses) => println!(
                            "encoded nodes={} losses={} out={}",
                            graph.nodes.len(),
                            losses.losses.len(),
                            out.display()
                        ),
                        Err(e) => {
                            eprintln!("{e}");
                            exit(1);
                        }
                    }
                }
                Err(e) => {
                    eprintln!("{e}");
                    exit(1);
                }
            }
        }
        "inspect" => {
            let dir = args.get(2).map(PathBuf::from).unwrap_or_default();
            match std::fs::read_to_string(dir.join("manifest.json")) {
                Ok(s) => println!("{s}"),
                Err(e) => {
                    eprintln!("{e}");
                    exit(1);
                }
            }
        }
        _ => {
            eprintln!("comando desconocido: {}", args[1]);
            exit(2);
        }
    }
}

fn flag_path(args: &[String], flag: &str) -> Option<PathBuf> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| PathBuf::from(&w[1]))
}
