# 0084. Исправления находок независимой проверки А этапа 4: песочница и разрешения

Дата: 2026-12-05. Статус: принято станцией «Независимая проверка А» (ветка `s4-review-a`) по решениям оркестратора (задача «исправить находки»); владелец может поменять каждое решение в месте, названном в таблицах. Находки — `docs/plans/stage-4/review-a-findings.md` (А-1…А-20), отчёт с тестами, мутациями и попытками обхода — `docs/plans/stage-4/report-step-14-fixes-a.md`. Основа — `0069`, `0070`, `0073`, `0076`–`0082` (не пересматриваются, кроме названного здесь). Требования: SEC-1, SEC-2, PL-11, PL-12, PL-13, PL-14, PL-15, PL-16, PL-21, AG-5, REL-1, AR-4, AR-5, UI-1, ED-5.

Контракт (WIT) не менялся: каждое правило — в ядре, хосте и интерфейсе, коды ошибок новые.

## 1. Команды, которые называет сторонний плагин (А-1, А-5, А-10, А-19, А-20)

Одно правило — `Registry::may_name_command(plugin, command, function)`: сторонний плагин называет свою команду, команду из `SHOWING_COMMANDS` или команду, которую человек разрешил в `commands`; никогда — команду из `PERSON_ONLY_COMMANDS` и ответ подтверждения, при любом разрешении. Встроенный плагин — любую.

| Где плагин называет команду | Когда проверяется | Код |
| --- | --- | --- |
| `commands.execute` | При вызове (`Caller::commands_execute`) | `permissions.not-granted` |
| `status-bar.update` (`status.command`), `search.add` (цель `command`), значок декорации (`gutter-icon.command`) | При вызове (`Caller`) | `permissions.not-granted` |
| Ответ `pick-list-handler.items` (команды элементов) | Фильтр хоста (`permissions/handlers.rs`) | `permissions.not-granted` |
| Вклады: `key-binding`, `menu-item`, `notification.actions`, `tool-window.actions`, `status-item.initial.command` | При регистрации (`check::foreign_commands`) — **только свои команды и `editor.open-file`**, даже с разрешением `commands` | `contribution.foreign-command` |
| `permissions.commands` в манифесте с командой «только человек» | При регистрации (`check::asked_for`) | `permissions.invalid-command` |

