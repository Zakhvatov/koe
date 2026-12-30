use anyhow::Result;

fn gui_path() -> Result<std::path::PathBuf> {
    Ok(std::env::current_exe()?.with_file_name(format!("koe{}", std::env::consts::EXE_SUFFIX)))
}

#[cfg(windows)]
pub fn set(on: bool) -> Result<()> {
    use winreg::{enums::*, RegKey};
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")?;
    if on {
        key.set_value("Koe", &format!("\"{}\"", gui_path()?.display()))?
    } else if let Err(e) = key.delete_value("Koe") {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e.into());
        }
    }
    Ok(())
}
#[cfg(unix)]
pub fn set(on: bool) -> Result<()> {
    use std::{fs, path::PathBuf};
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let exe = gui_path()?.display().to_string();
    #[cfg(target_os = "linux")]
    let (file, data) = (
        home.join(".config/autostart/koe.desktop"),
        format!(
            "[Desktop Entry]\nType=Application\nName=Koe\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\nStartupNotify=false\n",
            exe.replace('%', "%%").replace('"', "\\\"")
        ),
    );
    #[cfg(target_os = "macos")]
    let (file, data) = (
        home.join("Library/LaunchAgents/dev.koe.agent.plist"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>Label</key><string>dev.koe.agent</string><key>ProgramArguments</key><array><string>{}</string></array><key>RunAtLoad</key><true/></dict></plist>"#,
            exe.replace('&', "&amp;").replace('<', "&lt;")
        ),
    );
    if on {
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, data)?
    } else if file.try_exists()? {
        fs::remove_file(file)?
    }
    Ok(())
}
