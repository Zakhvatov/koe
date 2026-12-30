# Релизы Koe

Версию определяет semantic-release по коммитам после последнего тега `vX.Y.Z`. Вручную поднимать версию перед push не требуется.

| Conventional Commits | Изменение |
|---|---|
| `fix(scope): …`, `perf(scope): …` | patch |
| `feat(scope): …` | minor |
| `feat(scope)!: …` или футер `BREAKING CHANGE: …` | major |
| `docs:`, `test:`, `chore:`, `ci:` | только сборка, если нет других причин для выпуска |

## Как устроен выпуск

[Build and release](../.github/workflows/release.yml) запускается по push в main, на pull request и вручную через Actions.

```mermaid
flowchart LR
  main[main] --> version --> build --> release
  PR[Pull request] --> build
  build --> artifacts[Артефакты на 14 дней]
  release --> github[Тег и GitHub Release]
```

1. **version** пропускается на PR. В остальных запусках `npm run release:plan` использует только анализ коммитов и генератор заметок в dry-run. Пустая версия означает сборку без публикации.
2. **build** берёт рассчитанную версию или текущую из Cargo.toml. Скрипт `scripts/version.mjs` синхронизирует версии workspace, трёх крейтов, npm и обоих lock-файлов до компиляции. Четыре задания проверяют библиотеки и весь workspace на родной архитектуре, затем собирают пять вариантов приложения. Один macos-15 последовательно готовит ARM64 и Intel, чтобы не ждать второй Mac. Для Intel выполняется кросс-сборка. Лимит задания составляет 40 минут.
3. **release** требует успеха всей матрицы и непустой версии. После скачивания артефактов `npm run release` повторно рассчитывает версию. [Плагин](../scripts/release-plugin.mjs) требует совпадения с RELEASE_VERSION, точного набора семи пакетов и размера каждого свыше 1 МиБ. Он записывает версии и отсортированный SHA256SUMS.txt. semantic-release обновляет CHANGELOG.md, коммитит метаданные с `[skip ci]`, создаёт тег и публикует пакеты с русскими подписями и инструкциями.

На main выполняющийся выпуск не отменяется новым push. Устаревшие запуски PR отменяются. Только version и release используют `contents: write`. Встроенному GITHUB_TOKEN нужна возможность обновлять main и создавать теги. Публикация в npm не выполняется.

| Платформа | Содержимое релиза |
|---|---|
| Windows x64 | NSIS для текущего пользователя с поддержкой `/S` и отдельный ZIP. Проверяются ProductVersion и подсистемы обоих EXE |
| macOS ARM64 и Intel | Два DMG с Koe.app и ссылкой на Applications. Проверки через plutil, codesign и hdiutil |
| Linux x64 и ARM64 | Два tar.gz с обоими бинарниками, для x64 также DEB с проверкой архитектуры и путей |

## Подпись и безопасность

Windows EXE выпускается без Authenticode. SmartScreen может показать предупреждение. macOS использует ad-hoc подпись без Developer ID и notarization. После проверки SHA-256 следуйте [инструкции первого запуска](../README.md#первый-запуск-на-macos). Контрольная сумма из того же релиза проверяет целостность при доверии к издателю.

## Локальная проверка

```sh
npm ci
npm test
node scripts/version.mjs
cargo test --workspace --locked
cargo build --release --locked
actionlint .github/workflows/release.yml
```

Тест Node работает на временной копии манифестов. Запуск `node scripts/version.mjs X.Y.Z` изменяет рабочие файлы. Собирайте пакеты из корня репозитория по шагам workflow. Для Windows нужен NSIS, для macOS — Xcode Command Line Tools, для DEB — dpkg-deb и binutils.

## Повтор неудачного запуска

До создания тега исправьте причину ошибки или выберите **Re-run failed jobs** в Actions. Если тег уже появился, сверьте тег, версию, GitHub Release и загруженные файлы. semantic-release не публикует существующий тег повторно. Восстановите недостающие файлы и суммы из того же запуска либо подготовьте новый `fix:`-коммит. Не смешивайте пакеты разных сборок.
