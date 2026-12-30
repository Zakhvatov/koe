<p align="center"><img src="docs/assets/logo.png" width="112" alt="Koe"></p>
<h1 align="center">Koe · 声</h1>
<p align="center">Speak Russian, English or Ukrainian. Koe types into your active window.</p>
<p align="center">
  <a href="https://github.com/d0kur0/koe/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/d0kur0/koe?color=7161eb"></a>
  <a href="https://github.com/d0kur0/koe/actions/workflows/release.yml"><img alt="Build and release" src="https://github.com/d0kur0/koe/actions/workflows/release.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="Apache-2.0" src="https://img.shields.io/badge/license-Apache--2.0-blue"></a>
  <img alt="Windows · macOS · Linux" src="https://img.shields.io/badge/platform-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-24242a">
  <img alt="0 MB VRAM" src="https://img.shields.io/badge/VRAM-0%20MB-15803d">
</p>
<p align="center">
  <a href="https://github.com/d0kur0/koe/releases/latest">Download</a> ·
  <a href="#install">Install</a> ·
  <a href="#first-launch-on-macos">First launch on macOS</a> ·
  <a href="docs/CLI.md">Using koe-ctl</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="docs/RELEASING.md">Releases</a> ·
  <a href="https://github.com/d0kur0/koe/issues">Report a bug</a> ·
  <a href="README.md">Русский</a>
</p>

Focus a text field, hold **Right Alt** (**Right Option** on Mac) and speak. Release to paste. TinyASR runs on the CPU with **0 MB VRAM**. Once the models are downloaded, dictation works offline.

For optional text editing, open the polishing tab, download Qwen3-4B or T-lite-it-2.1 and enable automatic polishing. Koe installs llama.cpp, starts the model on GPU or CPU on demand and unloads it after five idle minutes by default. History retains the original transcript when enabled. Run `koe-ctl help polish` for CLI options.

## Features

| | |
|---|---|
| Dictation | A floating overlay shows the audio level, language, timer and partial transcript. Hold or toggle the hotkey. |
| Vocabulary | Add names and terms. Disable window title hints for sensitive work. |
| Paste | Restore the previous clipboard text after pasting or use copy-only mode. Images and formatting cannot be restored. |
| History | **Ctrl+Alt+H** opens search, WAV playback and transcription with an updated vocabulary. |
| Updates | Koe checks GitHub at startup and verifies SHA-256 before installation. Set `auto_check_updates = false` to disable background checks. |

The last 50 recordings are stored locally **without encryption** by default. Turning off history affects future entries. Clear history to remove existing audio and text.

## Install

