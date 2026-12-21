use std::path::PathBuf;
use urs_core::Adapter;
use urs_core::plugin::PluginAdapter;

const MOCK: &str = r#"import sys, json
cmd = sys.argv[1]
if cmd == "harness_id":
    print(json.dumps({"ok": True, "harness_id": "mock"}))
elif cmd == "decode":
    data = open(sys.argv[2]).read()
    nodes = [{
        "node_id": "n1", "parent_id": None, "logical_parent_id": None, "seq": 0,
        "timestamp_unix_ms": 1, "kind": "user_message", "actor_role": "user",
        "content": [{"type": "text", "text": "plugin:" + data.strip()}],
        "usage": {"input_tokens":0,"output_tokens":0,"cache_read_tokens":0,"cache_write_tokens":0,"reasoning_tokens":0,"cost_usd":0.0},
        "stop_reason": None, "extensions": {}
    }]
    print(json.dumps({"ok": True, "graph": {"nodes": nodes}, "losses": {"losses": [{"node_id": None, "field": "mock", "reason": "contado"}]}}))
elif cmd == "encode":
    out = sys.argv[2]
    graph = json.load(sys.stdin)
    open(out + "/mock.txt", "w").write(str(len(graph["nodes"])))
    print(json.dumps({"ok": True, "losses": {"losses": [{"node_id": None, "field": "mock_encode", "reason": "contado"}]}}))
else:
    print(json.dumps({"ok": False, "error": "cmd desconocido"}))
"#;

#[test]
fn plugin_jsonrpc_roundtrip() {
    let dir: PathBuf = std::env::temp_dir().join(format!("urs-plugin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("tmpdir");
    let script = dir.join("mock_plugin.py");
    std::fs::write(&script, MOCK).expect("write mock");
    let manifest = dir.join("plugin.json");
    let cmd: Vec<String> = vec!["python3".into(), script.to_string_lossy().to_string()];
    std::fs::write(
        &manifest,
        serde_json::json!({"harness_id": "mock", "command": cmd}).to_string(),
    )
    .expect("write manifest");

    let adapter = PluginAdapter::from_manifest(&manifest).expect("cargar plugin");
    assert_eq!(adapter.harness_id(), "mock");

    let src = dir.join("input.txt");
    std::fs::write(&src, "hola").expect("src");
    let (graph, losses) = adapter.decode(&src).expect("decode plugin");
    assert_eq!(graph.nodes.len(), 1);
    assert!(losses.losses.iter().any(|l| l.field == "mock"));
    assert_eq!(
        graph.nodes[0].content[0].text.as_deref(),
        Some("plugin:hola")
    );

    let out = dir.join("out");
    std::fs::create_dir_all(&out).expect("out");
    let enc_losses = adapter.encode(&graph, &out).expect("encode plugin");
    assert!(enc_losses.losses.iter().any(|l| l.field == "mock_encode"));
    assert_eq!(
        std::fs::read_to_string(out.join("mock.txt")).expect("plugin escribio"),
        "1"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn plugin_bad_manifest_rejected() {
    let dir: PathBuf = std::env::temp_dir().join(format!("urs-plugin-bad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("tmpdir");
    let manifest = dir.join("plugin.json");
    std::fs::write(&manifest, r#"{"harness_id":"x","command":[]}"#).expect("manifest");
    assert!(PluginAdapter::from_manifest(&manifest).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
