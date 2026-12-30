use super::*;
use anyhow::bail;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

const TAG: &str = "b13833";

pub(super) struct Asset {
    name: &'static str,
    bytes: u64,
    sha: &'static str,
}

impl PolishModel {
    pub fn id(self) -> &'static str {
        match self {
            Self::Qwen3_4B => "qwen3-4b",
            Self::Tlite21 => "t-lite-2.1",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Qwen3_4B => "Qwen3-4B",
            Self::Tlite21 => "T-lite-it-2.1",
        }
    }
    fn asset(self) -> Asset {
        match self {
            Self::Qwen3_4B => Asset {
                name: "Qwen3-4B-Q4_K_M.gguf",
                bytes: 2_497_280_256,
                sha: "7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5",
            },
            Self::Tlite21 => Asset {
                name: "T-lite-it-2.1-Q4_K_M.gguf",
                bytes: 5_027_750_240,
                sha: "68c75f5940c36baca18113058ad3d55f6d1d3e1123a8053bb4bba8481805c960",
            },
        }
    }
    pub fn path(self, paths: &Paths) -> PathBuf {
        paths.models.join("llm").join(self.asset().name)
    }
    pub fn installed(self, paths: &Paths) -> bool {
        self.path(paths)
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() == self.asset().bytes)
    }
}

// GitHub releases/tags/b13833, assets[].digest and size.
fn runtime(os: &str, arch: &str, gpu: bool) -> Result<Asset> {
    let (name, bytes, sha) = match (os, arch, gpu) {
        ("windows", "x86_64", true) => (
            "win-vulkan-x64.zip",
            31243939,
            "221487da2935036c39490834dce89d7c0382c9289fd61bfd08d33a2dc9a90b44",
        ),
        ("windows", "x86_64", false) => (
            "win-cpu-x64.zip",
            27825834,
            "b86e7b5691e792a8ea4686eb2039edab8cb44b50ae84700313e3fd9f7242becf",
        ),
        ("windows", "aarch64", true) => (
            "win-vulkan-arm64.zip",
            20425222,
            "a80716f672a816659ae8c654de3784cb1b40c1b8e74a07869e4a011e79584420",
        ),
        ("windows", "aarch64", false) => (
            "win-cpu-arm64.zip",
            15647390,
            "77bc6c944bc30d7f252ff68cc064e7db4710c80b653188bf498a3f7f7d9b98ec",
        ),
        ("linux", "x86_64", true) => (
            "ubuntu-vulkan-x64.tar.gz",
            33089796,
            "b3d43f8e7dcee8d7731c7de9540c7a9ade73b1ebc26f75d0d0d0e1d17045b56e",
        ),
        ("linux", "x86_64", false) => (
            "ubuntu-x64.tar.gz",
            24883523,
            "09b8a06413d95152a3b3bdc502b8ed68c91cbf9a54d98b652e225f7edeefa619",
        ),
        ("linux", "aarch64", true) => (
            "ubuntu-vulkan-arm64.tar.gz",
            28507695,
            "1768ecccfce3966d2dc2c0a18caa5ed61ebe6829f25e97e97a0510496e65e7ce",
        ),
        ("linux", "aarch64", false) => (
            "ubuntu-arm64.tar.gz",
            20312613,
            "d6d98856d7c14b41d8952c8d5df5b871be1f03c7a23a442abb43254916284483",
        ),
        ("macos", "aarch64", _) => (
            "macos-arm64.tar.gz",
            17971697,
            "2547c2bb493cb1bf3488412c5a8e8d0ed6acc32908040e8d41560f6e477ac08d",
        ),
        ("macos", "x86_64", _) => {
            bail!("Для Intel Mac нет готового llama.cpp. Выберите внешний OpenAI-совместимый API.")
        }
        _ => bail!("Нет сборки llama.cpp для {os} {arch}"),
    };
    Ok(Asset { name, bytes, sha })
}