Open the [latest release](https://github.com/d0kur0/koe/releases/latest) and compare the file hash against `SHA256SUMS.txt`. Koe has no paid Windows or Apple signing certificates.

| System | File | Package |
|---|---|---|
| Windows 10 / 11 x64 | `Koe-…-windows-x64-setup.exe` | Per-user installer |
| Windows 10 / 11 x64 | `Koe-…-windows-x64.zip` | Portable archive |
| macOS | `Koe-…-macos-arm64.dmg` | Apple Silicon (M1 / M2 / M3 / M4) |
| macOS | `Koe-…-macos-x64.dmg` | Intel |
| Linux x64 | `Koe-…-linux-x64.deb` | Debian / Ubuntu / Mint |
| Linux x64 | `Koe-…-linux-x64.tar.gz` | Archive |
| Linux ARM64 | `Koe-…-linux-arm64.tar.gz` | Archive |

**Windows.** Run the installer or extract the ZIP and open `koe.exe`. If SmartScreen blocks a verified file, choose More info → Run anyway. The installer adds `koe-ctl` to your user PATH. Open a new terminal.

**Linux.** The Ubuntu 24.04 x64 build requires glibc 2.39 or later. Run `sudo apt install ./Koe-*-linux-x64.deb` or extract the archive to a writable directory and run `./koe`. For the archive, install `libgtk-4-1` (GTK 4.14+) and `libxkbcommon-x11-0`. The tray requires a StatusNotifierItem host. Without one, open settings with `koe-ctl ui settings`. On Wayland, bind `koe-ctl trigger toggle` to a desktop shortcut. Pasting with `wtype` requires compositor support for virtual keyboards. Otherwise use copy-only mode. Upgrade system installs with a new DEB.

Choose the language and microphone in settings. Click the hotkey and press a combination, or press and release a single modifier. Esc cancels capture. Settings are in Russian. Wait for the first [TinyASR download](https://huggingface.co/TelegramMessenger/TinyASR/tree/main/models). For offline setup point `KOE_MODELS_DIR` at a directory containing unpacked `en-ru-uk.tzf`, `silero_vad.onnx` and `tinypar.tpar`.

## First launch on macOS

Check your chip under  → About This Mac. Open the DMG and drag Koe.app to Applications. The app is ad-hoc signed without notarization. If macOS blocks your verified copy, remove quarantine in Terminal.

```sh
xattr -dr com.apple.quarantine /Applications/Koe.app
```

If permission is denied, use `sudo`. Password characters are hidden as you type.

```sh
sudo xattr -dr com.apple.quarantine /Applications/Koe.app
```

In Privacy & Security, grant Microphone and Accessibility permissions. Window titles may require Screen Recording permission.

## AI-first CLI (`koe-ctl`)

Start the tray for recording. File transcription works independently. OGG requires `ffmpeg` on PATH.

```sh
koe-ctl help --json
koe-ctl status --json
koe-ctl record start
koe-ctl record stop --wait --json
koe-ctl transcribe voice.ogg --lang ru --json
```

[Client paths, commands and IPC protocol (Russian)](docs/CLI.md)

## Local OpenAI-compatible server

Start Koe in the tray and enable the server under General or run `koe-ctl config set server.enabled true`. In Orca Desktop, open **Settings → Voice → Cloud → OpenAI-compatible**. For Orca and other clients, set the base URL to `http://127.0.0.1:2610/v1` and the model to `koe`. Enter any placeholder if a key is required, or use the key you configured in Koe.

The server shares the loaded model. By default, Koe saves the transcript and WAV while both history settings are enabled. See [requests and options](docs/CLI.md#локальный-openai-compatible-сервер).

## Screenshots

<details>
<summary>Overlay</summary>

<img src="docs/assets/overlay-dark.png" width="48%" alt="Dictation in dark mode">
<img src="docs/assets/overlay-light.png" width="48%" alt="Dictation in light mode">

| Polishing | Error with retry |
| --- | --- |
| <img src="docs/assets/overlay-polishing.png" alt="Polishing pill"> | <img src="docs/assets/overlay-error-retry.png" alt="Dictation error with a Retry button"> |
</details>

<details>
<summary>Settings</summary>

| General | Dictionary | Polishing |
| --- | --- | --- |
| <img src="docs/assets/settings-general-dark.png" alt="General settings"> | <img src="docs/assets/settings-dictionary-dark.png" alt="Dictionary of terms"> | <img src="docs/assets/settings-polishing-dark.png" alt="Polishing with Qwen3-4B installed"> |
</details>

<details>
<summary>History</summary>

<img src="docs/assets/settings-history-dark.png" width="48%" alt="Polished entry in dark history">
<img src="docs/assets/settings-history-light.png" width="48%" alt="Polished entry in light history">
</details>

## Build and documentation

Use stable Rust with MSVC Build Tools and the Windows SDK on Windows or Xcode Command Line Tools on macOS. See the [workflow](.github/workflows/release.yml) for Ubuntu dependencies.

```sh
cargo build --release --locked
cargo test --workspace --locked
```

[CLI](docs/CLI.md) · [Releasing](docs/RELEASING.md) · [CHANGELOG](CHANGELOG.md)

[Apache-2.0](LICENSE) · [TinyASR](vendor/tinyasr/LICENSE) · [Inter](crates/koe-app/assets/fonts/OFL.txt) · [JetBrains Mono](crates/koe-app/assets/fonts/JetBrainsMono-OFL.txt)
