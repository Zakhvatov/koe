use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::net::{TcpListener as Listener, TcpStream as Stream};
#[cfg(unix)]
use std::os::unix::net::{UnixListener as Listener, UnixStream as Stream};
use std::{
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    path::PathBuf,
    sync::{mpsc, Arc},
    time::Duration,
};

#[cfg(windows)]
fn address(addr: Option<&str>) -> Result<std::net::SocketAddr> {
    let a: std::net::SocketAddr = addr.unwrap_or("127.0.0.1:39487").parse()?;
    ensure!(a.ip().is_loopback(), "IPC requires a loopback address");
    Ok(a)
}
#[cfg(unix)]
fn address(addr: Option<&str>) -> Result<PathBuf> {
    if let Some(s) = addr {
        return Ok(s.into());
    }
    Ok(PathBuf::from(
        std::env::var_os("XDG_RUNTIME_DIR")
            .or_else(|| std::env::var_os("HOME"))
            .context("HOME")?,
    )
    .join(".koe.sock"))
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Start,
    Stop,
    Toggle,
    History,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    On,
    Off,
    Toggle,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Tab {
    Settings,
    Dictionary,
    History,
    Polishing,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    Polish { action: koe_core::polish::Action },
    Status,
    RecordStart,
    RecordStop { wait: bool, timeout_ms: u64 },
    RecordToggle,
    RecordCancel,
    Pause { mode: Mode },
    ReloadConfig,
    ReloadHistory,
    OpenUi { tab: Tab },
    Quit,
    HistoryCopy { id: u64 },
    HistoryInsert { id: u64 },
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Ok,
    Error {
        error: String,
    },
    Paused {
        paused: bool,
    },
    Status {
        #[serde(flatten)]
        fields: serde_json::Value,
    },
    RecordResult {
        id: Option<u64>,
        status: String,
        text: String,
        audio_ms: u64,
        finish_ms: u64,
        wav_path: Option<PathBuf>,
        pasted: bool,
    },
}
pub type Reply = mpsc::Sender<Response>;
fn timeout(req: &Request) -> Duration {
    use koe_core::polish::Action;
    match *req {
        Request::Polish {
            action: Action::Download(_),
        } => Duration::from_secs(86400),
        Request::Polish {
            action: Action::Text { .. } | Action::History(_) | Action::Delete(_),
        } => Duration::from_secs(120),
        Request::RecordStop {
            wait: true,
            timeout_ms,
        } => Duration::from_millis(timeout_ms.clamp(1, 86400000)),
        _ => Duration::from_secs(5),
    }
}
fn line(reader: impl BufRead, limit: u64) -> Result<String> {
    let mut s = String::new();
    reader.take(limit).read_line(&mut s)?;
    ensure!(
        s.len() < limit as usize && !s.is_empty(),
        "Invalid IPC frame"
    );
    Ok(s)
}
pub fn call(addr: Option<&str>, req: Request) -> Result<Option<Response>> {
    let a = address(addr)?;
    #[cfg(windows)]
    // Windows retries refused loopback connections for several seconds.
    let connection = Stream::connect_timeout(&a, Duration::from_millis(300));
    #[cfg(unix)]
    let connection = Stream::connect(a);
    let mut s = match connection {
        Err(e)
            if matches!(
                e.kind(),
                ErrorKind::ConnectionRefused | ErrorKind::NotFound | ErrorKind::TimedOut
            ) =>
        {
            return Ok(None)
        }
        other => other?,
    };
    s.set_write_timeout(Some(Duration::from_secs(2)))?;
    s.set_read_timeout(Some(timeout(&req) + Duration::from_secs(2)))?;
    writeln!(s, "{}", serde_json::to_string(&req)?)?;
    match serde_json::from_str(&line(BufReader::new(s), 16 << 20)?)? {
        Response::Error { error } => anyhow::bail!("{error}"),
        response => Ok(Some(response)),
    }
}
fn serve(mut s: Stream, send: &impl Fn(Request, Reply)) -> Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    s.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut reader = BufReader::new(&s);
    let binary = reader.fill_buf()?.first() == Some(&b'K');
    let frame = if binary {
        let mut b = [0; 5];
        reader.read_exact(&mut b)?;
        ensure!(&b[..4] == b"KOE\x01");
        ["start", "stop", "toggle", "history"]
            .get(b[4] as usize)
            .context("command")?
            .to_string()
    } else {
        line(reader, 256 << 10)?
    };
    let req = match frame.trim() {
        "start" => Request::RecordStart,
        "stop" => Request::RecordStop {
            wait: false,
            timeout_ms: 0,
        },
        "toggle" => Request::RecordToggle,
        "history" => Request::OpenUi { tab: Tab::History },
        "cancel" => Request::RecordCancel,
        json => match serde_json::from_str(json) {
            Ok(r) => r,
            Err(e) => {
                writeln!(
                    s,
                    "{}",
                    serde_json::to_string(&Response::Error {
                        error: e.to_string()
                    })?
                )?;
                return Ok(());
            }
        },
    };
    let (tx, rx) = mpsc::channel();
    let wait = timeout(&req);
    send(req, tx);
    let result = rx.recv_timeout(wait).unwrap_or_else(|e| Response::Error {
        error: format!("IPC: {e}"),
    });
    if binary {
        s.write_all(b"OK")?
    } else {
        writeln!(s, "{}", serde_json::to_string(&result)?)?
    }
    Ok(())
}
pub fn listen(
    addr: Option<&str>,
    send: impl Fn(Request, Reply) + Send + Sync + 'static,
) -> Result<()> {
    let a = address(addr)?;
    #[cfg(unix)]
    if let Ok(meta) = std::fs::symlink_metadata(&a) {
        use std::os::unix::fs::FileTypeExt;
        ensure!(
            meta.file_type().is_socket()
                && Stream::connect(&a).is_err_and(|e| e.kind() == ErrorKind::ConnectionRefused),
            "IPC address in use"
        );
        std::fs::remove_file(&a)?;
    }
    #[cfg(windows)]
    let listener = Listener::bind(a)?;
    #[cfg(unix)]
    let listener = Listener::bind(&a)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(a, std::fs::Permissions::from_mode(0o600))?;
    }
    let send = Arc::new(send);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            if Arc::strong_count(&send) > 32 {
                continue;
            }
            let send = send.clone();
            std::thread::spawn(move || {
                let _ = serve(stream, &*send);
            });
        }
    });
    Ok(())
}

