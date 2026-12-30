<p align="center"><img src="docs/assets/logo.png" width="112" alt="Koe"></p>
<h1 align="center">Koe · 声</h1>
<p align="center">Говорите по-русски, по-английски или по-украински. Koe печатает в активном окне.</p>
<p align="center">
  <a href="https://github.com/d0kur0/koe/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/d0kur0/koe?color=7161eb"></a>
  <a href="https://github.com/d0kur0/koe/actions/workflows/release.yml"><img alt="Build and release" src="https://github.com/d0kur0/koe/actions/workflows/release.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="Apache-2.0" src="https://img.shields.io/badge/license-Apache--2.0-blue"></a>
  <img alt="Windows · macOS · Linux" src="https://img.shields.io/badge/platform-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-24242a">
  <img alt="0 MB VRAM" src="https://img.shields.io/badge/VRAM-0%20MB-15803d">
</p>
<p align="center">
  <a href="https://github.com/d0kur0/koe/releases/latest">Скачать</a> ·
  <a href="#установка">Установка</a> ·
  <a href="#первый-запуск-на-macos">Первый запуск на macOS</a> ·
  <a href="docs/CLI.md">Управление через koe-ctl</a> ·
  <a href="#интерфейс">Интерфейс</a> ·
  <a href="docs/RELEASING.md">Релизы</a> ·
  <a href="https://github.com/d0kur0/koe/issues">Сообщить об ошибке</a> ·
  <a href="README.en.md">English</a>
</p>

Поставьте курсор в поле ввода, удерживайте **правый Alt** (на Mac **правый Option**) и говорите. Отпустите клавишу, чтобы вставить текст. TinyASR распознаёт речь на CPU с **0 МБ VRAM**. После загрузки моделей диктовка работает без интернета.

