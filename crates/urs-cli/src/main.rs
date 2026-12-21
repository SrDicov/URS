mod mcp;

use std::path::PathBuf;
use std::process::exit;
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
use urs_core::plugin::PluginAdapter;
use urs_core::qwen::QwenAdapter;
use urs_core::zcode::ZCodeAdapter;
use urs_core::{Adapter, CanonicalGraph, LossAccounting, read_graph, write_graph};

const HELP: &str = "urs — Unified Resumable Session
uso:
  urs decode <pi|claude-code|codex|qwen|opencode|kilo|mimo|zcode|hermes|fx|antigravity|deepseek> <session-path> --out <urs-dir> [--redact-secrets] [--key-file F]
  urs encode <harness> <urs-dir> --out <native-out> [--dry-run|--yes] [--unredact] [--key-file F]
  urs inspect <urs-dir>
  urs unredact <urs-dir> --out <urs-dir-out> [--key-file F]
  urs install deepseek <staging-dir> --out <dsh-home> --yes
  urs plugin id|decode|encode <manifest.json> [source|urs-dir] --out <dir> [--dry-run|--yes]
  urs mcp serve
  urs --help
encode escribe solo en staging (--out). install exige --yes. Clave: URS_SECRET_KEY o --key-file.
";

fn emit_bundle(
    out: &std::path::Path,
    harness: &str,
    src: &std::path::Path,
    graph: &CanonicalGraph,
    losses: &LossAccounting,
) {
    let _ = std::fs::create_dir_all(out);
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
    if let Err(e) = write_graph(graph, &out.join("graph.jsonl")) {
        eprintln!("{e}");
        exit(1);
    }
}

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
                "codex" => CodexAdapter::new().decode(&src),
                "qwen" => QwenAdapter::new().decode(&src),
                "opencode" => OpenCodeAdapter::new().decode(&src),
                "kilo" => KiloAdapter::new().decode(&src),
                "mimo" => MiMoAdapter::new().decode(&src),
                "zcode" => ZCodeAdapter::new().decode(&src),
                "hermes" => HermesAdapter::new().decode(&src),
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
                Ok((mut graph, losses)) => {
                    let loss_count = losses.losses.len();
                    if args.iter().any(|a| a == "--redact-secrets") {
                        let key = match urs_core::secrets::load_key(
                            flag_path(&args, "--key-file").as_deref(),
                        ) {
                            Ok(k) => k,
                            Err(e) => {
                                eprintln!("{e}");
                                exit(1);
                            }
                        };
                        let map = match urs_core::secrets::redact_graph(&mut graph, &key) {
                            Ok(m) => m,
                            Err(e) => {
                                eprintln!("{e}");
                                exit(1);
                            }
                        };
                        let _ = std::fs::create_dir_all(&out);
                        if let Err(e) =
                            urs_core::secrets::save_map(&out.join("secrets.map.json"), &map)
                        {
                            eprintln!("{e}");
                            exit(1);
                        }
                    }
                    emit_bundle(&out, harness, &src, &graph, &losses);
                    println!("nodes={} losses={loss_count}", graph.nodes.len());
                }
                Err(e) => {
                    eprintln!("{e}");
                    exit(1);
                }
            }
        }
        "unredact" => {
            let dir = args.get(2).map(PathBuf::from).unwrap_or_default();
            let out =
                flag_path(&args, "--out").unwrap_or_else(|| PathBuf::from(".urs-out/unredacted"));
            let key = match urs_core::secrets::load_key(flag_path(&args, "--key-file").as_deref()) {
                Ok(k) => k,
                Err(e) => {
                    eprintln!("{e}");
                    exit(1);
                }
            };
            let map = match urs_core::secrets::load_map(&dir.join("secrets.map.json")) {
                Ok(m) => m,
                Err(e) => {
                    eprintln!("{e}");
                    exit(1);
                }
            };
            let mut graph = match read_graph(&dir.join("graph.jsonl")) {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("{e}");
                    exit(1);
                }
            };
            if let Err(e) = urs_core::secrets::unredact_graph(&mut graph, &key, &map) {
                eprintln!("{e}");
                exit(1);
            }
            let _ = std::fs::create_dir_all(&out);
            match write_graph(&graph, &out.join("graph.jsonl")) {
                Ok(()) => println!(
                    "unredacted nodes={} out={}",
                    graph.nodes.len(),
                    out.display()
                ),
                Err(e) => {
                    eprintln!("{e}");
                    exit(1);
                }
            }
        }
        "install" => {
            let harness = args.get(2).map(String::as_str).unwrap_or("");
            if harness != "deepseek" {
                eprintln!("install: solo deepseek (workspace.json) por ahora");
                exit(2);
            }
            let staging = args.get(3).map(PathBuf::from).unwrap_or_default();
            let home = flag_path(&args, "--out").unwrap_or_default();
            if home.as_os_str().is_empty() {
                eprintln!("install exige --out <dsh-home>");
                exit(2);
            }
            let yes = args.iter().any(|a| a == "--yes");
            match urs_core::deepseek::install_session(&staging, &home, yes) {
                Ok(()) => println!("installed deepseek into {}", home.display()),
                Err(e) => {
                    eprintln!("{e}");
                    exit(1);
                }
            }
        }
        "plugin" => {
            let sub = args.get(2).map(String::as_str).unwrap_or("");
            let manifest = args.get(3).map(PathBuf::from).unwrap_or_default();
            let adapter = match PluginAdapter::from_manifest(&manifest) {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("{e}");
                    exit(1);
                }
            };
            match sub {
                "id" => println!("{}", adapter.harness_id()),
                "decode" => {
                    let src = args.get(4).map(PathBuf::from).unwrap_or_default();
                    let out = flag_path(&args, "--out")
                        .unwrap_or_else(|| PathBuf::from(".urs-out/plugin"));
                    match adapter.decode(&src) {
                        Ok((graph, losses)) => {
                            emit_bundle(&out, adapter.harness_id(), &src, &graph, &losses);
                            println!("nodes={} losses={}", graph.nodes.len(), losses.losses.len());
                        }
                        Err(e) => {
                            eprintln!("{e}");
                            exit(1);
                        }
                    }
                }
                "encode" => {
                    let urs_dir = args.get(4).map(PathBuf::from).unwrap_or_default();
                    let out = flag_path(&args, "--out")
                        .unwrap_or_else(|| PathBuf::from(".urs-out/plugin-out"));
                    let dry = args.iter().any(|a| a == "--dry-run");
                    let yes = args.iter().any(|a| a == "--yes");
                    if !dry && !yes {
                        eprintln!("plugin encode exige --dry-run o --yes (staging)");
                        exit(2);
                    }
                    match read_graph(&urs_dir.join("graph.jsonl")) {
                        Ok(graph) => match adapter.encode(&graph, &out) {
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
                        },
                        Err(e) => {
                            eprintln!("{e}");
                            exit(1);
                        }
                    }
                }
                _ => {
                    eprintln!("uso: urs plugin id|decode|encode <manifest.json> ...");
                    exit(2);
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
                Ok(mut graph) => {
                    if args.iter().any(|a| a == "--unredact") {
                        let key = match urs_core::secrets::load_key(
                            flag_path(&args, "--key-file").as_deref(),
                        ) {
                            Ok(k) => k,
                            Err(e) => {
                                eprintln!("{e}");
                                exit(1);
                            }
                        };
                        let map =
                            match urs_core::secrets::load_map(&urs_dir.join("secrets.map.json")) {
                                Ok(m) => m,
                                Err(e) => {
                                    eprintln!("{e}");
                                    exit(1);
                                }
                            };
                        if let Err(e) = urs_core::secrets::unredact_graph(&mut graph, &key, &map) {
                            eprintln!("{e}");
                            exit(1);
                        }
                    }
                    // ponytail: Fase 1 encode siempre a staging; install real = Fase 2 con backup+confirmación
                    let result = match harness {
                        "pi" => PiAdapter::new().encode(&graph, &out),
                        "claude-code" => ClaudeCodeAdapter::new().encode(&graph, &out),
                        "codex" => CodexAdapter::new().encode(&graph, &out),
                        "qwen" => QwenAdapter::new().encode(&graph, &out),
                        "opencode" => OpenCodeAdapter::new().encode(&graph, &out),
                        "kilo" => KiloAdapter::new().encode(&graph, &out),
                        "mimo" => MiMoAdapter::new().encode(&graph, &out),
                        "zcode" => ZCodeAdapter::new().encode(&graph, &out),
                        "hermes" => HermesAdapter::new().encode(&graph, &out),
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
        "mcp" => {
            if args.get(2).map(String::as_str) != Some("serve") {
                eprintln!("uso: urs mcp serve");
                exit(2);
            }
            if let Err(e) = mcp::serve() {
                eprintln!("mcp: {e}");
                exit(1);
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
