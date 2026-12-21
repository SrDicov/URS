use std::path::PathBuf;
use urs_core::antigravity::AntigravityAdapter;
use urs_core::codex::CodexAdapter;
use urs_core::deepseek::DeepSeekAdapter;
use urs_core::hermes::HermesAdapter;
use urs_core::mimo::MiMoAdapter;
use urs_core::opencode::OpenCodeAdapter;
use urs_core::qwen::QwenAdapter;
use urs_core::zcode::ZCodeAdapter;
use urs_core::{Adapter, CanonicalGraph, Kind};

fn corpus(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../tests/corpus/{rel}"))
}

fn ag_transcript() -> PathBuf {
    corpus(
        "antigravity/47ae68bb-b1ec-46b2-ac91-483f4d8f25bf/brain/47ae68bb-b1ec-46b2-ac91-483f4d8f25bf/.system_generated/logs/transcript.jsonl",
    )
}

fn assert_semantic_eq(a: &CanonicalGraph, b: &CanonicalGraph, ctx: &str) {
    assert_eq!(a.nodes.len(), b.nodes.len(), "{ctx}: conteo");
    for (x, y) in a.nodes.iter().zip(&b.nodes) {
        assert_eq!(x.kind, y.kind, "{ctx}: kind seq={}", x.seq);
        assert_eq!(x.actor_role, y.actor_role, "{ctx}: role seq={}", x.seq);
        assert_eq!(
            x.content.len(),
            y.content.len(),
            "{ctx}: bloques seq={}",
            x.seq
        );
        for (ca, cb) in x.content.iter().zip(&y.content) {
            assert_eq!(ca.block_type, cb.block_type, "{ctx}: tipo seq={}", x.seq);
            assert_eq!(ca.text, cb.text, "{ctx}: texto seq={}", x.seq);
            assert_eq!(ca.call_id, cb.call_id, "{ctx}: call_id seq={}", x.seq);
            assert_eq!(ca.tool, cb.tool, "{ctx}: tool seq={}", x.seq);
        }
    }
}

fn first_dir(p: &std::path::Path) -> std::path::PathBuf {
    std::fs::read_dir(p)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|x| x.is_dir())
        .expect("subdir")
}

fn tmpdir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("urs-x3-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    p
}

