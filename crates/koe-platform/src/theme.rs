#[cfg(windows)]
pub fn dark() -> bool {
    use winreg::{enums::*, RegKey};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
        .unwrap_or(1)
        == 0
}
#[cfg(unix)]
pub fn dark() -> bool {
    #[cfg(target_os = "macos")]
    let args = ["defaults", "read", "-g", "AppleInterfaceStyle"];
    #[cfg(target_os = "linux")]
    let args = [
        "gsettings",
        "get",
        "org.gnome.desktop.interface",
        "color-scheme",
    ];
    std::process::Command::new(args[0])
        .args(&args[1..])
        .output()
        .is_ok_and(|o| {
            String::from_utf8_lossy(&o.stdout)
                .to_lowercase()
                .contains("dark")
        })
}
