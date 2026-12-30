# Управление Koe через koe-ctl

Запустите `koe` без аргументов для диктовки из трея. Для терминала, SSH и скриптов используйте `koe-ctl`. На Windows у него консольная подсистема, а у релизного `koe.exe` графическая. На macOS и Linux `koe <команда>` выполняет тот же запрос, что и `koe-ctl <команда>`, без запуска трея.

| Установка | Клиент |
|---|---|
| Windows NSIS | `%LOCALAPPDATA%\Programs\Koe\koe-ctl.exe` (в новом терминале доступен через PATH) |
| Windows ZIP | `.\koe-ctl.exe` рядом с `koe.exe` |
| macOS | `/Applications/Koe.app/Contents/MacOS/koe-ctl` |
| Linux DEB | `/usr/local/bin/koe-ctl` |
| Linux tar.gz | `./koe-ctl` в распакованном каталоге |

Если каталог отсутствует в PATH, укажите полный путь или добавьте каталог клиента. Например, на macOS выполните `export PATH="/Applications/Koe.app/Contents/MacOS:$PATH"`.

## Первый запрос агента

```sh
koe-ctl help --json
koe-ctl help record --json
koe-ctl record stop --help
koe-ctl status --json
```

`--help-json` возвращает ту же схему, что и `help --json`. Поле `commands` содержит синтаксис, позиционные аргументы, флаги, примеры и вложенные действия. `config_keys` задаёт допустимые типы и диапазоны. Смотрите также `global_flags`, `exit_codes`, `ipc` и `agent_quickstart`. Для текста используйте `--help`, `help <команда>` или `<команда> --help`. Версию показывает `--version` или `-V`.

Ставьте `--json` до или после команды. Читайте один объект из stdout и проверяйте код завершения. Успех возвращает 0 и `"ok":true`, ошибка — 1 и `{"ok":false,"error":"…"}`. У выключенного трея `status` успешно возвращает `"running":false`. Перед записью проверьте `running` и `ready`.

## Запись и управление треем

```sh
koe-ctl record start --json
# Продиктуйте фразу
koe-ctl record stop --wait --timeout 30 --json
```

| Команда | Действие |
|---|---|
| `record start`, `stop`, `toggle`, `cancel` | Начать, завершить, переключить или отменить запись |
| `trigger start`, `stop`, `toggle`, `cancel`, `history` | Для сочетаний клавиш, в том числе в Wayland |
| `pause on`, `off`, `toggle` | Приостановить или вернуть горячую клавишу |
| `ui settings`, `ui dictionary`, `ui history`, `ui polishing` | Открыть нужную вкладку. Также доступны `open [вкладка]` и `history open` |
| `quit` | Завершить трей |

Оба варианта `stop` принимают `--wait` и `--timeout` в секундах от 1 до 86400, по умолчанию 30. С ожиданием проверьте `status`, `text`, `pasted`, `audio_ms` и `finish_ms`. Учитывайте, что результат может быть вставлен в активное окно.

## Настройки и словарь

```sh
koe-ctl devices --json
koe-ctl config keys --json
koe-ctl config show --json
koe-ctl config get language
koe-ctl config set language ru --json
koe-ctl config set hotkey.mode toggle
koe-ctl config set hotkey Ctrl+Shift+Space
koe-ctl config set history_hotkey Ctrl+Alt+H
koe-ctl vocab add GitLab MCP --json
koe-ctl vocab list
koe-ctl vocab remove GitLab
```

`config reset` возвращает значения по умолчанию, `vocab clear` очищает словарь. Команды работают без трея. Если активен тот же профиль, клиент запрашивает перечитывание данных (`reloaded`). Изменение `autostart` затрагивает ОС.

В настройках нажмите на текущую клавишу и введите сочетание. Отпустите одиночный модификатор для назначения, нажмите Esc для отмены. Windows поддерживает боковые кнопки `Mouse4` и `Mouse5`. В Linux для трея нужен StatusNotifierItem, при отсутствии панели открывайте окно командой `koe-ctl ui settings`.

Раздел `polishing` сохраняет настройки следующего этапа. Скачивание GGUF, запуск модели и отправка текста во внешний API ещё не подключены. Значения `polishing.mode`, `polishing.model`, `polishing.device` и остальных полей перечислены в `koe-ctl config keys --json`. Ноль в `polishing.idle_unload_minutes` отключает автовыгрузку. Ключи API хранятся в профиле. Удалите их перед публикацией вывода `config show`.

## Локальный OpenAI-compatible сервер

Запустите Koe в трее. В Orca Desktop выберите **Настройки → Голос → Облако → OpenAI-compatible**. Для Orca и других приложений укажите URL `http://127.0.0.1:2610/v1`, модель `koe` и любой ключ, если клиент требует его. При заданном `server.api_key` используйте этот ключ для всех запросов в заголовке `Authorization: Bearer <ключ>`.

```sh
koe-ctl config set server.enabled true
koe-ctl status --json
curl http://127.0.0.1:2610/healthz
curl http://127.0.0.1:2610/v1/models
curl -F model=koe -F language=en -F file=@speech.wav http://127.0.0.1:2610/v1/audio/transcriptions
```

