//! Only install a named, checksum-verified release asset after user confirmation.
use anyhow::{bail, ensure, Context, Result};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs,
    io::{Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

const MAX: u64 = 128 << 20;
#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub notes: String,
    base: String,
    name: String,
}
#[derive(Deserialize)]
struct Metadata {
    tag_name: String,
    body: Option<String>,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
}

fn version(tag: &str) -> Result<Version> {
    Ok(Version::parse(tag.strip_prefix('v').unwrap_or(tag))?)
}
fn filename(os: &str, arch: &str, v: &Version) -> Result<String> {
    let ext = match (os, arch) {
        ("windows", "x86_64") => "zip",
        ("macos", "aarch64" | "x86_64") => "dmg",
        ("linux", "aarch64" | "x86_64") => "tar.gz",
        _ => bail!("Платформа не поддерживается"),
    };
    let arch = if arch == "aarch64" { "arm64" } else { "x64" };
    Ok(format!("Koe-{v}-{os}-{arch}.{ext}"))
}
fn request(url: &str, secs: u64) -> Result<ureq::Response> {
    Ok(ureq::get(url)
        .timeout(Duration::from_secs(secs))
        .set("User-Agent", concat!("koe/", env!("CARGO_PKG_VERSION")))
        .set(
            "Accept",
            if url.starts_with("https://api.") {
                "application/vnd.github+json"
            } else {
                "application/octet-stream"
            },
        )
        .call()?)
}
pub fn validate_repo(repo: &str) -> Result<()> {
    ensure!(
        repo.split('/').count() == 2
            && repo.split('/').all(|s| !s.trim_matches('.').is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))),
        "Некорректный репозиторий"
    );
    Ok(())
}
pub fn check(repo: &str) -> Result<Option<Release>> {
    validate_repo(repo)?;
    let meta: Metadata = serde_json::from_reader(
        request(
            &format!("https://api.github.com/repos/{repo}/releases/latest"),
            8,
        )?
        .into_reader()
        .take(2 << 20),
    )?;
    let v = version(&meta.tag_name)?;
    if v.cmp_precedence(&version(env!("CARGO_PKG_VERSION"))?)
        .is_le()
    {
        return Ok(None);
    }
    let name = filename(std::env::consts::OS, std::env::consts::ARCH, &v)?;
    for file in [name.as_str(), "SHA256SUMS.txt"] {
        ensure!(
            meta.assets.iter().any(|a| a.name == file),
            "Нет файла {file}"
        );
    }
    Ok(Some(Release {
        version: v.to_string(),
        notes: meta.body.unwrap_or_default(),
        base: format!(
            "https://github.com/{repo}/releases/download/{}",
            meta.tag_name
        ),
        name,
    }))
}
fn verify(manifest: &str, name: &str, data: &[u8]) -> Result<()> {
    let mut entries = manifest.lines().filter_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        (file.trim().strip_prefix('*').unwrap_or(file.trim()) == name).then_some(hash)
    });
    let hash = entries.next().context("Нет контрольной суммы")?;
    ensure!(
        entries.next().is_none()
            && hash.eq_ignore_ascii_case(&format!("{:x}", Sha256::digest(data))),
        "Ошибка SHA-256"
    );
    Ok(())
}
fn extract(data: &[u8], name: &str, out: &mut impl Write) -> Result<()> {
    fn copy(reader: impl Read, out: &mut impl Write) -> Result<()> {
        let n = std::io::copy(&mut reader.take(MAX + 1), out)?;
        ensure!((1..=MAX).contains(&n), "Некорректный размер");
        Ok(())
    }
    if name.ends_with(".exe") {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data))?;
        let entry = zip.by_name(name)?;
        ensure!(entry.is_file());
        return copy(entry, out);
    }
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(data).take(2 * MAX + 65536));
    for entry in tar.entries()? {
        let entry = entry?;
        if entry.header().entry_type().is_file() && entry.path()?.as_ref() == Path::new(name) {
            return copy(entry, out);
        }
    }
    bail!("Нет файла {name}")
}
fn backup(path: &Path) -> std::path::PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".old");
    p.into()
}
fn cleanup(path: &Path) {
    let _ = fs::remove_file(backup(path));
}
pub fn cleanup_old() {
    #[cfg(windows)]
    if let Ok(path) = std::env::current_exe() {
        for _ in 0..10 {
            let ctl = path.with_file_name("koe-ctl.exe");
            cleanup(&path);
            cleanup(&ctl);
            if !backup(&path).exists() && !backup(&ctl).exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
fn replace<T>(exe: &Path, tmp: tempfile::TempPath, start: impl FnOnce() -> Result<T>) -> Result<T> {
    let old = backup(exe);
    ensure!(!old.try_exists()?, "Осталась предыдущая копия Koe");
    #[cfg(windows)]
    fs::rename(exe, &old)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
        fs::hard_link(exe, &old)?;
    }
    if let Err(e) = tmp.persist(exe) {
        #[cfg(windows)]
        fs::rename(old, exe)?;
        #[cfg(unix)]
        cleanup(exe);
        return Err(e.error.into());
    }
    match start() {
        Ok(child) => {
            #[cfg(unix)]
            cleanup(exe);
            Ok(child)
        }
        Err(e) => {
            #[cfg(windows)]
            fs::remove_file(exe)?;
            fs::rename(old, exe)?;
            Err(e)
        }
    }
}
fn install_pair<T>(dir: &Path, data: &[u8], start: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let stage = |name: &str| -> Result<_> {
        let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        extract(data, &name, tmp.as_file_mut())?;
        tmp.as_file().sync_all()?;
        Ok((dir.join(name), tmp.into_temp_path()))
    };
    let (gui, app) = stage("koe")?;
    let (ctl, client) = stage("koe-ctl")?;
    // Keep both backups until the second swap and launch have succeeded.
    replace(&ctl, client, || replace(&gui, app, || start(&gui)))
}

fn stage_dmg(name: &str, data: &[u8]) -> Result<tempfile::TempPath> {
    ensure!(name.ends_with(".dmg") && !data.is_empty(), "Ожидается DMG");
    let mut image = tempfile::Builder::new()
        .prefix("Koe-")
        .suffix(".dmg")
        .tempfile()?;
    image.write_all(data)?;
    image.as_file().sync_all()?;
    Ok(image.into_temp_path())
}

impl Release {
    pub fn install(&self, progress: impl FnMut(f32)) -> Result<Child> {
        self.apply(
            progress,
            std::env::args_os().skip(1).filter(|s| s != "--updated"),
        )
    }
    pub fn apply(
        &self,
        mut progress: impl FnMut(f32),
        gui_args: impl IntoIterator<Item = OsString>,
    ) -> Result<Child> {
        let mut manifest = String::new();
        request(&format!("{}/SHA256SUMS.txt", self.base), 8)?
            .into_reader()
            .take(65537)
            .read_to_string(&mut manifest)?;
        ensure!(manifest.len() <= 65536);
        let response = request(&format!("{}/{}", self.base, self.name), 180)?;
        let size = response
            .header("Content-Length")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(MAX);
        ensure!((1..=MAX).contains(&size));
        let mut stream = response.into_reader();
        let mut data = Vec::new();
        let mut chunk = [0; 65536];
        loop {
            let n = stream.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            ensure!(data.len() + n <= MAX as usize);
            data.extend_from_slice(&chunk[..n]);
            progress((data.len() as f32 / size as f32).min(1.));
        }
        verify(&manifest, &self.name, &data)?;
        if cfg!(target_os = "macos") {
            let path = stage_dmg(&self.name, &data)?;
            let mut child = Command::new("/usr/bin/open").arg(&path).spawn()?;
            ensure!(child.wait()?.success(), "Не удалось открыть DMG");
            path.keep()?;
            return Ok(child);
        }
        let current = std::env::current_exe()?;
        install_pair(current.parent().context("Путь Koe")?, &data, |exe| {
            // The child waits for EOF before binding IPC and global shortcuts.
            let mut cmd = Command::new(exe);
            cmd.args(gui_args)
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            Ok(cmd.arg("--updated").stdin(Stdio::piped()).spawn()?)
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(version("v1.10.0").unwrap() > version("1.9.9").unwrap());
        assert!(version("v1.2").is_err());
    }
    #[test]
    fn names() {
        for (os, arch, ext) in [
            ("windows", "x86_64", "zip"),
            ("linux", "x86_64", "tar.gz"),
            ("linux", "aarch64", "tar.gz"),
            ("macos", "x86_64", "dmg"),
            ("macos", "aarch64", "dmg"),
        ] {
            assert_eq!(
                filename(os, arch, &version("1.2.3").unwrap()).unwrap(),
                format!(
                    "Koe-1.2.3-{os}-{}.{ext}",
                    if arch == "aarch64" { "arm64" } else { "x64" }
                )
            )
        }
        assert!(filename("windows", "aarch64", &Version::new(1, 0, 0)).is_err())
    }
    #[test]
    fn hashes() {
        let line = format!("{:x}  koe.zip\r\n", Sha256::digest(b"ok"));
        verify(&line, "koe.zip", b"ok").unwrap();
        assert!(verify(&line, "koe.zip", b"bad").is_err());
        assert!(verify(&line, "other", b"ok").is_err());
        assert!(verify(&line.repeat(2), "koe.zip", b"ok").is_err());
    }
    #[test]
    fn macos_image_is_preserved_for_finder() -> Result<()> {
        let name = "Koe-1.2.3-macos-arm64.dmg";
        let data = b"disk image";
        let manifest = format!("{:x}  {name}", Sha256::digest(data));
        verify(&manifest, name, data)?;
        assert!(verify(&manifest, name, b"wrong").is_err());
        assert!(stage_dmg("koe.tar.gz", data).is_err());
        assert!(stage_dmg(name, &[]).is_err());
        let image = stage_dmg(name, data)?;
        assert_eq!(image.extension().unwrap(), "dmg");
        assert_eq!(fs::read(&image)?, data);
        Ok(())
    }
    #[test]
    fn archives() -> Result<()> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        zip.start_file("koe.exe", zip::write::SimpleFileOptions::default())?;
        zip.write_all(b"app")?;
        zip.start_file("koe-ctl.exe", zip::write::SimpleFileOptions::default())?;
        zip.write_all(b"ctl")?;
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(vec![], Default::default()));
        let mut header = tar::Header::new_gnu();
        header.set_size(3);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, "koe", &b"app"[..])?;
        tar.append_data(&mut header, "koe-ctl", &b"ctl"[..])?;
        for (data, win) in [
            (zip.finish()?.into_inner(), true),
            (tar.into_inner()?.finish()?, false),
        ] {
            let mut out = vec![];
            extract(&data, if win { "koe.exe" } else { "koe" }, &mut out)?;
            assert_eq!(out, b"app");
            out.clear();
            extract(&data, if win { "koe-ctl.exe" } else { "koe-ctl" }, &mut out)?;
            assert_eq!(out, b"ctl");
            if win == cfg!(windows) {
                let dir = tempfile::tempdir()?;
                let gui = dir.path().join(if win { "koe.exe" } else { "koe" });
                let ctl = dir.path().join(if win { "koe-ctl.exe" } else { "koe-ctl" });
                fs::write(&gui, b"old")?;
                fs::write(&ctl, b"old")?;
                assert!(install_pair::<()>(dir.path(), &data, |_| bail!("launch")).is_err());
                assert_eq!(fs::read(&gui)?, b"old");
                assert_eq!(fs::read(&ctl)?, b"old");
                install_pair(dir.path(), &data, |_| Ok(()))?;
                assert_eq!(fs::read(&gui)?, b"app");
                assert_eq!(fs::read(&ctl)?, b"ctl");
            }
        }
        Ok(())
    }
    #[test]
    fn swap() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let exe = dir.path().join("koe.exe");
        fs::write(&exe, b"old")?;
        for fail in [true, false] {
            let tmp = tempfile::NamedTempFile::new_in(dir.path())?;
            fs::write(tmp.path(), b"new")?;
            let result = replace(&exe, tmp.into_temp_path(), || {
                ensure!(!fail);
                Ok(())
            });
            assert_eq!(result.is_err(), fail);
            assert_eq!(fs::read(&exe)?, if fail { b"old" } else { b"new" });
            cleanup(&exe);
            assert!(!backup(&exe).exists());
        }
        Ok(())
    }
}