Почему вклады строже правила «или разрешённая»: вклад проверяется один раз при регистрации, а выданное меняется во время работы (отзыв, «Don't Allow» первой установки, которая всё равно загружает плагин). Чужая команда за своей кнопкой делается своей командой, которая зовёт `commands.execute`, — этот вызов проверяется в момент нажатия. Отвергнуто: помнить в `RunCommand` интерфейса, чей вклад его дал, и проверять при нажатии — 17 мест в интерфейсе ради того же результата.

**Ответ подтверждения — только из вопроса ядра.** `Calls::command` (через него идут `run_command`, Find Action, клавиши, меню, кнопки) отказывает в команде, которую называет какой-нибудь `confirmation` реестра (`commands.confirmation-only`) — любому, и встроенным плагинам, и Rust-коду. Исполняет её только `Calls::run_confirmed(id подтверждения, аргументы)`, который зовёт кнопка диалога (`ui/pick_lists/confirm.rs` → `CommandRunner::run_confirmed`). Проверено и для `git.stash-drop-confirmed`, `git.stop-confirmed`, `git.abort-confirmed`, `plugins.unfreeze-confirmed`, `plugins.revoke-confirmed`: тесты git и окна Plugins, которые запускали их напрямую, теперь отвечают подтверждению по его идентификатору.

| Список | Что в нём | Где |
| --- | --- | --- |
| `SHOWING_COMMANDS` | Только `editor.open-file`. `ui.select-theme` писал файл настроек пользователя (А-10), `app.trust-project` задаёт вопрос, который даёт проекту права (А-19) — оба ушли | `core/src/permissions.rs` |
| `PERSON_ONLY_COMMANDS` (13) | `app.plugin-permissions`, `app.revoke-plugin-permissions`, `app.trust-project`; действия окна Plugins над плагином: `plugins.reload`, `.disable`, `.enable`, `.freeze`, `.unfreeze`, `.unfreeze-confirmed`, `.review-permissions`, `.revoke-permissions`, `.revoke-confirmed`, `.show-folder`. `plugins.show-log` и `plugins.toggle` только показывают — не в списке | `core/src/permissions.rs` |

**Сочетания (А-1).** Сторонний плагин не берёт клавиши раскладки ядра по умолчанию (`default-macos.toml`, `default-windows-linux.toml`) и встроенных плагинов там, где оба сочетания могут работать (`condition::can_hold` их контекстов, как у конфликтов раскладки), ни их начало, ни аккорд, который с них начинается (GPUI исполняет короче сразу или ждёт длинного): `keymap.taken` при регистрации, с названием занятой команды. Человек назначает клавишу команде плагина в своей раскладке. Место — `check::key_taken`, `keymap::default_bindings`. Встроенный плагин, зарегистрированный позже стороннего с теми же клавишами, не проверяется против него (встроенные клавиши — забота тестов раскладки).

## 2. Данные плагина — по идентификатору и месту (А-2)

| Что | Было | Стало |
| --- | --- | --- |
| Хранилище глобального плагина | `<data>/plugin-data/<id>/global.toml`, `…/projects/<16 hex>.toml` | Так же |
| Хранилище плагина проекта | То же, что у глобального с тем же id | `<data>/plugin-data/of-projects/<16 hex настоящего корня>/<id>/global.toml` и `…/projects/<16 hex>.toml`: «глобальное» хранилище плагина проекта — общее для этого плагина этого проекта между запусками, не между проектами |
| Служба связки ключей | `WebCyclone plugin <id>` | Глобальный — так же; плагин проекта — `WebCyclone plugin <id> of the project <настоящий корень>` |

Место узнаёт хост: `Lazy::services` зовёт `Registry::host_of_placed(host, id, origin == Project)` → `OwnServices::host_of_placed` → `StorageService::of_placed`, `SecretService::of_placed`. `of-projects` не может быть идентификатором стороннего плагина (в нём нет точки). Переноса старых данных нет: на 2026-12-05 сторонние плагины не выпускались, данных прежним способом ни у кого нет.

## 3. Файлы (А-3, А-8)

| Решение | Почему | Где |
| --- | --- | --- |
| Закрыто плагину при любом разрешении: каталог данных (было) и каталог настроек приложения (папки глобальных плагинов, настройки, раскладка) — чтение и запись; каталог `.git` где угодно (по настоящему пути) — чтение и запись; каталог `.webcyclone` где угодно — запись; `.webcyclone/plugins/<другой id>` — чтение | Запись `.git/config` (`core.fsmonitor`, хуки) — исполнение вне WASM встроенным git доверенного проекта; запись кода другого плагина — его разрешения без вопроса; чтение `.git/config` — токены в адресах удалённых; чтение кода других плагинов — не дело плагина. Своя папка и настройки проекта (`.webcyclone/settings.toml`) читаются по обычному правилу | `ProjectFiles::closed`, `allows`; каталог настроек — родитель папки глобальных плагинов (`project.rs`, `ProjectFiles::new`) |
| Настоящий путь открытого документа помнится вместе с версией: документ с другой версией (перечитан с диска, правлен) ищется снова перед следующим вызовом; `documents.text`, `open-documents`, `active` отвечают только для версии, при которой путь найден | Файл, ставший ссылкой наружу и перечитанный, отдавался как файл проекта | `ProjectFiles::refresh`, `document(path, version)`, `Caller::may_read_document` |
| Редактор не перечитывает молча файл проекта, ставший символической ссылкой наружу проекта: документ сохраняет текст и получает состояние «не текст» с причиной «link to … out of the project» | Иначе ветка чужого репозитория показала бы человеку (и плагину с чтением проекта) `~/.ssh/id_rsa` под именем файла проекта | `editor/src/disk_news.rs` (`leads_out`) |
| `diagnostics.publish` и `decorations.set` — о файле, который плагин может читать, по имени, без диска | Это только добавка к показу; диск в синхронной функции — AR-4 | `Caller::names_readable_file`, `ProjectFiles::covers_by_name` |

Гонка «проверка — служба» для `documents.read` остаётся (`0078`, раздел 7).

## 4. Программы (А-6, А-7, А-9, А-17)

| Решение | Почему | Где |
| --- | --- | --- |
| Любая программа в разрешении — опасная строка вопроса: «Run %{program} with your rights: it runs whatever the plugin passes to it»; `INTERPRETERS` убран | `env`, `git -c alias.x=!…`, `find -exec`, `npx`, `python3.13` — то же, что `sh` | `Permission::is_dangerous`, `app/locales/en.toml` |
| Опасны и запись в буфер обмена («what you paste next may be what the plugin chose») и команда другого плагина («with its rights») | Подмена вставки в терминал; чужая команда действует правами чужого плагина | То же |
| Сторонний плагин не задаёт переменных окружения из `FORBIDDEN_VARIABLES` (22 имени и приставки: `PATH`, `NODE_OPTIONS`, `NODE_PATH`, `DYLD_*`, `LD_*`, `GIT_*`, `BASH_ENV`, `ENV`, `ZDOTDIR`, `PYTHON*`, `PERL5*`, `PERLLIB`, `RUBYOPT`, `RUBYLIB`, `SHELLOPTS`, `BASHOPTS`, `PS4`, `PROMPT_COMMAND`, `JAVA_TOOL_OPTIONS`, `_JAVA_OPTIONS`, `NPM_CONFIG_*`, `EDITOR`, `VISUAL*`; без учёта регистра) — `processes.forbidden-environment`; каталог — только проект и его подкаталоги по настоящему пути (`processes.outside-project`); то же для `terminals.run` (там каталог — относительный путь без `..`) | Переменные меняют, что исполнит разрешённая программа | `core/src/processes.rs` (`third_party_rules`, `Inner::check_directory`), `terminals.rs` |
| В недоверенном проекте сторонний плагин не запускает программ вовсе: `processes.start`, `terminals.run` (было и раньше), его языковой сервер (`processes.untrusted`, «trust the project») | Строже находки: не зависит от того, какая программа читает конфигурацию проекта (`git`, `eslint`, `prettier`, `make`) | `third_party_rules`, `app/src/language_servers.rs` (`permitted`) |
| Отзыв и сужение (`Registry::set_granted` с меньшим) сообщают `Registry::subscribe_narrowed`: службы процессов и терминала завершают процессы и запуски плагина, чья программа больше не разрешена; клиенты его языковых серверов делаются заново и спрашивают разрешение перед запуском; `processes.write`/`read`/`close-input`/`resize`/`foreground` проверяют разрешение программы процесса и завершают его, если его нет; процесс, чей запуск прошёл проверку хоста до отзыва, а зарегистрирован после уведомления, служба проверяет при регистрации и завершает сразу | После отзыва `/bin/sh` исполнял команды плагина | `processes.rs` (`still_allowed`, `allowed`), `terminals.rs`, `language_servers.rs` (`restart_of`) |
| Программа языкового сервера из папки плагина (место `plugin`) — своя строка вопроса с «Caution»: «a program of the plugin itself, with the arguments "…"»; `PluginStatus::programs` | Это непроверенный родной код плагина, а та же строка `processes:<путь>` у `processes.start` значит путь в проекте | `app/src/permissions.rs` (`lines_with_programs`), `lifecycle/project.rs` (`programs_of`) |
| Замороженный плагин не запускает программ своей папки: `ProjectPlugins::program_folders()` не даёт папки замороженного, клиент говорит «a frozen plugin runs no program of its folder» | В снимок программы не входят и отпечатком не покрыты: исполнилось бы не то, что заморожено (PL-21). Отвергнуто: копировать бинарник в снимок — размер, права исполнения, отпечаток не покрывает режим | `lifecycle/project.rs`, `application.rs` |

## 5. Диалоги только при человеке (А-4)

Запрос текста, список выбора и подтверждение стороннего плагина показываются, только если не дольше `ASKED_BY_PERSON_WITHIN` (5 с, предел команды) назад человек начал его команду или сделал что-то в его окне: клавиша, меню, Find Action, кнопка, щелчок по его элементу строки состояния, выбор результата поиска или элемента списка, Enter/двойной щелчок/флажок в его окне. Иначе — `dialogs.not-asked`, плагин показывает уведомление с кнопкой. Кто начал — поток: интерфейс оборачивает действия человека в `core::by_person` (`CommandRunner::run`, `run_with`, `run_here`, `execute_by_person`, `run_confirmed`, выбор элемента списка, ответ запроса, щелчок по значку декорации, события окна `Activated`/`Checked`), `Calls::call_at` отмечает владельца команды (`PluginRecord::note_person`). Выделение в окне не отмечает: его может вызвать сам плагин (`tool-windows.select`).

## 6. Пределы (А-11…А-14, А-18)

| Что | Предел | Где |
| --- | --- | --- |
| `plugin.toml`, `strings/*.toml`, `frozen/plugin.toml` | Только обычный файл (`symlink_metadata`), не ссылка, не устройство, не канал — `manifest.not-a-file`; чтение `take(MAX_FILE + 1)` | `plugin_host/src/manifest/mod.rs` `read_text` |
| Все тексты плагина вместе | `MAX_STRINGS` = 2 МиБ (`manifest.too-big`); каждый файл — `MAX_FILE` = 1 МиБ, как было | `manifest/mod.rs` |
| Команды стороннего плагина, начатые и не кончившиеся | `MAX_COMMANDS_IN_FLIGHT` = 64 (`call.too-many`) | `core/src/call/origin.rs`, `Calls::run` (`InFlight`) |
| Глубина цепочки команд, которые плагин начинает из своих вызовов | `MAX_CALL_DEPTH` = 8 (`call.too-many`): команда человека — 0, начатая ею — 1… Глубину несут: поток ядра при создании обработчика (`with_call_depth`), запрос хоста (`Request::depth`), экземпляр сообщает `Caller` глубину текущего вызова (`started`, `interrupted`), `Caller::commands_execute` ставит следующую (`set_next_call_depth`) | `origin.rs`, `call/running.rs`, `plugin_host/src/instance.rs`, `lifecycle/lazy.rs` |
| Диагностика одного поставщика | `MAX_FILES_OF_A_PROVIDER` = 5000 файлов, `MAX_TEXT_OF_A_PROVIDER` = 32 МиБ текста (`diagnostics.too-many`) — для всех поставщиков, сервер плагина идёт через встроенного клиента | `core/src/diagnostics.rs` |
| Декорации одного источника | `MAX_FILES_OF_A_SOURCE` = 2000 файлов, `MAX_OF_A_SOURCE` = 200 000 (`decorations.too-many`) | `core/src/decorations.rs` |
| Память грамматик одного плагина вместе | `GrammarLimits::plugin_memory_bytes` = 512 МиБ (на экземпляр — 256 МиБ, как было): документ сверх — `grammar.too-big`, без цвета, грамматика не «сломана»; закрытый документ отдаёт память | `plugin_host/src/grammar` (`Limiter`, `memory_of`) |

## 7. Имена (А-15, А-16)

| Решение | Где |
| --- | --- |
| Клиент языкового сервера — `lsp-` и каждый сегмент id после своей длины: `acme.toml.taplo` → `lsp-4-acme-4-toml-5-taplo` (обратимо; `acme.x-y.srv` и `acme.x.y-srv` больше не совпадают); сторонний id не начинается с `lsp-` (`core::id::CLIENT_PREFIX`, `plugin.reserved-id`) | `builtin/lsp/src/described.rs` `plugin_id`, `registry/check.rs` `third_party_id` |
| Имя стороннего плагина и его языковых серверов (что ядро показывает в своих вопросах и подписях): одна строка не длиннее `MAX_NAME` = 64 символов, без управляющих символов, знаков направления и невидимых символов (U+00AD, U+061C, U+115F, U+1160, U+180E, U+200B–200F, U+2028–202E, U+2060–206F, U+3164, U+FE00–FE0F, U+FEFF, U+FFA0: `Web\u{200B}Cyclone` не то слово, которое ищет проверка), без «WebCyclone» в любом регистре; похожие буквы других алфавитов (`WebСyclone` с кириллической «С») проверка не ловит — вопрос о разрешениях и карточка показывают идентификатор — иначе `plugin.invalid-name` | `check::shown_name` |
| Карточка уведомления стороннего плагина говорит, чьё оно: «Имя (id)» мелкой строкой (`ShownNotification::from`, `notification_from_id`) | `core/src/notifications.rs`, `ui/src/notification_cards.rs` |
| Список выбора стороннего плагина не показывается над чужим элементом строки состояния (`permissions.foreign-contribution`) | `Caller::pick_lists_show` |

## 8. Коды ошибок (новые)

`contribution.foreign-command`, `commands.confirmation-only`, `call.too-many`, `dialogs.not-asked`, `diagnostics.too-many`, `decorations.too-many`, `processes.forbidden-environment`, `processes.outside-project`, `plugin.invalid-name`, `keymap.taken`, `manifest.not-a-file`.

## 9. Что не сделано

- Подмена файла между проверкой `documents.read` и чтением службой (`0078`, раздел 7) — как было.
- Тема плагина в вопросе о разрешениях: `ui.select-theme` плагину закрыт, но тему может выбрать сам человек; вопрос рисуется в текущей теме.
- Окно Plugins сверх команд, жизненный цикл, утечки — станция «Проверка Б».
