# Этап 1, шаг 1: рабочее пространство и локальный CI

Дата: 2026-11-24. Ветка `s1-foundation`. Машина: macOS 26.2, Apple M4 Pro, Rust 1.100.0, `gpui-kit =0.11.0`. Требования: AR-1, AR-3, QA-1, QA-3, QA-4.

## Итог

Десять пунктов задания выполнены, `scripts/ci.sh` проходит. Одна оговорка: идентификатор `dev.webcyclone.app` задан через GPUI, но на macOS система его пока не видит (раздел «Что не получилось»).

Решения записаны в `docs/decisions/0005` (строки) и `0006` (рабочее пространство, CI, лицензии).

## Что сделано и чем проверено

| Пункт | Что сделано | Проверка и результат |
| --- | --- | --- |
| 1. Workspace | 9 пакетов `webcyclone-*` по структуре ТЗ; `prototype/` исключён; заготовки `plugin-sdk/README.md` и `docs/agent/README.md` | `cargo metadata` прототипа: корень остался `prototype/stage0`; `git diff a40b209 -- prototype deny.toml rust-toolchain.toml` пуст; тест `the_stage_0_prototype_is_not_in_the_workspace` |
| 2. Настройки | `workspace.package`, `workspace.dependencies`, общие lints, профиль dev, один `Cargo.lock` | `Cargo.lock` начат с прототипного: сравнение списков «имя, версия» — внешних крейтов и версий, которых не было на этапе 0, нет. `tree-sitter` в профиле dev нет: без языковых features этого крейта нет в дереве |
| 3. Направления | `core` зависит только от `plugin_api`, GPUI в графе `core` нет | `cargo tree -p webcyclone-core --target all -e all`: два наших крейта, внешних нет. Останавливаться по этому пункту не пришлось |
| 4. Тест архитектуры | `crates/app/tests/policy/architecture.rs`: направления, GPUI в графе `core` и `plugin_api`, плагины за своими features, крейт без правила | 4 теста на настоящем графе, 5 на искусственных нарушениях, 8 мутаций (ниже) |
| 5. Бинарник | `webcyclone [PROJECT_DIR]`, `--help`, `--version`; окно 1440×900; Cmd+Q и закрытие последнего окна | Безоконные тесты (пункт 9) и живая проверка (пункт 10). `webcyclone --bogus` и `webcyclone a b`: текст ошибки, справка, код 2. Аргумент `FILE` прототипа не перенесён: его нет в задании |
| 6. Строки | `rust-i18n` 4.2.4, тот же крейт, что у gpui-component; `locales/en.toml` в `ui` и `app` | Тест сверяет ключи `t!` и ресурсы в обе стороны. Опыт: без `build.rs` правка строки не попадает в бинарник, с `build.rs` попадает; наличие `build.rs` проверяет тест |
| 7. CI | `scripts/ci.sh`, 8 шагов; список сборок «без одного плагина» выводится из `crates/builtin` | Полный прогон на собранных зависимостях: 41 с, код 0. Мутациями уронены 5 шагов: формат, clippy, тесты, лицензии, сборка без themes. `cargo deny` уронен прямой командой. Сборки без project-tree и без всех плагинов отдельно не ронялись: это тот же вызов `cargo check` |
| 7. `deny.toml` | Не изменён | `cargo deny -L info check licenses`: `using config from …/deny.toml`; `cargo deny --locked check` → `advisories ok, bans ok, licenses ok, sources ok`. Проверка прототипа тоже проходит |
| 8. Лицензии | `cargo-about` 0.9.3 (последняя на crates.io); `about.toml`, `about.hbs`, `scripts/update-licenses.sh [--check]` | Вывод без сети совпал с выводом с сетью побайтно. MPL-2.0 в файле у двух крейтов: `option-ext`, `dwrote` |
| 8. Lucide | `NOTICE`: иконки Lucide 1.43.0 под ISC, часть из Feather под MIT (файл `LICENSE-LUCIDE` в `gpui-kit-assets` 0.11.0) | Тест сверяет `NOTICE` с файлом закреплённой версии дословно; обе лицензии есть и в `THIRD_PARTY_LICENSES.md` |
| 9. Тесты | 24 теста: `webcyclone-app` 5 (командная строка) + 14 (правила) + 4 (окно), `webcyclone-ui` 1 | `cargo test --workspace --locked`: 24 прошли, 0 упали |
| 10. Живая проверка | `cargo run -p webcyclone-app` | Окно найдено по PID: 1440×932 вместе с заголовком 32, заголовок `WebCyclone`; снимок `evidence/step-1-window.png`; процесс завершён по своему PID |

