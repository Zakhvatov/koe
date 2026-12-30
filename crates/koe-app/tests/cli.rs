use serde_json::{json, Value};
use std::process::Command;

fn run(dir: &tempfile::TempDir, args: &[&str], ok: bool) -> Value {
    #[cfg(windows)]
    let addr = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .to_string();
    #[cfg(unix)]
    let addr = dir.path().join("test.sock");
    let output = Command::new(env!("CARGO_BIN_EXE_koe-ctl"))
        .env("KOE_CONFIG_DIR", dir.path())
        .env("KOE_IPC_ADDR", addr)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    let value: Value =
        serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{output:?}"));
    assert_eq!(
        output.status.code(),
        Some(if ok { 0 } else { 1 }),
        "{args:?} {value}"
    );
    assert_eq!(value["ok"], ok, "{args:?} {value}");
    if !ok {
        assert!(value["error"].is_string())
    }
    value
}
#[test]
fn config_and_vocab() {
    let tmp = tempfile::tempdir().unwrap();
    let call = |args: &[&str]| run(&tmp, args, true);
    call(&["config", "set", "language", "en"]);
    assert_eq!(call(&["config", "get", "server.port"])["value"], 2610);
    for port in ["1023", "65536"] {
        run(&tmp, &["config", "set", "server.port", port], false);
    }
    call(&["config", "set", "server.api_key", "test-only"]);
    call(&["config", "set", "server.enabled", "true"]);
    let status = call(&["status"]);
    assert_eq!(status["server"]["enabled"], true);
    assert_eq!(status["server"]["auth_required"], true);
    assert!(!status.to_string().contains("test-only"));
    call(&["config", "set", "server.api_key", "off"]);
    assert_eq!(call(&["status"])["server"]["auth_required"], false);
    assert_eq!(call(&["config", "get", "language"])["value"], "en");
    run(&tmp, &["config", "set", "threads", "9"], false);
    call(&["config", "set", "history_hotkey", "off"]);
    assert!(call(&["config", "get", "history_hotkey"])["value"].is_null());
    call(&["config", "reset"]);
    assert_eq!(call(&["config", "get", "language"])["value"], "ru");
    call(&["vocab", "add", "GitLab", "MCP", "MCP"]);
    assert_eq!(call(&["vocab", "list"])["terms"], json!(["GitLab", "MCP"]));
    assert_eq!(
        call(&["vocab", "remove", "GitLab"])["terms"],
        json!(["MCP"])
    );
}
#[test]
fn polishing_and_extended_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let call = |args: &[&str]| run(&tmp, args, true);
    for (name, value) in [
        ("hotkey", "Ctrl+Mouse4"),
        ("history_hotkey", "LeftShift"),
        ("polishing.mode", "Formal"),
        ("polishing.model", "Tlite21"),
        ("polishing.device", "Cpu"),
        ("polishing.external_model", "test-model"),
    ] {
        call(&["config", "set", name, value]);
        assert_eq!(call(&["config", "get", name])["value"], value);
    }
    call(&["config", "set", "polishing.idle_unload_minutes", "0"]);
    assert_eq!(
        call(&["config", "show"])["config"]["polishing"]["idle_unload_minutes"],
        0
    );
    for (name, value) in [
        ("polishing.mode", "Inconsistent"),
        ("polishing.idle_unload_minutes", "4294967296"),
    ] {
        run(&tmp, &["config", "set", name, value], false);
    }
}
#[test]
fn polish_external_and_fallback() {
    use std::time::Duration;
    let tmp = tempfile::tempdir().unwrap();
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", server.server_addr());
    let mut c = koe_core::config::Config::default();
    c.polishing.external_enabled = true;
    c.polishing.external_url = url;
    c.polishing.external_model = "test-editor".into();
    c.polishing.external_api_key = "test-key".into();
    c.context_vocab = "GitLab".into();
    c.save(&tmp.path().join("config.toml")).unwrap();
    let status = run(&tmp, &["polish", "status"], true);
    assert!(!status.to_string().contains("test-key"));
    assert_eq!(status["runtime"]["loaded"], false);
    let worker = std::thread::spawn(move || {
        for content in ["<think>draft</think> «Привет!»", "  "] {
            let mut r = server
                .recv_timeout(Duration::from_secs(8))
                .unwrap()
                .unwrap();
            assert_eq!(r.url(), "/v1/chat/completions");
            assert!(r
                .headers()
                .iter()
                .any(|h| h.field.equiv("Authorization") && h.value.as_str() == "Bearer test-key"));
            let body: Value = serde_json::from_reader(r.as_reader()).unwrap();
            assert_eq!(body["model"], "test-editor");
            assert_eq!(body["temperature"], 0.1);
            assert!(body["messages"][0]["content"]
                .as_str()
                .unwrap()
                .contains("GitLab"));
            assert_eq!(body["messages"][1]["content"], "привет");
            let reply = json!({"choices":[{"message":{"content":content}}]});
            r.respond(tiny_http::Response::from_string(reply.to_string()))
                .unwrap();
        }
    });
    let args = ["polish", "text", "привет", "--mode", "punctuation"];
    let out = run(&tmp, &args, true);
    assert_eq!(out["text"], "Привет!");
    assert_eq!(out["backend"], "external");
    let failed = run(&tmp, &args, false);
    assert_eq!(failed["text"], "привет");
    worker.join().unwrap();
}

#[test]
fn transcribe_history() {
    let tmp = tempfile::tempdir().unwrap();
    let call = |args: &[&str]| run(&tmp, args, true);
    let p = koe_core::config::Paths::new(None, None).unwrap();
    koe_core::models::ensure_models(&p.models, |_, _, _| {}).unwrap();
    let wav = concat!(env!("CARGO_MANIFEST_DIR"), "/../koe-core/tests/speech.wav");
    let out = call(&["transcribe", wav, "--lang", "en", "--save"]);
    assert!(out["text"].as_str().unwrap().contains("brown fox"));
    assert!(out["words"][0]["start"].is_number());
    let id = out["history_id"].to_string();
    let file = call(&["history", "show", &id])["wav_path"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(std::path::Path::new(&file).exists());
    assert_eq!(
        call(&["history", "list", "--query", "fox", "--status", "ok", "--limit", "1"])["entries"]
            [0]["id"],
        out["history_id"]
    );
    call(&["history", "rerun", &id, "--lang", "en"]);
    call(&["history", "delete", &id]);
    assert!(!std::path::Path::new(&file).exists());
    assert_eq!(call(&["history", "list"])["entries"], json!([]));
}

#[test]
fn help_schema() {
    let dir = tempfile::tempdir().unwrap();
    let schema = run(&dir, &["help"], true);
    assert_eq!(schema, run(&dir, &["--help-json"], true));
    assert_eq!(
        schema["config_keys"],
        run(&dir, &["config", "keys"], true)["keys"]
    );
    for cmd in schema["commands"].as_array().unwrap() {
        let name = cmd["name"].as_str().unwrap();
        assert_eq!(run(&dir, &["help", name], true)["commands"], json!([cmd]));
        assert_eq!(run(&dir, &[name, "--help"], true)["commands"], json!([cmd]));
    }
    assert_eq!(
        run(&dir, &["help", "record", "stop"], true)["commands"][0]["subcommands"][0]["flags"][1]
            ["default"],
        30
    );
    run(&dir, &["help", "missing"], false);
}
