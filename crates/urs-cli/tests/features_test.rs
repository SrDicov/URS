use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_urs-cli")
}

fn corpus(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../tests/corpus/{rel}"))
}

fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("urs-cli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).expect("tmpdir");
    p
}

fn run(args: &[&str], envs: &[(&str, &str)]) -> std::process::Output {
    let mut c = Command::new(bin());
    c.args(args);
    for (k, v) in envs {
        c.env(k, v);
    }
    c.output().expect("spawn urs-cli")
}

#[test]
fn secrets_cli_redact_unredact() {
    let dir = tmp("secrets");
    let src = dir.join("s.jsonl");
    std::fs::write(
        &src,
        "{\"type\":\"session\",\"version\":3,\"id\":\"s1\",\"timestamp\":\"2026-12-20T00:00:00.000Z\",\"cwd\":\"/tmp\"}\n\
         {\"type\":\"message\",\"id\":\"m1\",\"parentId\":null,\"timestamp\":\"2026-12-20T00:00:01.000Z\",\"message\":{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"token sk-abcdefgh12345678\"}]}}\n",
    )
    .expect("fixture pi");
    let red = dir.join("red");
    let out = run(
        &[
            "decode",
            "pi",
            src.to_str().unwrap(),
            "--out",
            red.to_str().unwrap(),
            "--redact-secrets",
        ],
        &[("URS_SECRET_KEY", "clave-test")],
    );
    assert!(
        out.status.success(),
        "decode redact: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let graph = std::fs::read_to_string(red.join("graph.jsonl")).expect("graph");
    assert!(
        !graph.contains("sk-abcdefgh12345678"),
        "secreto ausente del grafo"
    );
    assert!(graph.contains("{{urs-secret:"), "token presente: {graph}");
    assert!(
        red.join("secrets.map.json").exists(),
        "mapa cifrado escrito"
    );

    let back = dir.join("back");
    let out = run(
        &[
            "unredact",
            red.to_str().unwrap(),
            "--out",
            back.to_str().unwrap(),
        ],
        &[("URS_SECRET_KEY", "clave-test")],
    );
    assert!(
        out.status.success(),
        "unredact: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let graph2 = std::fs::read_to_string(back.join("graph.jsonl")).expect("graph back");
    assert!(graph2.contains("sk-abcdefgh12345678"), "secreto restaurado");

    // clave incorrecta -> error, sin restaurar
    let bad = dir.join("bad");
    let out = run(
        &[
            "unredact",
            red.to_str().unwrap(),
            "--out",
            bad.to_str().unwrap(),
        ],
        &[("URS_SECRET_KEY", "clave-mala")],
    );
    assert!(!out.status.success(), "clave incorrecta debe fallar");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn deepseek_install_cli_requires_yes() {
    let dir = tmp("dsh");
    let bundle = dir.join("bundle");
    let dec = run(
        &[
            "decode",
            "deepseek",
            corpus("deepseek/session-4410ca29/session.v4.jsonl.zstd")
                .to_str()
                .unwrap(),
            "--out",
            bundle.to_str().unwrap(),
        ],
        &[],
    );
    assert!(
        dec.status.success(),
        "decode: {}",
        String::from_utf8_lossy(&dec.stderr)
    );
    let staging = dir.join("staging");
    let enc = run(
        &[
            "encode",
            "deepseek",
            bundle.to_str().unwrap(),
            "--out",
            staging.to_str().unwrap(),
            "--yes",
        ],
        &[],
    );
    assert!(
        enc.status.success(),
        "encode: {}",
        String::from_utf8_lossy(&enc.stderr)
    );
    assert!(
        staging.join("workspace.json").exists(),
        "workspace.json en staging"
    );

    let home = dir.join("dsh-home");
    let no = run(
        &[
            "install",
            "deepseek",
            staging.to_str().unwrap(),
            "--out",
            home.to_str().unwrap(),
        ],
        &[],
    );
    assert!(!no.status.success(), "install sin --yes debe fallar");
    assert!(!home.exists(), "sin --yes no toca disco");
    let yes = run(
        &[
            "install",
            "deepseek",
            staging.to_str().unwrap(),
            "--out",
            home.to_str().unwrap(),
            "--yes",
        ],
        &[],
    );
    assert!(
        yes.status.success(),
        "install --yes: {}",
        String::from_utf8_lossy(&yes.stderr)
    );
    assert!(
        home.join("storages").join("workspace.json").exists(),
        "workspace.json instalado"
    );
    let key = std::fs::read_dir(home.join("sessions"))
        .expect("sessions dir")
        .filter_map(|e| e.ok())
        .next()
        .expect("project key");
    let sess = std::fs::read_dir(key.path())
        .expect("key dir")
        .filter_map(|e| e.ok())
        .next()
        .expect("session dir");
    assert!(sess.path().join("session.v4.jsonl.zstd").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

const MOCK: &str = r#"import sys, json
cmd = sys.argv[1]
if cmd == "harness_id":
    print(json.dumps({"ok": True, "harness_id": "mock"}))
elif cmd == "decode":
    print(json.dumps({"ok": True, "graph": {"nodes": []}, "losses": {"losses": [{"node_id": None, "field": "mock", "reason": "contado"}]}}))
elif cmd == "encode":
    out = sys.argv[2]
    graph = json.load(sys.stdin)
    open(out + "/mock.txt", "w").write(str(len(graph["nodes"])))
    print(json.dumps({"ok": True, "losses": {"losses": []}}))
"#;

#[test]
fn plugin_cli_id_decode_encode() {
    let dir = tmp("plugin");
    let script = dir.join("mock.py");
    std::fs::write(&script, MOCK).expect("mock");
    let manifest = dir.join("plugin.json");
    std::fs::write(
        &manifest,
        serde_json::json!({"harness_id": "mock", "command": ["python3", script.to_string_lossy()]})
            .to_string(),
    )
    .expect("manifest");
    let m = manifest.to_str().unwrap();

    let id = run(&["plugin", "id", m], &[]);
    assert!(id.status.success());
    assert_eq!(String::from_utf8_lossy(&id.stdout).trim(), "mock");

    let src = dir.join("in.txt");
    std::fs::write(&src, "x").expect("src");
    let outdir = dir.join("bundle");
    let d = run(
        &[
            "plugin",
            "decode",
            m,
            src.to_str().unwrap(),
            "--out",
            outdir.to_str().unwrap(),
        ],
        &[],
    );
    assert!(
        d.status.success(),
        "plugin decode: {}",
        String::from_utf8_lossy(&d.stderr)
    );
    assert!(Path::new(&outdir.join("graph.jsonl")).exists());

    let enc_out = dir.join("enc");
    std::fs::create_dir_all(&enc_out).expect("enc dir");
    let e = run(
        &[
            "plugin",
            "encode",
            m,
            outdir.to_str().unwrap(),
            "--out",
            enc_out.to_str().unwrap(),
            "--dry-run",
        ],
        &[],
    );
    assert!(
        e.status.success(),
        "plugin encode: {}",
        String::from_utf8_lossy(&e.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(enc_out.join("mock.txt")).expect("mock out"),
        "0"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
