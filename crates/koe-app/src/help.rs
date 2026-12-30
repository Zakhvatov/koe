use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};

fn flags(specs: &[(&str, &str, &str)]) -> Vec<Value> {
    specs
        .iter()
        .map(|(name, ty, hint)| json!({"name":name,"type":ty,"summary":hint}))
        .collect()
}

fn command(usage: &str, summary: &str, example: &str, flags: &[Value]) -> Value {
    let name = usage.split_whitespace().next().unwrap();
    let arguments = usage
        .split_whitespace()
        .skip(1)
        .map(|arg| {
            let ty = match arg {
                "ID" => "u64",
                "FILE|-" => "path|stdin",
                "TERMS..." => "string[]",
                "VALUE" => "config_keys[key].type",
                _ => "string",
            };
            json!({"name":arg,"type":ty,"required":!arg.starts_with('[')})
        })
        .collect::<Vec<_>>();
    json!({"name":name,"summary":summary,"usage":format!("koe-ctl {usage}"),
        "arguments":arguments,"flags":flags,"examples":[format!("koe-ctl {example} --json")],"subcommands":[]})
}

fn group(name: &str, summary: &str, actions: &[(&str, &str, &str, &[Value])]) -> Value {
    let mut parent = command(name, summary, &format!("{name} {}", actions[0].2), &[]);
    for (usage, desc, example, flags) in actions {
        let mut child = command(usage, desc, &format!("{name} {example}"), flags);
        child["usage"] = json!(format!("koe-ctl {name} {usage}"));
        parent["subcommands"].as_array_mut().unwrap().push(child);
    }
    parent
}

fn commands() -> Vec<Value> {
    let stop = [
        json!({"name":"--wait","type":"bool","default":false,"summary":"дождаться текста"}),
        json!({"name":"--timeout","type":"u64","default":30,"summary":"ожидание в секундах, 1..86400"}),
    ];
    let mut actions: Vec<(&str, &str, &str, &[Value])> = vec![
        ("start", "Начать запись", "start", &[]),
        (
            "stop",
            "Остановить запись",
            "stop --wait --timeout 30",
            &stop,
        ),
        ("toggle", "Начать или остановить", "toggle", &[]),
        ("cancel", "Отменить запись", "cancel", &[]),
    ];
    let record = group("record", "Управление записью", &actions);
    actions.push(("history", "Открыть историю", "history", &[]));
    let trigger = group(
        "trigger",
        "Команды для системных сочетаний клавиш",
        &actions,
    );
    let inference = flags(&[
        ("--lang", "string", "ru|en|uk"),
        ("--beam", "integer", "ширина поиска 1..8"),
        ("--threads", "integer|string", "0..8|auto"),
        ("--vocab", "string", "термины через запятую"),
    ]);
    let mut file = inference.clone();
    file.extend(flags(&[
        ("--context", "string", "заголовок окна"),
        ("--score", "number", "вес контекста 0..5"),
        ("--save", "bool", "сохранить текст и WAV"),
        (
            "--timestamps",
            "bool",
            "показать время слов в текстовом выводе",
        ),
    ]));
    vec![
        command("status", "Состояние трея и модели", "status", &[]),
        record,
        trigger,
        group(
            "pause",
            "Пауза горячей клавиши",
            &[
                ("on", "Включить паузу", "on", &[]),
                ("off", "Снять паузу", "off", &[]),
                ("toggle", "Переключить", "toggle", &[]),
            ],
        ),
        command(
            "transcribe FILE|-",
            "Распознать аудиофайл или stdin",
            "transcribe voice.ogg --lang ru",
            &file,
        ),
        group(
            "config",
            "Настройки профиля",
            &[
                ("show", "Показать настройки", "show", &[]),
                ("keys", "Типы и допустимые значения", "keys", &[]),
                ("get KEY", "Прочитать значение", "get language", &[]),
                ("set KEY VALUE", "Изменить значение", "set language ru", &[]),
                ("reset", "Вернуть значения по умолчанию", "reset", &[]),
            ],
        ),
        group(
            "vocab",
            "Словарь терминов",
            &[
                ("list", "Показать словарь", "list", &[]),
                ("add TERMS...", "Добавить термины", "add GitLab MCP", &[]),
                ("remove TERMS...", "Убрать термины", "remove GitLab", &[]),
                ("clear", "Очистить словарь", "clear", &[]),
            ],
        ),
        command("devices", "Микрофоны", "devices", &[]),
        group(
            "history",
            "История диктовки",
            &[
                (
                    "list",
                    "Найти записи",
                    "list --limit 5",
                    &flags(&[
                        ("--limit", "usize", "число записей"),
                        ("--query", "string", "текст или заголовок"),
                        ("--status", "string", "ok|empty|failed"),
                    ]),
                ),
                ("show ID", "Показать запись", "show 42", &[]),
                (
                    "polish ID",
                    "Отполировать исходный текст записи",
                    "polish 42",
                    &[],
                ),
                ("copy ID", "Скопировать", "copy 42", &[]),
                ("insert ID", "Вставить", "insert 42", &[]),
                (
                    "rerun ID",
                    "Распознать WAV повторно",
                    "rerun 42 --lang en",
                    &inference,
                ),
                ("delete ID", "Удалить запись и WAV", "delete 42", &[]),
                ("clear", "Удалить всю историю", "clear", &[]),
                ("open", "Открыть окно истории", "open", &[]),
            ],
        ),
        group(
            "polish",
            "Локальная или внешняя правка текста",
            &[
                (
                    "status",
                    "Модели, активный процесс и прогресс",
                    "status",
                    &[],
                ),
                (
                    "download MODEL",
                    "Скачать qwen3-4b или t-lite-2.1 и runtime",
                    "download qwen3-4b",
                    &[],
                ),
                ("cancel", "Отменить загрузку в трее", "cancel", &[]),
                (
                    "delete MODEL",
                    "Выгрузить и удалить GGUF",
                    "delete t-lite-2.1",
                    &[],
                ),
                ("unload", "Остановить llama-server", "unload", &[]),
                (
                    "text TEXT",
                    "Отредактировать текст",
                    "text \"ну типа привет\" --mode fillers",
                    &flags(&[("--mode", "string", "fillers|punctuation|formal")]),
                ),
            ],
        ),
        group(
            "models",
            "Файлы модели",
            &[
                ("status", "Проверить файлы", "status", &[]),
                ("download", "Скачать недостающие файлы", "download", &[]),
            ],
        ),
        group(
            "update",
            "Обновления GitHub",
            &[
                ("check", "Найти новую версию", "check", &[]),
                (
                    "apply",
                    "Обновить после выхода из трея, на macOS открыть DMG",
                    "apply",
                    &[],
                ),
            ],
        ),
        group(
            "ui",
            "Открыть окно",
            &[
                ("settings", "Настройки", "settings", &[]),
                ("dictionary", "Словарь", "dictionary", &[]),
                ("history", "История", "history", &[]),
                ("polishing", "Полишинг", "polishing", &[]),
            ],
        ),
        command(
            "open [TAB]",
            "Открыть settings, dictionary, history или polishing",
            "open dictionary",
            &[],
        ),
        command("quit", "Завершить трей", "quit", &[]),
        command("help [COMMAND]", "Справка по командам", "help record", &[]),
        command("--version", "Версия Koe", "--version", &[]),
    ]
}

