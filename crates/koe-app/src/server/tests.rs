use super::*;
use std::sync::mpsc;
use std::{
    io::Write,
    net::{TcpListener, TcpStream},
    time::Duration,
};

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn request(port: u16, path: &str, key: &str, format: Option<&str>, code: u16) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let mut body = Vec::new();
    let method = if let Some(fmt) = format {
        for (k, v) in [
            ("language", "en-US"),
            ("model", "whisper-1"),
            ("response_format", fmt),
            ("prompt", "fox"),
        ] {
            write!(
                body,
                "--xyz\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n"
            )
            .unwrap();
        }
        body.extend_from_slice(b"--xyz\r\nContent-Disposition: form-data; name=\"file\"; filename=\"speech.wav\"\r\n\r\n");
        body.extend_from_slice(include_bytes!("../../../koe-core/tests/speech.wav"));
        body.extend_from_slice(b"\r\n--xyz--\r\n");
        "POST"
    } else {
        "GET"
    };
    write!(stream,"{method} {path} HTTP/1.1\r\nHost: localhost:{port}\r\nAuthorization: Bearer {key}\r\nContent-Type: multipart/form-data; boundary=\"xyz\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
    stream.write_all(&body).unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    assert!(reply.starts_with(&format!("HTTP/1.1 {code} ")), "{reply}");
    reply.split_once("\r\n\r\n").unwrap().1.into()
}

#[test]
fn http_transcription_and_reload() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let paths = koe_core::config::Paths::new(None, None)?;
    koe_core::models::ensure_models(&paths.models, |_, _, _| {})?;
    let (tx, rx) = mpsc::channel();
    let mut api = Api::new(tmp.path().into(), Some(tx));
    api.ready(Arc::new(Engine::load(&paths.models)?));
    let mut c = Config::default();
    let port = free_port();
    c.server.enabled = true;
    c.server.port = port;
    c.context_window_title = false;
    c.save_audio_recordings = false;
    c.save_history = true;
    api.configure(&c);
    assert!(api.error.is_none(), "{:?}", api.error);
    let health: Value = serde_json::from_str(&request(port, "/healthz", "dummy", None, 200))?;
    assert_eq!(health["ready"], true);
    let models: Value = serde_json::from_str(&request(port, "/v1/models", "dummy", None, 200))?;
    assert_eq!(models["data"][1]["id"], "tinyasr");
    c.server.api_key = "secret".into();
    api.configure(&c);
    let path = "/v1/audio/transcriptions";
    assert!(request(port, path, "wrong", Some("json"), 401).contains("Invalid API key"));
    let post = |fmt| request(port, path, "secret", Some(fmt), 200);
    let basic: Value = serde_json::from_str(&post("json"))?;
    assert!(basic["text"].as_str().unwrap().contains("brown fox"));
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(1)),
        Ok(Job::Reload)
    ));
    let h = History::open(tmp.path())?;
    assert_eq!(h.entries[0].window_title, "API · whisper-1");
    assert!(!h.audio(h.entries[0].id)?.is_empty());
    c.server.save_to_history = false;
    api.configure(&c);
    let verbose: Value = serde_json::from_str(&post("verbose_json"))?;
    assert_eq!(verbose["language"], "en");
    assert!(verbose["words"][0]["word"].is_string());
    assert_eq!(post("text"), basic["text"]);
    c.save_history = false;
    c.server.save_to_history = true;
    api.configure(&c);
    assert!(post("vtt").starts_with("WEBVTT"));
    assert!(post("srt").contains(" --> "));
    assert_eq!(History::open(tmp.path())?.entries.len(), 1);
    c.server.port = free_port();
    api.configure(&c);
    request(c.server.port, "/healthz", "secret", None, 200);
    c.server.enabled = false;
    api.configure(&c);
    assert_eq!(api.status(&c.server)["listening"], false);
    for p in [port, c.server.port] {
        let closed = || {
            TcpStream::connect_timeout(&([127, 0, 0, 1], p).into(), Duration::from_millis(100))
                .is_err()
        };
        for _ in 0..50 {
            if closed() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(closed());
    }
    Ok(())
}

#[test]
fn malformed_uploads_and_origins() {
    assert!(boundary("application/json").is_err());
    assert!(parse(b"--xyz--", "--xyz").is_err());
    let data =
        b"--xyz\r\nContent-Disposition: form-data; name=\"file\"\r\n\r\na\r\n--xyz123\r\n--xyz--";
    assert_eq!(parse(data, "--xyz").unwrap().file, b"a\r\n--xyz123");
    assert!(!local("http://localhost.example.com"));
    assert!(!local("https://127.0.0.1:1234@example.com"));
    assert!(local("http://localhost:3000"));
}

#[test]
fn port_in_use() -> Result<()> {
    let socket = TcpListener::bind("127.0.0.1:0")?;
    let mut c = Config::default();
    c.server.enabled = true;
    c.server.port = socket.local_addr()?.port();
    let mut api = Api::default();
    api.configure(&c);
    assert!(api.error.is_some());
    assert_eq!(api.status(&c.server)["listening"], false);
    Ok(())
}
