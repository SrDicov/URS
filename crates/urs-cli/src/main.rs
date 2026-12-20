use std::path::PathBuf;
use std::process::exit;
use urs_core::pi::PiAdapter;
use urs_core::{Adapter, read_graph, write_graph};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("uso: urs <decode|encode|inspect> ...");
        exit(2);
    }
    let cmd = args[1].as_str();
    match cmd {
        "decode" => {
            // urs decode pi <session-path> --out <urs-dir>
            let harness = args.get(2).map(String::as_str).unwrap_or("");
            let src = args.get(3).map(PathBuf::from).unwrap_or_default();
            let out = flag_path(&args, "--out").unwrap_or_else(|| PathBuf::from(".urs-out"));
            if harness != "pi" {
                eprintln!("harness no soportado en Fase 1: {harness} (solo pi)");
                exit(2);
            }
            let adapter = PiAdapter::new();
            match adapter.decode(&src) {
                Ok((graph, losses)) => {
                    let _ = std::fs::create_dir_all(&out);
                    let manifest = serde_json::json!({
                        "urs_version": "1.0",
                        "source_harness": "pi",
                        "source_session_path": src.display().to_string(),
                        "node_count": graph.nodes.len(),
                        "losses": losses.losses,
                    });
                    let _ = std::fs::write(
                        out.join("manifest.json"),
                        serde_json::to_string_pretty(&manifest).unwrap_or_default(),
                    );
                    match write_graph(&graph, &out.join("graph.jsonl")) {
                        Ok(()) => println!(
                            "nodes={} losses={}",
                            graph.nodes.len(),
                            manifest["losses"].as_array().map(|a| a.len()).unwrap_or(0)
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
        "encode" => {
            // urs encode pi <urs-dir> --out <native-out> [--dry-run|--yes]
            let harness = args.get(2).map(String::as_str).unwrap_or("");
            let urs_dir = args.get(3).map(PathBuf::from).unwrap_or_default();
            let out = flag_path(&args, "--out").unwrap_or_else(|| PathBuf::from(".urs-out/pi"));
            let dry = args.iter().any(|a| a == "--dry-run");
            let yes = args.iter().any(|a| a == "--yes");
            if !dry && !yes {
                eprintln!("encode exige --dry-run o --yes (Fase 1: solo staging)");
                exit(2);
            }
            if harness != "pi" {
                eprintln!("harness no soportado en Fase 1: {harness} (solo pi)");
                exit(2);
            }
            // ponytail: Fase 1 encode siempre a staging; install real = Fase 2 con backup+confirmación
            let graph_path = urs_dir.join("graph.jsonl");
            match read_graph(&graph_path) {
                Ok(graph) => {
                    let adapter = PiAdapter::new();
                    match adapter.encode(&graph, &out) {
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
            let manifest = dir.join("manifest.json");
            match std::fs::read_to_string(&manifest) {
                Ok(s) => println!("{s}"),
                Err(e) => {
                    eprintln!("{e}");
                    exit(1);
                }
            }
        }
        _ => {
            eprintln!("comando desconocido: {cmd}");
            exit(2);
        }
    }
}

fn flag_path(args: &[String], flag: &str) -> Option<PathBuf> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| PathBuf::from(&w[1]))
}