Сервер выключен по умолчанию. Изменения `server.enabled` и `server.port` (1024–65535) применяются сразу. В `status --json` проверьте `server.listening`, `server.url`, `server.error` и `server.auth_required`. Без ключа доступ есть у всех локальных процессов. Задайте ключ в окне настроек. Он хранится в профиле в открытом виде. Для отключения проверки используйте `koe-ctl config set server.api_key off`.

Обязательное поле multipart — `file`. Лимит тела запроса 50 МиБ, длительность до часа. Для PCM/float WAV достаточно Koe, для WebM, OGG, Opus, MP3, M4A и FLAC нужен ffmpeg в PATH. Имя `model` произвольное. Язык `language` по умолчанию берётся из настроек, поддерживаются `ru`, `en`, `uk` и локали вроде `en-US`. Поле `prompt` дополняет словарь на один запрос. Значения `response_format` — `json` (по умолчанию), `verbose_json`, `text`, `srt`, `vtt`.

При включённых `save_history` и `server.save_to_history` Koe сохраняет текст и WAV 16 кГц с пометкой API, включая случаи, когда запись микрофона в историю отключена. Для отключения истории API выполните `koe-ctl config set server.save_to_history false`.

## Транскрибация файлов

```sh
koe-ctl models status --json
koe-ctl models download
koe-ctl transcribe voice.ogg --lang ru --json
koe-ctl transcribe speech.wav --lang en --beam 4 --threads auto --timestamps
koe-ctl transcribe voice.wav --vocab "GitLab,MCP" --context "Issue" --score 2 --save
cat speech.wav | koe-ctl transcribe - --lang en --json
```

Команды работают без трея. Для загрузки недостающих моделей требуется сеть. PCM и float WAV читаются напрямую, для прочих файлов нужен `ffmpeg` в PATH. На stdin подавайте WAV через двоичный поток (пример выше для bash). Языки — `ru`, `en`, `uk`. Ширина поиска — 1–8, потоки — 0–8 или `auto`, вес контекста — 0–5.

В текстовом режиме `--timestamps` показывает время каждого слова. JSON всегда содержит `words` с границами в секундах, `text`, `audio_ms`, `infer_ms`, `rtf` и `speed_x`. Флаг `--save` сохраняет текст и WAV даже при отключённой автоматической истории.

## История и обновления

Подставьте числовой ID из первой команды.

```sh
koe-ctl history list --limit 10 --query GitLab --status ok --json
koe-ctl history show 42
koe-ctl history rerun 42 --lang uk --beam 4 --threads 2 --vocab GitLab
koe-ctl history copy 42
koe-ctl history insert 42
koe-ctl update check --json
```

Фильтр статуса принимает `ok`, `empty` или `failed`. Для повтора нужен сохранённый WAV. Копирование и вставка требуют графической сессии. `history delete ID` удаляет запись вместе с аудио, `history clear` удаляет всё. Уменьшение `history_limit` также удаляет старые записи.

Перед `koe-ctl update apply --json` завершите трей. После проверки SHA-256 в Windows и Linux обновляются оба бинарника, затем запускается GUI. Нужна запись в каталог установки. Для системного DEB используйте новый пакет. На macOS `installer_opened:true` означает, что образ открыт в Finder. Перетащите Koe.app в «Программы».

## Профили и IPC

| Флаг | Переменная | Назначение |
|---|---|---|
| `--config-dir` | `KOE_CONFIG_DIR` | Каталог с `config.toml`, `history.json` и `recordings/<id>.wav` |
| `--models-dir` | `KOE_MODELS_DIR` | Независимый каталог моделей |
| `--ipc-addr` | `KOE_IPC_ADDR` | TCP-адрес Windows или путь к Unix-сокету |

Для изолированной сессии задайте одинаковые параметры трею и клиенту. Смена каталога профиля сама по себе не меняет адрес IPC. В Windows по умолчанию используется `127.0.0.1:39487`, доступный другим пользователям компьютера, без аутентификации. В Unix используется `$XDG_RUNTIME_DIR/.koe.sock`, при отсутствии переменной — `$HOME/.koe.sock`.

Одно соединение передаёт один запрос и один ответ, каждый в виде строки JSON в UTF-8 с завершающим LF. Ниже три независимых запроса.

```jsonl
{"cmd":"status"}
{"cmd":"pause","mode":"on"}
{"cmd":"record_stop","wait":true,"timeout_ms":30000}
```

Ответ на паузу имеет вид `{"type":"paused","paused":true}`. Клиент преобразует его в `{"ok":true,"paused":true}`. Полная [схема Request и Response](../crates/koe-platform/src/ipc.rs) включает также перезагрузку настроек, истории и управление окнами.

## Проверка интерфейса

```sh
koe --smoke-overlay --theme dark --scale 2 --screenshot overlay.png
koe --smoke-settings --tab 2 --theme light --scale 2 --screenshot history.png
```

Снимок настроек на Windows использует настоящее окно Native Shell и требует графической сессии. Номера вкладок от 0 до 3 соответствуют порядку в окне. На macOS и Linux для снимка используйте системную утилиту. Оверлей на Linux требует дисплей или `xvfb-run -a`.
