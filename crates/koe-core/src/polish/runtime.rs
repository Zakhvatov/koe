use super::*;
use std::{
    io::{BufRead, BufReader},
    net::TcpListener,
    process::{Child, Command, Stdio},
};

#[cfg(windows)]
fn attach(child: &Child) -> Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::*;
    unsafe {
        let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if h.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let job = OwnedHandle::from_raw_handle(h);
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            h,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&info) as u32,
        ) == 0
            || AssignProcessToJobObject(h, child.as_raw_handle()) == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(job)
    }
}

// b13833 can report "offloaded 37/37" even if every buffer lives on CPU.
fn gpu_buffer(line: &str) -> bool {
    let Some((prefix, size)) = line.split_once(" buffer size =") else {
        return false;
    };
    let Some((device, kind)) = prefix.trim_end().rsplit_once(' ') else {
        return false;
    };
    let name = device.split_whitespace().last().unwrap_or("");
    matches!(kind, "model" | "KV")
        && (name.starts_with("Vulkan") || name.starts_with("Metal"))
        && !name.contains("Host")
        && size
            .split_whitespace()
            .next()
            .and_then(|n| n.parse::<f32>().ok())
            .is_some_and(|n| n > 0.)
}
#[test]
fn actual_backend() {
    assert!(!gpu_buffer("load_tensors: offloaded 37/37 layers to GPU"));
    assert!(!gpu_buffer(
        "load_tensors: CPU_Mapped model buffer size = 21.53 MiB"
    ));
    assert!(!gpu_buffer(
        "llama_context: Vulkan_Host output buffer size = 0.58 MiB"
    ));
    assert!(gpu_buffer(
        "load_tensors: Vulkan0 model buffer size =  2375.91 MiB"
    ));
    assert!(gpu_buffer(
        "llama_kv_cache: Metal KV buffer size =   288.00 MiB"
    ));
}

pub(super) struct Server {
    child: Child,
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
    target: Endpoint,
    offloaded: Arc<AtomicBool>,
    model: PolishModel,
    device: PolishDevice,
    pub last_used: Instant,
    ready: bool,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    fn spawn(paths: &Paths, p: &Polishing, gpu: bool) -> Result<Self> {
        let dir = assets::runtime_dir(paths, gpu)?.0;
        let exe = assets::exe(&dir);
        ensure!(
            exe.is_file(),
            "Скачайте runtime llama.cpp для выбранного устройства"
        );
        let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).map_err(|e| anyhow::anyhow!("{e}"))?;
        let key = key.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let mut command = Command::new(std::path::absolute(exe)?);
        command
            .current_dir(&dir)
            .args(["--host", "127.0.0.1", "--port", &port.to_string(), "-m"])
            .arg(std::path::absolute(p.model.path(paths))?)
            .args([
                "-c",
                "2048",
                "-np",
                "1",
                "-lv",
                "4",
                "-ngl",
                if gpu { "99" } else { "0" },
                "--no-webui",
                "--reasoning",
                "off",
                "--reasoning-budget",
                "0",
            ])
            .env("LLAMA_API_KEY", &key)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        if !gpu {
            command.args(["--device", "none"]);
        }
        #[cfg(target_os = "linux")]
        command.env("LD_LIBRARY_PATH", std::path::absolute(&dir)?);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        #[cfg(windows)]
        let job = attach(&child).inspect_err(|_| {
            let _ = child.kill();
            let _ = child.wait();
        })?;
        let offloaded = Arc::new(AtomicBool::new(false));
        let flag = offloaded.clone();
        let err = child.stderr.take().unwrap();
        // Drain diagnostics without persisting server output or prompts.
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                if gpu_buffer(&line) {
                    flag.store(true, Ordering::Release);
                }
            }
        });
        Ok(Self {
            child,
            #[cfg(windows)]
            _job: job,
            model: p.model,
            device: p.device,
            offloaded,
            ready: false,
            last_used: Instant::now(),
            target: Endpoint {
                url: format!("http://127.0.0.1:{port}/v1/chat/completions"),
                key,
                model: p.model.id().into(),
                backend: if gpu { "GPU" } else { "CPU" },
            },
        })
    }
    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
    pub fn status(&self) -> RuntimeStatus {
        RuntimeStatus {
            unloaded: false,
            loaded: self.ready,
            pid: Some(self.child.id()),
            model: Some(self.model.id()),
            backend: Some(self.target.backend),
            fallback: self.target.backend == "CPU" && self.device == PolishDevice::AutoGpu,
        }
    }
}

impl Polisher {
    pub(super) fn tick(&self) {
        let mut server = self.server.lock().unwrap();
        let idle = self.idle_secs.load(Ordering::Acquire);
        if server.as_mut().is_some_and(|s| {
            !s.alive()
                || (idle > 0
                    && s.last_used.elapsed() >= Duration::from_secs(idle)
                    && self.inference.try_lock().is_ok())
        }) {
            *server = None;
            self.unloaded.store(true, Ordering::Release);
            drop(server);
            (self.notify)();
        }
    }

    fn launch(&self, p: &Polishing, gpu: bool, epoch: u64) -> Result<Endpoint> {
        let target = {
            let mut slot = self.server.lock().unwrap();
            self.check_epoch(epoch)?;
            *slot = None;
            let server = Server::spawn(&self.paths, p, gpu)?;
            let target = server.target.clone();
            *slot = Some(server);
            target
        };
        (self.notify)();
        let start = Instant::now();
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(Duration::from_millis(450))
            .build();
        let url = target.url.replace("/v1/chat/completions", "/health");
        loop {
            self.check_epoch(epoch)?;
            let ready = agent
                .get(&url)
                .set("Authorization", &format!("Bearer {}", target.key))
                .call()
                .is_ok();
            {
                let mut slot = self.server.lock().unwrap();
                self.check_epoch(epoch)?;
                let server = slot.as_mut().context("Модель выгружена")?;
                ensure!(server.alive(), "llama-server завершился при запуске");
                if ready {
                    ensure!(
                        !gpu || server.offloaded.load(Ordering::Acquire),
                        "Нет доступного GPU"
                    );
                    server.ready = true;
                    drop(slot);
                    (self.notify)();
                    return Ok(target);
                }
            }
            ensure!(
                start.elapsed() < Duration::from_secs(35),
                "Истекло время запуска llama-server"
            );
            std::thread::sleep(Duration::from_millis(80));
        }
    }

    pub(super) fn local(&self, p: &Polishing, epoch: u64) -> Result<Endpoint> {
        ensure!(
            p.model.installed(&self.paths),
            "Скачайте модель {}",
            p.model.title()
        );
        {
            let mut slot = self.server.lock().unwrap();
            self.check_epoch(epoch)?;
            if let Some(s) = slot.as_mut() {
                if s.model == p.model && s.device == p.device && s.ready && s.alive() {
                    return Ok(s.target.clone());
                }
            }
        }
        if p.device == PolishDevice::AutoGpu {
            match self.launch(p, true, epoch) {
                Ok(t) => return Ok(t),
                Err(e) => {
                    self.check_epoch(epoch)?;
                    eprintln!("Koe · CPU fallback: {e}");
                }
            }
        }
        self.launch(p, false, epoch).inspect_err(|_| {
            let mut slot = self.server.lock().unwrap();
            if self.check_epoch(epoch).is_ok() {
                *slot = None;
            }
            drop(slot);
            (self.notify)();
        })
    }
}