#[cfg(test)]
fn pair() -> Result<(Stream, Stream)> {
    #[cfg(windows)]
    {
        let l = Listener::bind("127.0.0.1:0")?;
        Ok((Stream::connect(l.local_addr()?)?, l.accept()?.0))
    }
    #[cfg(unix)]
    {
        Ok(Stream::pair()?)
    }
}
#[test]
fn legacy_and_timeout() -> Result<()> {
    for msg in [b"KOE\x01\x02".as_slice(), b"toggle\n"] {
        let (mut client, server) = pair()?;
        client.write_all(msg)?;
        serve(server, &|r, tx| {
            assert_eq!(r, Request::RecordToggle);
            tx.send(Response::Ok).unwrap()
        })?;
        let mut reply = String::new();
        client.read_to_string(&mut reply)?;
        assert_eq!(
            reply,
            if msg[0] == b'K' {
                "OK"
            } else {
                "{\"type\":\"ok\"}\n"
            }
        );
    }
    let (mut client, server) = pair()?;
    writeln!(
        client,
        "{}",
        serde_json::to_string(&Request::RecordStop {
            wait: true,
            timeout_ms: 5
        })?
    )?;
    let hold = std::cell::OnceCell::new();
    serve(server, &|_, tx| hold.set(tx).unwrap())?;
    let response: Response = serde_json::from_str(&line(BufReader::new(client), 1024)?)?;
    assert!(matches!(response, Response::Error { .. }));
    Ok(())
}
#[test]
fn roundtrip() -> Result<()> {
    use Request::*;
    for req in [
        Status,
        ReloadConfig,
        Pause { mode: Mode::On },
        RecordCancel,
        Quit,
    ] {
        let (mut a, b) = pair()?;
        let expected = req.clone();
        let server = std::thread::spawn(move || {
            serve(b, &|r, tx| {
                assert_eq!(r, expected);
                tx.send(match r {
                    Status => Response::Status {
                        fields: serde_json::json!({"running":true}),
                    },
                    Pause { .. } => Response::Paused { paused: true },
                    _ => Response::Ok,
                })
                .unwrap();
            })
        });
        writeln!(a, "{}", serde_json::to_string(&req)?)?;
        let reply: Response = serde_json::from_str(&line(BufReader::new(a), 1024)?)?;
        assert!(matches!(
            (req, reply),
            (Status, Response::Status { .. })
                | (Pause { .. }, Response::Paused { paused: true })
                | (ReloadConfig | RecordCancel | Quit, Response::Ok)
        ));
        server.join().unwrap()?;
    }
    Ok(())
}