Завершение на настоящей платформе проверено отдельной пробой вне репозитория (тот же `webcyclone_app::start`, настоящее окно): `cmd-q` через `Window::dispatch_keystroke` и `remove_window` завершают процесс с кодом 0; без них процесс продолжает работать.

## Мутации

30 временных изменений, каждое поймано, после каждого дерево возвращено.

| Что ломали | Чем поймано |
| --- | --- |
| `builtin/themes` → `core`; `ui` → `builtin/themes`; `editor` → `builtin/project_tree` в dev-зависимостях | `webcyclone-builtin-themes must not depend on webcyclone-core; allowed: webcyclone-plugin-api` и такие же сообщения |
| `core` → `gpui-kit` | `webcyclone-core must work without GPUI: webcyclone-core -> gpui-kit` |
| Плагин не optional; плагин не в `default`; новый крейт без правила | Тест архитектуры, сообщение называет крейт |
| `plugin_api` → `core` | До теста: `cargo` сам отвергает цикл |
| Опечатка в ключе, лишняя строка, `build.rs` без `rerun-if-changed`, другой текст заголовка | Тесты строк, командной строки и окна |
| Размер окна, корневое представление не на всё окно, другая клавиша вместо Cmd+Q, выход при закрытии любого окна, выхода нет, каталог проекта не доходит до окна, другой идентификатор | `crates/app/tests/window.rs` |
| `NOTICE` без автора Feather; MPL-2.0 для всех в `about.toml` | `crates/app/tests/policy/licenses.rs` |
| Формат, clippy, упавший тест, устаревшие `THIRD_PARTY_LICENSES.md` и `Cargo.lock`, код, который не собирается без плагина themes | `ci.sh: step failed: <шаг>`, код 1 |
| Убрано исключение `option-ext` из `deny.toml` | `cargo deny`: `license is not explicitly allowed` |
| Устаревшее уточнение лицензии (два варианта) | `update-licenses.sh`: сам `cargo-about` при этом только предупреждает |

## Что не получилось

- **Идентификатор на macOS.** `lsappinfo` показывает `CFBundleIdentifier = NULL`: macOS берёт идентификатор из пакета `.app`, а `App::set_app_identity` и `app_id` на macOS ничего не делают. Обход со вшитым в бинарник `Info.plist` проверен и не годится: приложение падает при старте (`bundleProxyForCurrentProcess is nil`), потому что `gpui_kit::init` обращается к UserNotifications. Нужна сборка пакета `.app`; записано в `docs/backlog.md`.

## Не проверено

- Cmd+Q настоящим нажатием через ОС: у терминала нет разрешения на синтетический ввод (`CGPreflightPostEventAccess` = false).
- Сборка под Linux и Windows. Cmd+Q там означает Super+Q; раскладки — шаг 3.
- `scripts/ci.sh` на машине с пустым кэшем Cargo.
- Литерал в интерфейсе мимо `t!`: автоматической проверки нет.

## Для следующих шагов

- Тесты, которым нужны несколько наших крейтов (плагин и реестр), кладите в `crates/app/tests`: правила зависимостей действуют и на dev-зависимости.
- `ui` и `editor` не зависят от `plugin_api` напрямую: так заданы направления. Типы контракта им отдаёт `core`; если это неудобно, меняйте таблицу в `architecture.rs` записью в `docs/decisions`.
- Новый плагин: каталог `crates/builtin/<имя>`, пакет `webcyclone-builtin-<имя>`, feature `builtin-<имя>` в `crates/app/Cargo.toml` и в `default`, строка в `crates/app/src/builtin.rs`.
- После изменения зависимостей: `sh scripts/update-licenses.sh`.
- Строки вида `use webcyclone_x as _;` нужны, пока кода нет: cargo 1.100 предупреждает о неиспользуемых зависимостях.

## Вопросы владельцу

1. Правообладатель в `NOTICE` записан как `Copyright 2026 The WebCyclone Authors`. Оставить или указать имя?
2. 18 крейтов под MIT и BSD не кладут файл лицензии в пакет (`block2`, `objc2` и родственные, `taffy`, `libm`, `harfrust`, `exr` и др.). Сейчас для них печатаются общий текст, авторы и ссылка на репозиторий. Уточнить до первого распространения или сразу?
3. В набор иконок, который `gpui-kit-assets` вшивает по умолчанию, входит знак GitHub (`icons/github.svg`). Мы его не показываем. Заменить набор на этапе 2 вместе с UI-5?