pub(super) fn runtime_dir(paths: &Paths, gpu: bool) -> Result<(PathBuf, Asset)> {
    let a = runtime(std::env::consts::OS, std::env::consts::ARCH, gpu)?;
    let dir = paths
        .data
        .join("runtime/llama")
        .join(TAG)
        .join(a.name.split('.').next().unwrap());
    Ok((dir, a))
}
pub(super) fn exe(dir: &Path) -> PathBuf {
    dir.join(if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    })
}

fn verify(
    mut reader: impl Read,
    mut file: impl Write,
    asset: &Asset,
    mut progress: impl FnMut(u64) -> Result<()>,
) -> Result<()> {
    let mut sha = Sha256::new();
    let mut buf = vec![0; 256 * 1024];
    let mut size = 0;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        ensure!(size <= asset.bytes, "{}: неверный размер", asset.name);
        progress(size)?;
        sha.update(&buf[..n]);
        file.write_all(&buf[..n])?;
    }
    ensure!(
        size == asset.bytes && format!("{:x}", sha.finalize()) == asset.sha,
        "{}: ошибка проверки SHA-256 или размера",
        asset.name
    );
    Ok(())
}

fn basename(path: &Path) -> Result<&std::ffi::OsStr> {
    ensure!(
        path.components().all(|c| matches!(c, Component::Normal(_)))
            && !path.to_string_lossy().contains(['\\', ':']),
        "Небезопасный путь архива"
    );
    path.file_name().context("Пустой путь")
}