Для [правки текста](docs/CLI.md#полишинг-диктовки) откройте «Полишинг», скачайте Qwen3-4B или T-lite-it-2.1 и включите правку после диктовки. Koe сам установит llama.cpp. Модель запускается по запросу на GPU или CPU и по умолчанию выгружается через пять минут простоя. Исходная расшифровка остаётся в истории, если она включена.

## Что умеет

| | |
|---|---|
| Диктовка | Капсула показывает уровень сигнала, язык, таймер и текст по мере распознавания. Выберите удержание или переключение клавишей. |
| Словарь | Добавляйте имена и термины. Для конфиденциальной работы отключите подсказки из заголовка окна. |
| Вставка | Вставляйте текст с восстановлением прежнего текста буфера или выберите «Только буфер». Изображения и форматирование не восстанавливаются. |
| История | **Ctrl+Alt+H** открывает поиск, прослушивание WAV и повторное распознавание с новым словарём. |
| Обновления | Koe проверяет GitHub при запуске. Перед установкой сверяет SHA-256. Фоновую проверку отключает `auto_check_updates = false`. |

По умолчанию последние 50 записей хранятся локально **без шифрования**. Отключение сохранения действует на будущие записи. Чтобы удалить старые WAV и тексты, очистите историю.

## Установка

Откройте [последний релиз](https://github.com/d0kur0/koe/releases/latest) и сверьте SHA-256 выбранного файла с `SHA256SUMS.txt`. У проекта нет платных сертификатов издателя Windows и Apple.

| Система | Файл | Вариант |
|---|---|---|
| Windows 10 / 11 x64 | `Koe-…-windows-x64-setup.exe` | Установщик без прав администратора |
| Windows 10 / 11 x64 | `Koe-…-windows-x64.zip` | Портативная версия |
| macOS | `Koe-…-macos-arm64.dmg` | Apple Silicon (M1 / M2 / M3 / M4) |
| macOS | `Koe-…-macos-x64.dmg` | Intel |
| Linux x64 | `Koe-…-linux-x64.deb` | Debian / Ubuntu / Mint |
| Linux x64 | `Koe-…-linux-x64.tar.gz` | Архив |
| Linux ARM64 | `Koe-…-linux-arm64.tar.gz` | Архив |

**Windows.** Запустите установщик или распакуйте ZIP и откройте `koe.exe`. Если SmartScreen блокирует проверенный файл, выберите «Подробнее» → «Выполнить в любом случае». Установщик добавляет `koe-ctl` в PATH пользователя. Откройте новый терминал.

**Linux.** Сборка x64 для Ubuntu 24.04 требует glibc 2.39 или новее. Установите пакет командой `sudo apt install ./Koe-*-linux-x64.deb` либо распакуйте архив в доступную для записи папку и запустите `./koe`. Для архива установите `libgtk-4-1` (GTK 4.14+) и `libxkbcommon-x11-0`. Для трея нужна панель с поддержкой StatusNotifierItem. Без неё откройте настройки через `koe-ctl ui settings`. В Wayland привяжите `koe-ctl trigger toggle` к системному сочетанию клавиш. Для вставки через `wtype` композитор должен поддерживать виртуальную клавиатуру. Иначе выберите «Только буфер». Обновляйте системную установку через новый DEB.

В настройках выберите язык и микрофон. Нажмите на горячую клавишу и введите сочетание. Для одиночного модификатора нажмите и отпустите его. Esc отменяет назначение. Интерфейс настроек на русском. При первом запуске дождитесь загрузки [моделей TinyASR](https://huggingface.co/TelegramMessenger/TinyASR/tree/main/models). Для автономного запуска задайте `KOE_MODELS_DIR` с распакованными файлами `en-ru-uk.tzf`, `silero_vad.onnx` и `tinypar.tpar`.

## Первый запуск на macOS

Проверьте чип в  → «Об этом Mac». Откройте DMG и перетащите Koe.app в «Программы». Приложение подписано ad-hoc без notarization. Если macOS блокирует проверенную копию, снимите карантин в Терминале.

```sh
xattr -dr com.apple.quarantine /Applications/Koe.app
```

Если прав недостаточно, повторите команду с `sudo`. Символы пароля при вводе не отображаются.

```sh
sudo xattr -dr com.apple.quarantine /Applications/Koe.app
```

В «Конфиденциальность и безопасность» разрешите Koe доступ к микрофону и включите «Универсальный доступ» (Accessibility). Для чтения заголовков может понадобиться разрешение на запись экрана.

## AI-first CLI (`koe-ctl`)

Сначала запустите трей для записи. Транскрибация файлов работает отдельно. Для OGG нужен `ffmpeg` в PATH.

```sh
koe-ctl help --json
koe-ctl status --json
koe-ctl record start
koe-ctl record stop --wait --json
koe-ctl transcribe voice.ogg --lang ru --json
```

[Пути к клиенту, все команды и протокол IPC](docs/CLI.md)

## Локальный OpenAI-compatible сервер

Запустите Koe в трее и включите сервер в «Основное» или командой `koe-ctl config set server.enabled true`. В Orca Desktop откройте **Настройки → Голос → Облако → OpenAI-compatible**. В Orca и других клиентах укажите базовый URL `http://127.0.0.1:2610/v1` и модель `koe`. Если поле ключа обязательно, введите любое значение. Если задали ключ в Koe, используйте его.

Сервер использует уже загруженную модель. По умолчанию Koe сохраняет текст и WAV в истории, пока включены обе настройки истории. [Примеры запросов и параметры](docs/CLI.md#локальный-openai-compatible-сервер).

## Интерфейс

<details>
<summary>Оверлей</summary>

<img src="docs/assets/overlay-dark.png" width="48%" alt="Диктовка в тёмной теме">
<img src="docs/assets/overlay-light.png" width="48%" alt="Диктовка в светлой теме">

| Полировка | Ошибка с повтором |
| --- | --- |
| <img src="docs/assets/overlay-polishing.png" alt="Пилюля полировки"> | <img src="docs/assets/overlay-error-retry.png" alt="Ошибка диктовки с кнопкой Повторить"> |
</details>

<details>
<summary>Настройки</summary>

| Основное | Словарь | Полишинг |
| --- | --- | --- |
| <img src="docs/assets/settings-general-dark.png" alt="Основные настройки"> | <img src="docs/assets/settings-dictionary-dark.png" alt="Словарь терминов"> | <img src="docs/assets/settings-polishing-dark.png" alt="Полишинг с установленной Qwen3-4B"> |
</details>

<details>
<summary>История</summary>

<img src="docs/assets/settings-history-dark.png" width="48%" alt="История с отполированной записью в тёмной теме">
<img src="docs/assets/settings-history-light.png" width="48%" alt="История с отполированной записью в светлой теме">
</details>

## Сборка и документация

Нужны стабильный Rust, MSVC Build Tools и Windows SDK на Windows или Xcode Command Line Tools на macOS. Зависимости Ubuntu указаны в [workflow](.github/workflows/release.yml).

```sh
cargo build --release --locked
cargo test --workspace --locked
```

[CLI](docs/CLI.md) · [Релизы](docs/RELEASING.md) · [CHANGELOG](CHANGELOG.md)

[Apache-2.0](LICENSE) · [TinyASR](vendor/tinyasr/LICENSE) · [Inter](crates/koe-app/assets/fonts/OFL.txt) · [JetBrains Mono](crates/koe-app/assets/fonts/JetBrainsMono-OFL.txt)