#[test]
fn roundtrip_antigravity() {
    let a = AntigravityAdapter::new();
    let (g1, losses) = a.decode(&ag_transcript()).expect("decode antigravity real");
    assert_eq!(g1.nodes.len(), 117, "117 nodos desde transcript real");
    assert!(!losses.losses.is_empty(), "thinking/GENERIC deben contarse");
    assert!(
        losses.losses.iter().any(|l| l.field.contains("thinking")),
        "pensamiento Gemini contado, no silencioso"
    );
    let out = tmpdir("ag");
    a.encode(&g1, &out).expect("encode staging");
    let (g2, _) = a.decode(&out.join("transcript.jsonl")).expect("re-decode");
    assert_semantic_eq(&g1, &g2, "antigravity intra");
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn roundtrip_deepseek() {
    let d = DeepSeekAdapter::new();
    let src = corpus("deepseek/session-4410ca29/session.v4.jsonl.zstd");
    let (g1, losses) = d.decode(&src).expect("decode deepseek real");
    assert!(!g1.nodes.is_empty(), "nodos reales");
    assert!(!losses.losses.is_empty(), "eventos de control contados");
    let out = tmpdir("ds");
    d.encode(&g1, &out).expect("encode staging");
    let staged = first_dir(&out);
    let sess = first_dir(&staged);
    let file = sess.join("session.v4.jsonl.zstd");
    assert!(file.exists(), "artefacto zstd en staging");
    let (g2, _) = d.decode(&file).expect("re-decode deepseek");
    // El system inicial fijo de encode no estaba en el corpus real: g2 tiene 1 nodo extra.
    assert_eq!(
        g2.nodes.len(),
        g1.nodes.len() + 1,
        "deepseek: conteo (+system fijo)"
    );
    assert_eq!(
        g2.nodes[0].actor_role, "system",
        "primer nodo = system fijo de encode"
    );
    assert_semantic_eq(
        &CanonicalGraph {
            nodes: g2.nodes[1..].to_vec(),
        },
        &g1,
        "deepseek intra (sin system fijo)",
    );
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn cross_antigravity_opencode_deepseek() {
    // A -> URS -> B -> URS para los tres pares pedidos, con perdida explicita.
    let ag = AntigravityAdapter::new();
    let oc = OpenCodeAdapter::new();
    let ds = DeepSeekAdapter::new();

    let (g_ag, losses_ag) = ag.decode(&ag_transcript()).expect("decode ag");
    assert_eq!(g_ag.nodes.len(), 117);

    // antigravity -> opencode -> antigravity
    // OpenCode degrada actor_role=system a assistant; eso se cuenta en encode
    // y el test cruzado exige equivalencia de nodos/textos, no de ese rol.
    let out1 = tmpdir("ag-oc");
    let losses_oc_enc = oc.encode(&g_ag, &out1).expect("oc encode");
    assert!(
        losses_oc_enc
            .losses
            .iter()
            .any(|l| l.field == "actor_role=system"),
        "degradacion system->assistant contada en opencode encode"
    );
    let (g_oc, _) = oc.decode(&out1.join("opencode.db")).expect("oc decode");
    assert_eq!(g_oc.nodes.len(), g_ag.nodes.len(), "ag->oc conserva nodos");
    let out2 = tmpdir("oc-ag");
    let _ = ag.encode(&g_oc, &out2).expect("ag encode");
    let (g_back, _) = ag
        .decode(&out2.join("transcript.jsonl"))
        .expect("ag decode");
    assert_eq!(g_back.nodes.len(), g_ag.nodes.len(), "ag->oc->ag: nodos");
    for (x, y) in g_ag.nodes.iter().zip(&g_back.nodes) {
        assert_eq!(x.kind, y.kind, "ag->oc->ag kind seq={}", x.seq);
        assert_eq!(
            x.content.len(),
            y.content.len(),
            "ag->oc->ag bloques seq={}",
            x.seq
        );
        for (ca, cb) in x.content.iter().zip(&y.content) {
            assert_eq!(ca.text, cb.text, "ag->oc->ag texto seq={}", x.seq);
        }
        if x.actor_role != "system" {
            assert_eq!(x.actor_role, y.actor_role, "ag->oc->ag role seq={}", x.seq);
        }
    }

    // opencode -> antigravity (desde corpus opencode real)
    let (g_oc_src, _) = oc
        .decode(&corpus("opencode/ses_d6a8bca2bffe9ctMn3Jv0UI8P7.db"))
        .expect("decode oc src");
    let out3 = tmpdir("oc-ag2");
    let _ = ag.encode(&g_oc_src, &out3).expect("ag encode desde oc");
    let (g_ag2, _) = ag
        .decode(&out3.join("transcript.jsonl"))
        .expect("ag decode 2");
    assert_eq!(
        g_ag2.nodes.len(),
        g_oc_src.nodes.len(),
        "oc->ag conserva nodos"
    );

    // antigravity -> deepseek -> antigravity (system fijo de deepseek se cuenta como diferencia)
    let out4 = tmpdir("ag-ds");
    let losses_ds_enc = ds.encode(&g_ag, &out4).expect("ds encode");
    let staged = first_dir(&out4);
    let sess = first_dir(&staged);
    let (g_ds, _) = ds
        .decode(&sess.join("session.v4.jsonl.zstd"))
        .expect("ds decode");
    assert_eq!(
        g_ds.nodes.len(),
        g_ag.nodes.len() + 1,
        "ag->ds: +system fijo"
    );
    // deepseek -> antigravity conserva todos menos el system fijo sintetico
    let out5 = tmpdir("ds-ag");
    let mut ds_nodes = g_ds.nodes[1..].to_vec();
    for (i, n) in ds_nodes.iter_mut().enumerate() {
        n.seq = i as u64;
        if i == 0 {
            n.parent_id = None;
        }
    }
    let _ = ag
        .encode(&CanonicalGraph { nodes: ds_nodes }, &out5)
        .expect("ag encode desde ds");
    let (g_ag3, _) = ag
        .decode(&out5.join("transcript.jsonl"))
        .expect("ag decode 3");
    assert_eq!(
        g_ag3.nodes.len(),
        g_ag.nodes.len(),
        "ag->ds->ag conserva nodos"
    );

    // deepseek -> opencode
    let (g_ds_src, _) = ds
        .decode(&corpus("deepseek/session-4410ca29/session.v4.jsonl.zstd"))
        .expect("decode ds src");
    let out6 = tmpdir("ds-oc");
    let _ = oc.encode(&g_ds_src, &out6).expect("oc encode desde ds");
    let (g_oc2, _) = oc.decode(&out6.join("opencode.db")).expect("oc decode 2");
    assert_eq!(
        g_oc2.nodes.len(),
        g_ds_src.nodes.len(),
        "ds->oc conserva nodos"
    );

    // Toda perdida de thinking/provider-state esta contabilizada en origen o en encode.
    let accounted = losses_ag.losses.len() + losses_ds_enc.losses.len();
    assert!(accounted >= 20, "perdidas explicitas ag/ds: {accounted}");
    for d in [&out1, &out2, &out3, &out4, &out5, &out6] {
        let _ = std::fs::remove_dir_all(d);
    }
    let _ = Kind::Reasoning; // 5 kinds siguen siendo el contrato
}

#[test]
fn antigravity_and_deepseek_encode_never_mutate_source() {
    let ag_src = ag_transcript();
    let before = std::fs::read(&ag_src).unwrap();
    let mtime = std::fs::metadata(&ag_src).unwrap().modified().unwrap();
    let ag = AntigravityAdapter::new();
    let (g, _) = ag.decode(&ag_src).unwrap();
    let out = tmpdir("ag-nomut");
    ag.encode(&g, &out).unwrap();
    assert_eq!(std::fs::read(&ag_src).unwrap(), before);
    assert_eq!(
        std::fs::metadata(&ag_src).unwrap().modified().unwrap(),
        mtime
    );
    let _ = std::fs::remove_dir_all(&out);

    let ds_src = corpus("deepseek/session-4410ca29/session.v4.jsonl.zstd");
    let before = std::fs::read(&ds_src).unwrap();
    let ds = DeepSeekAdapter::new();
    let (g, _) = ds.decode(&ds_src).unwrap();
    let out = tmpdir("ds-nomut");
    ds.encode(&g, &out).unwrap();
    assert_eq!(
        std::fs::read(&ds_src).unwrap(),
        before,
        "fuente .zstd intacta"
    );
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn deepseek_encode_structure_valid_v4() {
    // Estructura v4 verificable: header version 4, seq contiguo, turn/step balanceados.
    let ds = DeepSeekAdapter::new();
    let src = corpus("deepseek/session-4410ca29/session.v4.jsonl.zstd");
    let (g1, _) = ds.decode(&src).unwrap();
    let out = tmpdir("ds-v4");
    ds.encode(&g1, &out).unwrap();
    let staged = first_dir(&out);
    let sess = first_dir(&staged);
    let file = sess.join("session.v4.jsonl.zstd");
    let mut cmd = std::process::Command::new("zstd");
    cmd.args(["-dc"]).arg(&file);
    let output = cmd.output().expect("zstd -dc");
    assert!(output.status.success(), "zstd -dc debe salir 0");
    let text = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let header: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(header["type"], "session");
    assert_eq!(header["version"], 4);
    let mut expected = 0i64;
    for line in &lines[1..] {
        let e: serde_json::Value = serde_json::from_str(line).unwrap();
        if let Some(s) = e.get("seq").and_then(|s| s.as_i64()) {
            assert_eq!(s, expected, "seq contiguo");
            expected += 1;
        }
    }
    // DSH valida que el primer frame zstd sea exactamente la linea header.
    let bytes = std::fs::read(&file).unwrap();
    let mut offsets = Vec::new();
    let mut i = 0;
    while let Some(pos) = bytes[i..]
        .windows(4)
        .position(|w| w == [0x28, 0xb5, 0x2f, 0xfd])
    {
        offsets.push(i + pos);
        i += pos + 4;
    }
    assert!(
        offsets.len() >= 2,
        "header en frame zstd propio: {offsets:?}"
    );
    let frame0 = &bytes[offsets[0]..offsets[1]];
    let mut child = std::process::Command::new("zstd")
        .args(["-dc"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("zstd frame0");
    use std::io::Write;
    child.stdin.take().unwrap().write_all(frame0).unwrap();
    let out0 = child.wait_with_output().unwrap();
    assert!(out0.status.success());
    let t0 = String::from_utf8_lossy(&out0.stdout);
    assert_eq!(t0.lines().count(), 1, "frame 0 = solo header");
    assert!(t0.starts_with("{\""), "header json: {t0}");
    assert!(lines.last().unwrap().contains("session/end-seed"));
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn antigravity_multibyte_timestamp_no_panic() {
    // Regresion L3 (fuzz iter 4527): 'ó' ocupa bytes 7..9; el slice [8..10]
    // caia a mitad de char UTF-8 -> panic en parse_iso_ms antes del fix.
    let line = r#"{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","created_at":"1234567ó123456789012","content":"<USER_REQUEST>\nhola\n</USER_REQUEST>"}"#;
    let p = std::env::temp_dir().join(format!("urs-x3-multibyte-{}.jsonl", std::process::id()));
    std::fs::write(&p, format!("{line}\n")).expect("write repro");
    let r = AntigravityAdapter::new().decode(&p);
    let _ = std::fs::remove_file(&p);
    assert!(
        r.is_ok(),
        "timestamp UTF-8 multibyte debe dar Ok tipado, nunca panic: {r:?}"
    );
}

#[test]
fn roundtrip_kilo() {
    let src = corpus("kilo/kilo.db");
    let (g1, losses) = urs_core::kilo::KiloAdapter::new()
        .decode(&src)
        .expect("decode kilo");
    assert_eq!(g1.nodes.len(), 16, "sesion real de 16 mensajes");
    assert!(
        !losses.losses.is_empty(),
        "reasoning/partes no portables contados"
    );

    let out = std::env::temp_dir().join(format!("urs-x3-kilo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    urs_core::kilo::KiloAdapter::new()
        .encode(&g1, &out)
        .expect("encode kilo staging");
    let (g2, _) = urs_core::kilo::KiloAdapter::new()
        .decode(&out.join("kilo.db"))
        .expect("decode kilo roundtrip");
    let _ = std::fs::remove_dir_all(&out);
    assert_semantic_eq(&g1, &g2, "kilo");
}

#[test]
fn roundtrip_fx() {
    let src = corpus("fx/log.jsonl");
    let a = urs_core::fx::FxAdapter::new();
    let (g1, losses) = a.decode(&src).expect("decode fx real");
    assert!(g1.nodes.len() > 50, "sesion real fx con turnos y tools");
    assert!(
        g1.nodes
            .iter()
            .any(|n| n.kind == Kind::ToolCall && !n.content.is_empty()),
        "tool_call presente"
    );
    assert!(
        losses.losses.iter().any(|l| l.field.contains("model_call")),
        "eventos no portables contados, no silenciosos"
    );

    let out = tmpdir("fx");
    a.encode(&g1, &out).expect("encode fx staging");
    let (g2, _) = a.decode(&out.join("log.jsonl")).expect("re-decode fx");
    let _ = std::fs::remove_dir_all(&out);
    assert_semantic_eq(&g1, &g2, "fx");
}

#[test]
fn dsh_schema_v4_and_install() {
    let d = DeepSeekAdapter::new();
    let src = corpus("deepseek/session-4410ca29/session.v4.jsonl.zstd");
    let (g1, _) = d.decode(&src).expect("decode deepseek real");

    let out = tmpdir("dsh-install");
    d.encode(&g1, &out).expect("encode staging");
    let ws_text =
        std::fs::read_to_string(out.join("workspace.json")).expect("workspace.json staging");
    let ws: serde_json::Value = serde_json::from_str(&ws_text).expect("workspace json");
    assert_eq!(ws["unit"]["name"], "workspace");
    assert_eq!(ws["unit"]["version"], 2);
    let ws_map = ws["tables"]["workspaces"]
        .as_object()
        .expect("workspaces obj");
    let (ws_id, entry) = ws_map.iter().next().expect("workspace entry");
    let sid = entry["sessionIds"][0]
        .as_str()
        .expect("sessionId")
        .to_string();
    assert_eq!(
        entry["createdAt"].as_str().map(|s| s.ends_with('Z')),
        Some(true)
    );
    let key_dir = first_dir(&out);
    let file = key_dir.join(&sid).join("session.v4.jsonl.zstd");
    urs_core::deepseek::validate_v4_file(&file).expect("schema v4 valido en staging");

    // Negativos del validador sobre un v4 minimo.
    let hdr = r#"{"type":"session","version":4,"id":"s","createdAt":0,"cwd":"."}"#;
    let sys = r#"{"type":"system/message","seq":0,"time":0,"data":{},"surfaceOp":"append"}"#;
    let end = r#"{"type":"session/end-seed","seq":1,"time":0,"data":{}}"#;
    assert!(urs_core::deepseek::validate_v4(&format!("{hdr}\n{sys}\n{end}\n")).is_ok());
    assert!(
        urs_core::deepseek::validate_v4(&format!(
            "{hdr}\n{}\n{end}\n",
            r#"{"type":"system/message","seq":0,"time":0,"data":{}}"#
        ))
        .is_err(),
        "sin surfaceOp debe fallar"
    );
    assert!(
        urs_core::deepseek::validate_v4(&format!(
            "{hdr}\n{}\n{end}\n",
            r#"{"type":"system/message","seq":5,"time":0,"data":{},"surfaceOp":"append"}"#
        ))
        .is_err(),
        "seq no contiguo debe fallar"
    );
    assert!(
        urs_core::deepseek::validate_v4(&format!("{hdr}\n{sys}\n")).is_err(),
        "sin session/end-seed debe fallar"
    );
    assert!(
        urs_core::deepseek::validate_v4(&format!(
            "{}\n{sys}\n{end}\n",
            r#"{"type":"session","version":3,"id":"s","createdAt":0,"cwd":"."}"#
        ))
        .is_err(),
        "version != 4 debe fallar"
    );

    // Install: sin --yes no toca disco; con --yes instala y re-decodes.
    let home = tmpdir("dsh-home");
    assert!(
        urs_core::deepseek::install_session(&out, &home, false).is_err(),
        "install sin --yes debe rechazar"
    );
    assert!(
        !home.join("storages").join("workspace.json").exists(),
        "sin --yes no escribe"
    );
    urs_core::deepseek::install_session(&out, &home, true).expect("install con --yes");
    let installed = home
        .join("sessions")
        .join(first_dir(&out).file_name().expect("key name"))
        .join(&sid)
        .join("session.v4.jsonl.zstd");
    urs_core::deepseek::validate_v4_file(&installed).expect("instalada valida v4");
    let installed_ws: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(home.join("storages").join("workspace.json"))
            .expect("workspace.json instalado"),
    )
    .expect("json instalado");
    assert_eq!(installed_ws["unit"]["version"], 2);
    assert_eq!(installed_ws["global"]["workspaceIds"][0], ws_id.as_str());
    assert_eq!(
        installed_ws["tables"]["workspaces"][ws_id.as_str()]["sessionIds"][0],
        sid.as_str()
    );
    let (g2, _) = d.decode(&installed).expect("re-decode instalada");
    assert_eq!(
        g2.nodes.len(),
        g1.nodes.len() + 1,
        "system fijo + nodos reales"
    );
    // Re-install idempotente: no duplica sessionIds ni workspaces.
    urs_core::deepseek::install_session(&out, &home, true).expect("re-install");
    let again: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(home.join("storages").join("workspace.json"))
            .expect("workspace.json reinstalado"),
    )
    .expect("json reinstalado");
    assert_eq!(
        again["global"]["workspaceIds"].as_array().map(|a| a.len()),
        Some(1)
    );
    assert_eq!(
        again["tables"]["workspaces"][ws_id.as_str()]["sessionIds"]
            .as_array()
            .map(|a| a.len()),
        Some(1)
    );
    let _ = std::fs::remove_dir_all(&out);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn roundtrip_mimo() {
    let m = MiMoAdapter::new();
    let src = corpus("mimo/mimo.db");
    let (g1, losses) = m.decode(&src).expect("decode mimo real");
    assert!(!g1.nodes.is_empty(), "nodos reales mimo");
    assert!(
        losses.losses.iter().any(|l| l.field == "reasoning_block"),
        "reasoning contado"
    );
    assert!(
        g1.nodes
            .iter()
            .flat_map(|n| n.content.iter())
            .any(|c| c.block_type == "tool_call" && c.tool.as_deref() == Some("read")),
        "tool_call read real presente"
    );
    let out = tmpdir("mimo");
    m.encode(&g1, &out).expect("encode mimo staging");
    let db = out.join("mimo.db");
    assert!(db.exists(), "mimo.db en staging");
    let (g2, _l2) = m.decode(&db).expect("re-decode mimo");
    assert_semantic_eq(&g1, &g2, "mimo roundtrip");
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn roundtrip_zcode() {
    let z = ZCodeAdapter::new();
    let src = corpus("zcode/zcode.db");
    let (g1, losses) = z.decode(&src).expect("decode zcode real");
    assert!(!g1.nodes.is_empty(), "nodos reales zcode");
    assert!(
        losses.losses.iter().any(|l| l.field == "reasoning_block"),
        "reasoning contado"
    );
    assert!(
        g1.nodes
            .iter()
            .flat_map(|n| n.content.iter())
            .any(|c| c.block_type == "tool_call" && c.tool.as_deref() == Some("Read")),
        "tool_call Read real presente"
    );
    let out = tmpdir("zcode");
    z.encode(&g1, &out).expect("encode zcode staging");
    let db = out.join("zcode.db");
    assert!(db.exists(), "zcode.db en staging");
    let (g2, _l2) = z.decode(&db).expect("re-decode zcode");
    assert_semantic_eq(&g1, &g2, "zcode roundtrip");
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn roundtrip_hermes() {
    let h = HermesAdapter::new();
    let src = corpus("hermes/state.db");
    let (g1, losses) = h.decode(&src).expect("decode hermes real");
    assert!(!g1.nodes.is_empty(), "nodos reales hermes");
    assert!(
        g1.nodes.iter().any(|n| n.kind == Kind::ToolResult),
        "tool_result real presente"
    );
    assert!(
        g1.nodes
            .iter()
            .flat_map(|n| n.content.iter())
            .any(|c| c.block_type == "tool_call" && c.tool.as_deref() == Some("read_file")),
        "tool_call read_file real presente"
    );
    assert!(
        !losses.losses.is_empty(),
        "metadata de sesion/reasoning contado"
    );
    let out = tmpdir("hermes");
    h.encode(&g1, &out).expect("encode hermes staging");
    let db = out.join("state.db");
    assert!(db.exists(), "state.db en staging");
    let (g2, _l2) = h.decode(&db).expect("re-decode hermes");
    assert_semantic_eq(&g1, &g2, "hermes roundtrip");
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn roundtrip_codex() {
    let c = CodexAdapter::new();
    let src = corpus("codex/rollout.jsonl");
    let (g1, losses) = c.decode(&src).expect("decode codex real");
    assert!(!g1.nodes.is_empty(), "nodos reales codex");
    assert!(
        g1.nodes.iter().any(|n| n.kind == Kind::Reasoning),
        "reasoning real presente"
    );
    assert!(
        g1.nodes
            .iter()
            .flat_map(|n| n.content.iter())
            .any(|b| b.block_type == "tool_call" && b.tool.as_deref() == Some("shell")),
        "tool_call real presente"
    );
    assert!(
        g1.nodes.iter().any(|n| n.kind == Kind::ToolResult),
        "tool_result real presente"
    );
    assert!(
        losses.losses.iter().any(|l| l.field.contains("event_msg")),
        "event_msg no portable contado"
    );
    let out = tmpdir("codex");
    c.encode(&g1, &out).expect("encode codex staging");
    let file = out.join("rollout.jsonl");
    assert!(file.exists(), "rollout.jsonl en staging");
    let (g2, _) = c.decode(&file).expect("re-decode codex");
    let _ = std::fs::remove_dir_all(&out);
    assert_semantic_eq(&g1, &g2, "codex roundtrip");
}

#[test]
fn roundtrip_qwen() {
    let q = QwenAdapter::new();
    let src = corpus("qwen/chat.jsonl");
    let (g1, losses) = q.decode(&src).expect("decode qwen real");
    assert!(!g1.nodes.is_empty(), "nodos reales qwen");
    assert!(
        g1.nodes.iter().any(|n| n.kind == Kind::Reasoning),
        "thought real presente"
    );
    assert!(
        g1.nodes
            .iter()
            .flat_map(|n| n.content.iter())
            .any(|b| b.block_type == "tool_call" && b.tool.as_deref() == Some("shell")),
        "tool_call real presente"
    );
    assert!(
        g1.nodes.iter().any(|n| n.kind == Kind::ToolResult),
        "tool_result real presente"
    );
    assert!(
        losses
            .losses
            .iter()
            .any(|l| l.field.contains("partMetadata")),
        "metadatos de parte contados"
    );
    let out = tmpdir("qwen");
    q.encode(&g1, &out).expect("encode qwen staging");
    let file = std::fs::read_dir(&out)
        .expect("staging dir")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().and_then(|s| s.to_str()) == Some("jsonl"))
        .expect("jsonl en staging");
    assert!(file.exists(), "chat jsonl en staging");
    let (g2, _) = q.decode(&file).expect("re-decode qwen");
    let _ = std::fs::remove_dir_all(&out);
    assert_semantic_eq(&g1, &g2, "qwen roundtrip");
}

#[test]
fn roundtrip_deepseek_tool_native_shape() {
    let ds = DeepSeekAdapter::new();
    let src = corpus("deepseek/session-b386eae6/session.v4.jsonl.zstd");
    let (g1, losses) = ds.decode(&src).expect("decode deepseek tool real");
    assert!(
        g1.nodes.iter().any(|n| n.kind == Kind::ToolResult),
        "tool_result real presente"
    );
    assert!(
        g1.nodes
            .iter()
            .flat_map(|n| n.content.iter())
            .any(|c| c.block_type == "tool_call"),
        "tool_call real presente"
    );
    assert!(!losses.losses.is_empty(), "eventos de control contados");
    let out = tmpdir("ds-tool");
    ds.encode(&g1, &out).expect("encode staging tool");
    let staged = first_dir(&out);
    let sess = first_dir(&staged);
    let file = sess.join("session.v4.jsonl.zstd");
    let (g2, _) = ds.decode(&file).expect("re-decode tool");
    assert!(
        g2.nodes.iter().any(|n| n.kind == Kind::ToolResult),
        "tool_result sobrevive roundtrip"
    );
    let g1_first_system = g1
        .nodes
        .first()
        .is_some_and(|n| n.kind == Kind::AssistantMessage && n.actor_role == "system");
    if g1_first_system {
        assert_semantic_eq(&g1, &g2, "deepseek tool roundtrip");
    } else {
        assert_semantic_eq(
            &CanonicalGraph {
                nodes: g2.nodes[1..].to_vec(),
            },
            &g1,
            "deepseek tool roundtrip (sin system sintetico)",
        );
    }
    let _ = std::fs::remove_dir_all(&out);
}