fn show(cmd: &Value) {
    println!(
        "  {} — {}",
        cmd["usage"].as_str().unwrap(),
        cmd["summary"].as_str().unwrap()
    );
    for flag in cmd["flags"].as_array().unwrap() {
        println!(
            "    {} <{}>  {}",
            flag["name"].as_str().unwrap(),
            flag["type"].as_str().unwrap(),
            flag["summary"].as_str().unwrap()
        );
    }
    println!("    Например  {}", cmd["examples"][0].as_str().unwrap());
}

pub fn print(args: &[&str], json_mode: bool) -> Result<()> {
    let args = if args.contains(&"--help") || args.contains(&"-h") {
        args
    } else {
        args.strip_prefix(&["help"]).unwrap_or(args)
    };
    let path: Vec<_> = args
        .iter()
        .copied()
        .filter(|s| !matches!(*s, "--help" | "-h" | "--help-json"))
        .collect();
    ensure!(path.len() <= 2, "Expected help [command [action]]");
    let mut list = commands();
    if let Some(name) = path.first() {
        list.retain(|c| c["name"] == *name);
        let cmd = list.first_mut().context("Unknown command")?;
        if let Some(action) = path.get(1) {
            let children = cmd["subcommands"].as_array_mut().unwrap();
            children.retain(|c| c["name"] == *action);
            ensure!(!children.is_empty(), "Unknown action");
        }
    }
    let global = flags(&[
        ("--json", "bool", "один объект в stdout"),
        ("--config-dir", "path", "профиль"),
        ("--models-dir", "path", "модели"),
        ("--ipc-addr", "string", "адрес трея"),
        ("--help", "bool", "справка (-h)"),
        ("--help-json", "bool", "справка JSON"),
        ("--version", "bool", "версия (-V)"),
    ]);
    let version = env!("CARGO_PKG_VERSION");
    if json_mode {
        let schema = json!({
            "ok":true,"binary":"koe-ctl","version":version,
            "summary":"AI-first CLI for Koe offline voice typing (TinyASR, 0 MB VRAM)",
            "global_flags":global,"exit_codes":{"0":"success","1":"error ({ok:false, error} when --json)"},
            "ipc":{"transport":"Windows loopback TCP / Unix domain socket","protocol":"newline-delimited JSON",
                "offline_commands":["status","config","vocab","devices","transcribe","models","polish","update","history except open","help","--version"],
                "live_commands":["record","trigger","pause","ui","history open","quit"]},
            "commands":list,"config_keys":crate::options::keys(),
            "agent_quickstart":["koe-ctl status --json","koe-ctl help --json","koe-ctl config set language ru --json","koe-ctl config set server.enabled true --json",
                "koe-ctl vocab add GitLab MCP --json","koe-ctl record start --json && koe-ctl record stop --wait --json",
                "koe-ctl transcribe voice.ogg --lang ru --json"]
        });
        println!("{schema}");
    } else {
        println!(
            "koe-ctl {version} [--json] [--config-dir DIR] [--models-dir DIR] [--ipc-addr ADDRESS]"
        );
        for cmd in list {
            if path.is_empty() {
                println!(
                    "  {:16} {}",
                    cmd["name"].as_str().unwrap(),
                    cmd["summary"].as_str().unwrap()
                );
            } else {
                if path.len() == 1 {
                    show(&cmd);
                }
                for child in cmd["subcommands"].as_array().unwrap() {
                    show(child);
                }
            }
        }
        println!("koe-ctl help <команда> · Для AI-агентов: koe-ctl help --json");
    }
    Ok(())
}
