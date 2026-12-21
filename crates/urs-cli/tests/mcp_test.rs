//! Test de integración del servidor MCP stdio: proceso real + tuberías.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn run(lines: &[&str]) -> (Vec<serde_json::Value>, std::process::ExitStatus) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_urs-cli"))
        .args(["mcp", "serve"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn urs mcp serve");
    {
        let mut stdin = child.stdin.take().expect("stdin");
        for line in lines {
            writeln!(stdin, "{line}").expect("write");
        }
    }
    let out = BufReader::new(child.stdout.take().expect("stdout"))
        .lines()
        .map(|l| {
            let l = l.expect("leer stdout");
            serde_json::from_str(&l).unwrap_or_else(|e| panic!("respuesta no JSON: {e}: {l}"))
        })
        .collect::<Vec<_>>();
    let status = child.wait().expect("wait");
    (out, status)
}

#[test]
fn mcp_stdio_roundtrip_and_clean_exit() {
    let (responses, status) = run(&[
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"no es json"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list","arguments":{}}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"inspect","arguments":{"urs_dir":"/nonexistent"}}}"#,
    ]);
    assert!(
        status.success(),
        "el proceso debe salir limpio en EOF: {status}"
    );

    // la notificación no responde: 5 respuestas (incluye el error de parseo)
    assert_eq!(responses.len(), 5, "{responses:?}");
    let by = |id: i64| {
        responses
            .iter()
            .find(|r| r["id"] == serde_json::json!(id))
            .unwrap_or_else(|| panic!("sin respuesta para id {id}: {responses:?}"))
    };

    let init = by(1);
    assert_eq!(init["result"]["serverInfo"]["name"], "urs");
    assert!(init["result"]["protocolVersion"].is_string());
    assert!(init["result"]["capabilities"]["tools"].is_object());

    let tools = by(2);
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for want in ["list", "inspect", "decode", "encode-staging"] {
        assert!(names.contains(&want), "falta {want} en {names:?}");
    }

    let parsed_err = responses
        .iter()
        .find(|r| r["id"].is_null())
        .expect("respuesta de error de parseo");
    assert_eq!(parsed_err["error"]["code"], -32700);

    let list = by(3);
    assert_eq!(list["result"]["isError"], false);
    let text = list["result"]["content"][0]["text"].as_str().expect("text");
    let payload: serde_json::Value = serde_json::from_str(text).expect("payload JSON");
    assert_eq!(payload["harnesses"].as_array().map(Vec::len), Some(10));

    let insp = by(4);
    assert_eq!(
        insp["result"]["isError"], true,
        "inspect inexistente = error de tool"
    );
}