// Extract into a fresh directory. Never follow archive paths or create links
// until all regular files have been written.
fn extract(file: File, dir: &Path, zip: bool) -> Result<()> {
    let copy = |path: &Path, reader: &mut dyn Read| -> Result<()> {
        let mut out = File::create_new(dir.join(basename(path)?))?;
        std::io::copy(reader, &mut out)?;
        Ok(())
    };
    if zip {
        let mut archive = zip::ZipArchive::new(file)?;
        for i in 0..archive.len() {
            let mut item = archive.by_index(i)?;
            if item.is_dir() {
                continue;
            }
            let path = item.enclosed_name().context("Небезопасный ZIP")?;
            copy(&path, &mut item)?;
        }
    } else {
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
        let mut links = vec![];
        for item in archive.entries()? {
            let mut item = item?;
            let path = item.path()?.into_owned();
            let ty = item.header().entry_type();
            if ty.is_file() {
                copy(&path, &mut item)?
            } else if ty.is_symlink() {
                let target = item.link_name()?.context("Пустая ссылка")?;
                links.push((dir.join(basename(&path)?), basename(&target)?.to_owned()));
            } else {
                ensure!(ty.is_dir(), "Неизвестный тип файла")
            }
        }
        #[cfg(unix)]
        for (link, target) in links {
            std::os::unix::fs::symlink(target, link)?
        }
    }
    ensure!(exe(dir).is_file(), "llama-server отсутствует");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(exe(dir), fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

impl Polisher {
    fn check_cancel(&self) -> Result<()> {
        ensure!(
            !self.cancel.load(Ordering::Acquire) && !self.closing.load(Ordering::Acquire),
            "Загрузка отменена"
        );
        Ok(())
    }
    fn fetch(
        &self,
        model: PolishModel,
        stage: &'static str,
        asset: &Asset,
        url: String,
        path: &Path,
    ) -> Result<tempfile::TempPath> {
        let mut last = None;
        let mut report = |n| {
            self.check_cancel()?;
            if n == asset.bytes
                || last.is_none_or(|t: Instant| t.elapsed() >= Duration::from_millis(100))
            {
                *self.progress.lock().unwrap() = Some(Progress {
                    model,
                    stage,
                    downloaded_bytes: n,
                    total_bytes: asset.bytes,
                });
                (self.notify)();
                last = Some(Instant::now());
            }
            Ok(())
        };
        report(0)?;
        let part = tempfile::TempPath::try_from_path(path.with_added_extension("part"))?;
        let file = File::create(&part)?;
        let response = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(20))
            .build()
            .get(&url)
            .call()
            .map_err(|e| {
                anyhow::anyhow!(
                    "{}: {}",
                    asset.name,
                    match e {
                        ureq::Error::Status(n, _) => format!("HTTP {n}"),
                        ureq::Error::Transport(t) => t.kind().to_string(),
                    }
                )
            })?;
        verify(response.into_reader(), file, asset, report)?;
        self.check_cancel()?;
        Ok(part)
    }
    pub(super) fn install_runtime(&self, model: PolishModel, gpu: bool) -> Result<PathBuf> {
        let (dir, asset) = runtime_dir(&self.paths, gpu)?;
        if exe(&dir).is_file() {
            return Ok(exe(&dir));
        }
        let parent = dir.parent().unwrap();
        fs::create_dir_all(parent)?;
        let name = format!("llama-{TAG}-bin-{}", asset.name);
        let url = format!("https://github.com/ggml-org/llama.cpp/releases/download/{TAG}/{name}");
        let part = self.fetch(model, "runtime", &asset, url, &parent.join(name))?;
        let temp = tempfile::tempdir_in(parent)?;
        extract(
            File::open(&part)?,
            temp.path(),
            asset.name.ends_with(".zip"),
        )?;
        self.check_cancel()?;
        fs::rename(temp.path(), &dir)?;
        Ok(exe(&dir))
    }
    pub(super) fn files_lock(&self) -> Result<File> {
        let dir = self.paths.models.join("llm");
        fs::create_dir_all(&dir)?;
        let lock = File::options()
            .create(true)
            .append(true)
            .read(true)
            .open(dir.join("install.lock"))?;
        lock.try_lock().context("Уже идёт установка модели")?;
        Ok(lock)
    }
    pub(super) fn install(&self, model: PolishModel, device: PolishDevice) -> Result<()> {
        let _downloading = self
            .download
            .try_lock()
            .map_err(|_| anyhow::anyhow!("Уже идёт установка модели"))?;
        let _lock = self.files_lock()?;
        self.cancel.store(false, Ordering::Release);
        self.check_cancel()?;
        let result = (|| {
            if device == PolishDevice::AutoGpu {
                self.install_runtime(model, true)?;
            }
            // Preload the CPU archive so fallback also works offline.
            self.install_runtime(model, false)?;
            if !model.installed(&self.paths) {
                let repo = match model {
                    PolishModel::Qwen3_4B => "Qwen/Qwen3-4B-GGUF",
                    PolishModel::Tlite21 => "t-tech/T-lite-it-2.1-GGUF",
                };
                let asset = model.asset();
                let url = format!("https://huggingface.co/{repo}/resolve/main/{}", asset.name);
                let path = model.path(&self.paths);
                self.fetch(model, "model", &asset, url, &path)?
                    .persist(path)?;
            }
            Ok(())
        })();
        *self.progress.lock().unwrap() = None;
        if result.is_ok() {
            self.unloaded.store(false, Ordering::Release);
        }
        (self.notify)();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn platforms() {
        for os in ["windows", "linux"] {
            for arch in ["x86_64", "aarch64"] {
                for gpu in [true, false] {
                    let a = runtime(os, arch, gpu).unwrap();
                    assert_eq!(a.name.contains("vulkan"), gpu);
                    assert_eq!(a.sha.len(), 64);
                }
            }
        }
        assert!(runtime("macos", "x86_64", true).is_err());
        assert_eq!(
            runtime("macos", "aarch64", true).unwrap().name,
            runtime("macos", "aarch64", false).unwrap().name
        );
    }
    #[test]
    fn checksum_and_cancel() {
        let a = Asset {
            name: "test",
            bytes: 3,
            sha: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        };
        assert!(verify(&b"abc"[..], vec![], &a, |_| Ok(())).is_ok());
        assert!(verify(&b"abd"[..], vec![], &a, |_| Ok(())).is_err());
        assert!(verify(&b"abc"[..], vec![], &a, |_| bail!("cancel")).is_err());
    }
    #[test]
    fn zip_slip() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let out = temp.path().join("extract");
        fs::create_dir(&out)?;
        let mut z = zip::ZipWriter::new(tempfile::tempfile()?);
        z.start_file("../escape", zip::write::SimpleFileOptions::default())?;
        z.write_all(b"bad")?;
        assert!(extract(z.finish()?, &out, true).is_err());
        assert!(!temp.path().join("escape").exists());
        Ok(())
    }
}
