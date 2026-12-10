# Шаг 5а: агент в терминале — отчёт

Дата: 2026-12-09. Ветка `s5a-agent` от `717fbfc`. Запись решения — `docs/decisions/0112-agent-in-the-terminal.md`. План — `docs/plans/stage-5a.md`, решения владельца — `0110`, `0111`. Требования: AG-12 (новое), AG-5, AG-7, SEC-1, SEC-2, AR-1, AR-3, AR-4, QA-1, QA-2, QA-4.

Шаг делали две сессии станции. Первую оркестратор закрыл через полчаса (17:53), её контекст потерян; вторая приняла рабочую копию, журналы пробы и короткие сообщения первой, проверила и продолжила. Что вторая изменила в оставленном — раздел 11.

Правила запуска соблюдены: каждый бинарник продукта (`webcyclone ctl`, пример `control`, тестовые сборки) — из `target` этой рабочей копии с `WEBCYCLONE_CONFIG_DIR` во временном каталоге или scratchpad, аргументы списком из Python; каталоги, связка ключей, буфер обмена и `~/.claude` владельца не читались и не менялись станцией. Каждый запуск `claude` — на входе владельца (подписка): `apiKeySource: none` у каждого (раздел 8).

## 1. Правки контракта, ядра и общих файлов

| Где | Правка |
| --- | --- |
| Контракт (WIT) | `plugins.wit`: `use processes.{process-command}` и функция `agent-session(agent, program, arguments) -> result<process-command, api-error>` (только встроенным, версия контракта 0.4.0 прежняя). Выходы `update-plugin-api.sh` (четыре `generated.rs`, `recording-classes.txt`), модуль-движок и `plugin-engine.inputs` (`build-plugin-engine.sh`, `--check` сходится), `GUIDE.md` (строка правил, абзац службы `plugins`), `CHANGELOG.md` |
| `core` | Коды `agent.control-api-off`, `agent.session-not-written` (`ErrorCode::ALL` 243); `PERMISSION_RULES` 69 (`plugins.agent-session` — `BuiltInOnly`); `PERSON_ONLY_COMMANDS` 19 (`agent.start-claude-code`, ссылка `0111`); `NotConnected::agent_session`; `id::RESERVED` 20 — имя встроенного плагина `agent` (сторонний `agent.…` теперь `plugin.reserved-id`, как с именем любого встроенного; строка в `GUIDE.md`) |
| `plugin_host` | Проверка `plugins_agent_session` (только встроенным); пара тестов разрешений и пробный плагин |
| `control_api` | `claude_session` (папка сессии, правила, командная строка, тексты отказов), ресурс `claude/SKILL.md`; `policy::CLOSED` 55; `codes`: два кода ядра и `agent.unexpected-call` встроенного плагина; `pages`: область `agent` |
| Приложение | `agent_session.rs` (проверки и вызов генератора), `PluginStartup::agent` (`AgentStartup`: бинарник и каталог настроек для тестов), `plugins_service::agent_session`, регистрация `agent` в `builtin.rs`; пример `control` даёт сессии `webcyclone` той же сборки (без этого — сам пример, найдено слепым прогоном 1) |
| Встроенный плагин | Новый `crates/builtin/agent` (команда, две настройки, карточки, задача `agent.watch`) |
| Общие файлы | `Cargo.toml` (строка зависимости рабочего пространства), `Cargo.lock` (новый пакет), `crates/app/Cargo.toml` (признак `builtin-agent` в `default`, зависимость), `crates/app/src/application.rs` (поле `agent` и `AgentSessions` службе), `docs/backlog.md` (строки в конце). `architecture.rs`, `ci.sh`, `deny.toml` — без правок: `ci.sh` берёт перечень встроенных плагинов из каталога |
| Страницы для агента | `README.md`, раздел «Connect»: абзац «Started from WebCyclone»; генератором — `errors.md` (310 кодов, область `agent`), `closed.md` |
| Тесты, общие с другими | Перечни, которые новая команда и плагин задевают: `keymap::WITHOUT_SHORTCUT`, `scenario` (группа `_76` в `ways!`), `startup`, `settings_window` (страница Agent, поиск «code»), `builtin/registration`, `review_a_fixes` (настройки программ), `plugins_clock` (функция службы), подставная служба `builtin/plugins`, `control_calls::Api::through` |

Новых внешних зависимостей нет (`rustix` уже был у `control_api`); `cargo deny` — в прогоне `ci.sh` (раздел 9).

Версия API управления **не менялась** (правило `0092`): ни метода, ни параметра, ни формы ответа; `methods.stamp` и `methods.md` прежние. Закрытый перечень вырос строкой по решению владельца `0111`.

## 2. Итог пробы

Подробно — `0112`, раздел 1. Кратко: `--plugin-dir` даёт сессии `-p` скилл `webcyclone:plugins` и сервер `plugin:webcyclone:webcyclone`; инструменты — `mcp__plugin_webcyclone_webcyclone__<метод>` с `_` вместо `.`; правило «только инструменты WebCyclone» — `mcp__plugin_webcyclone_webcyclone__*`, `Bash(webcyclone ctl *)`, `Read(//<папка>/docs/**)`, флагом `--allowedTools` перед `--plugin-dir` (второй `--allowedTools` человека сливается с ним); сервер MCP наследует всё окружение вкладки; `${VAR}` в `.mcp.json` плагина раскрывается; `bin/` плагина Claude Code ставит в конец `PATH` своего Bash; пробный скилл сработал сам на просьбу о плагине; без правила чтения страницы папки плагина закрыты (в `-p` — отказ). Интерактивный режим — **не проверено** (сессия писала бы в `~/.claude`), проверит владелец.

## 3. Решения плана → как сделано → тест → возврат ошибки

| № | Решение плана (`0111`) | Как сделано | Тест | Возврат ошибки |
| --- | --- | --- | --- | --- |
| 1 | Скилл — плагином сессии `--plugin-dir` из каталога данных; в `~/.claude` и проект — ничего | `control_api::claude_session` пишет `<данные>/agent/claude/<ключ>/`; служба `plugins.agent-session` отвечает командой с `--plugin-dir` | `agent::ag12_sec1_the_command_starts_claude_code_with_its_session_in_a_tab` (папка под каталогом данных, `.claude` подставного `HOME` не появился, файлы проекта те же); `claude_session::tests::ag12_the_folder_has_…` | `docs`, `path-last` (раздел 6) |
| 2 | Короткий указатель и страницы файлами рядом, из бинарника, при каждом запуске | Ресурс `crates/control_api/claude/SKILL.md`; `docs/**` — `documentation::files()`; запись заново при каждом вызове, обмен одним шагом | `ag12_the_folder_has_…`, `ag12_ag7_the_skill_names_only_…`, `ag12_the_description_of_the_skill_…`, `ag12_a_session_started_earlier_never_sees_the_folder_half_written`; в тесте приложения — сверка с `docs.get` | `docs`, `skill-name`, `skill-description`, `retire` |
| 3 | Мост MCP с корнем проекта и именем агента; `webcyclone` в `PATH` вкладки | `.mcp.json`: `ctl --project <корень> --agent claude-code mcp`, `env` с каталогом настроек; `bin/webcyclone`; `PATH` вкладки с `bin/` первым, `WEBCYCLONE_AGENT` | Тест приложения: мост папки и `webcyclone` из `PATH` программы отвечают `app.info` этого процесса (pid); второй проект — своя папка со своим корнем; `ag12_each_project_has_its_folder_with_its_root`, `ag12_the_command_runs_this_binary_…`, `ag12_a_path_that_claude_code_would_expand_…` | `key`, `export`, `expand`, `path-last` |
| 4 | Встроенный плагин `agent`: команда, две настройки «только человек» | `crates/builtin/agent`, признак `builtin-agent`; `program = true` у обеих настроек | `agent::ag5_ag12_only_a_person_starts_claude_code_and_names_its_program` (три лица: `settings.set`/`reset` отказаны, `settings.list` — `closed`, коммит правки руками отказан, откат агента оставляет значение человека); `review_a_fixes::ag5_sec1_every_setting_that_could_name_a_program_…` (перечень); AR-1 — шаг `ci.sh` | `not-program` |
| 5 | Заранее разрешены только инструменты WebCyclone; `--dangerously-skip-permissions` — никогда | `--allowedTools` с тремя правилами (сервер, `webcyclone ctl`, чтение `docs/`) перед `--plugin-dir` | `claude_session::tests::sec1_ag12_the_command_allows_only_the_tools_of_webcyclone` (точный список, нет `--dangerously-skip-permissions`, `--bare`, `--settings`, `--permission-mode`, `--mcp-config`; окружение — ровно `PATH`, `WEBCYCLONE_AGENT`, `WEBCYCLONE_CONFIG_DIR`), `sec1_ag12_a_path_a_rule_or_path_would_misread_is_left_out`; тест приложения — командная строка и имена переменных подставной программы (нет `ANTHROPIC_*`, `CLAUDE_CODE_USE_*`, которых не было у процесса теста); пробы a, b | `skip`, `plain` |
| 6 | Команда — «только человек» | Строка в `core::PERSON_ONLY_COMMANDS` и `control_api::policy::CLOSED` | `agent::ag5_ag12_…` (три лица — `control.person-only`, ни вкладки, ни папки); `policy::ag5_every_command_only_a_person_runs_has_its_row_and_no_other_does`; `acceptance::ag5_widening…` (перечни) | `not-person-only` |
| 7 | Только Claude Code; остальное — backlog | Строка backlog оркестратора (2026-12-09, «Шаг 5а, вне его объёма») | — | — |
| 8 | Сессии вне IDE — не в этом шаге | Ничего не ставится в `~/.claude` и в `PATH` человека | — | — |

## 4. Командная строка, которую даёт команда

С настройками по умолчанию (`agent.claude-path = "claude"`, `agent.claude-arguments = []`) в установленном приложении на macOS (`<папка>` — `~/Library/Application Support/webcyclone-data/agent/claude/<16 цифр ключа корня>`):

```
claude --allowedTools 'mcp__plugin_webcyclone_webcyclone__*' 'Bash(webcyclone ctl *)' 'Read(/<папка>/docs/**)' \
       --plugin-dir '<папка>' [agent.claude-arguments…]
```

(`Read(/` + абсолютный путь = `Read(//Users/…/docs/**)`.) `claude` по имени запускается через login-оболочку человека, интерактивную, как программы вкладки (`-zsh -i -c '<проверка, что программа есть; exec "$@"'> webcyclone '<текст «не найдено»>' claude …`); абсолютный путь — напрямую. Каталог — корень проекта. Окружение — приложения плюс `PATH=<папка>/bin:<PATH приложения>`, `WEBCYCLONE_AGENT=claude-code`, и `WEBCYCLONE_CONFIG_DIR`, если он задан приложению. Ничего другого: ни `--bare`, ни `--settings`, ни `--permission-mode`, ни переменных ключа или способа входа.

Как её дал продукт в слепом прогоне 2 (самописец во вкладке примера `control`, scratchpad станции): ровно шесть аргументов `--allowedTools`, три правила, `--plugin-dir <config>/agent/claude/a9f0f8095983962a`; каталог — корень проекта экземпляра; `PATH` начинается с `<папка>/bin`; `WEBCYCLONE_AGENT=claude-code`; `WEBCYCLONE_CONFIG_DIR` экземпляра; ни одной переменной `ANTHROPIC_*`.

## 5. Требования и пункты задания → чем проверено

| Требование или пункт | Чем проверено | Результат |
| --- | --- | --- |
| AG-12: команда открывает вкладку с Claude Code, у сессии скилл, страницы, мост MCP, `webcyclone ctl` этого процесса и проекта | `agent::ag12_sec1_the_command_starts_claude_code_with_its_session_in_a_tab` (настоящая вкладка, настоящий процесс, подставной `HOME`); слепой прогон 2 | Проходит; прогон — `ok` |
| AG-12: второй запуск — вторая вкладка, папка цела; два проекта — у каждой сессии свой корень | Тот же тест (вкладки `["Claude Code", "Claude Code"]`, файлы папки те же; второй проект — другая папка, `--project` его корня); `ag12_a_session_started_earlier_never_sees_the_folder_half_written` (20 перезаписей под читающим потоком) | Проходит |
| AG-12: `~/.claude` и проект не меняются | Тест приложения: `.claude` подставного `HOME` нет, файлы проекта побайтно те же | Проходит; настоящий `~/.claude` — не проверено (закрыт шагу) |
| AG-5, SEC-1: команда «только человек», настройки программы — только человек | `agent::ag5_ag12_only_a_person_starts_claude_code_and_names_its_program` (три лица), `policy::ag5_every_command_only_a_person_runs…` | Проходит |
| SEC-1 (решение 5): только инструменты WebCyclone, никогда `--dangerously-skip-permissions` | `claude_session::tests::sec1_ag12_…` (два), тест приложения (аргументы, переменные), пробы a/b | Проходит |
| Правило владельца: ничего, что меняет вход | Тест генератора (нет `--bare`, `--settings`, …; окружение — ровно три переменные), тест приложения (нет новых `ANTHROPIC_*`/`CLAUDE_CODE_USE_*`) | Проходит |
| SEC-2: в недоверенном проекте ничего не запускается и не пишется | `agent::ag12_sec2_what_keeps_claude_code_from_starting_is_a_card` | Проходит |
| Отказы своим текстом: нет программы, не доверен, API выключено, `--safe-mode`, нет терминала, диск | `ag12_sec2_…`, `ag12_ar1_without_the_terminal_a_card_says_so`, `ag12_in_safe_mode_a_card_says_so`, `watch::tests::ag12_an_end_at_once_says_what_to_do`, `ag12_a_refused_write_says_where_and_what_to_do` | Проходит |
| AR-1: приложение без плагина `agent` | Шаг `ci.sh` «build/clippy of the app without the built-in plugin agent» (перечень — из каталога), `builtin/registration` | Раздел 9 |
| AR-3: плагин знает только контракт | `policy::architecture::ar3_the_builtin_plugins_depend_on_the_plugin_api_only`, `clippy.toml` встроенных (без диска и процессов) | Проходит |
| AR-4: запись не на потоке ввода и отрисовки | Служба исполняется в вызове плагина (`Runtime::spawn` ядра); в прогоне 2 учёт плагина `agent`: 2 вызова, худший 0,82 с — не на главном потоке | Отдельного теста нет (раздел 12) |
| AG-7: скилл называет только то, что есть | `ag12_ag7_the_skill_names_only_methods_pages_and_codes_that_exist` | Проходит |
| QA-4: строки — ресурсы, английские; бренды | `locales/en.toml` плагина; политики `strings::qa4_*`, `brands` в `ci.sh` | Раздел 9 |
| QA-1: расход в покое | Ничего нового не просыпается: папка пишется только по команде, задача `agent.watch` ждёт `terminals.wait` без таймера и кончается с последним запуском | По устройству; замера не делал (раздел 12) |
| QA-2: каждый тест — возвратом ошибки | Раздел 6 | — |

## 6. Новые тесты и возврат ошибки

Каждый новый тест — с одной правкой, возвращающей ошибку в код (скрипт `mutate.py` в scratchpad станции: правка, запуск теста, восстановление файла из копии с новым временем изменения). Все упали с понятным сообщением; после восстановления проходят (раздел 9).

| Правка | Что сломано | Тест | Что он сказал |
| --- | --- | --- | --- |
| `docs` | Страницы пишутся не в `docs/` | `claude_session::tests::ag12_the_folder_has_the_skill_the_pages_the_bridge_and_the_command` | `…/docs/README.md: No such file or directory` |
| `key` | Ключ папки не зависит от корня | `ag12_each_project_has_its_folder_with_its_root` | ключ `69d307cc20f6ef8d` вместо `55b59e8ddb35f8b8` |
| `expand` | Путь с `${` идёт в `.mcp.json` | `ag12_a_path_that_claude_code_would_expand_is_not_in_the_server` | текст `.mcp.json` с `${…}` |
| `export` | `bin/webcyclone` не экспортирует каталог настроек | `ag12_the_command_runs_this_binary_with_the_configuration_of_this_process` | `"|claude-code|ctl app.info"` — пустой каталог |
| `retire` | Прежняя папка удаляется сразу после обмена | `ag12_a_session_started_earlier_never_sees_the_folder_half_written` | `.retired-` копий 0 вместо 20 |
| `code` | Отказ записи другим кодом | `ag12_a_refused_write_says_where_and_what_to_do` | `agent.control-api-off` вместо `agent.session-not-written` (с файлом и словами системы) |
| `skill-name` | Скилл называет `plugins.nope` | `ag12_ag7_the_skill_names_only_methods_pages_and_codes_that_exist` | `the skill names what does not exist: ["plugins.nope"]` |
| `skill-description` | Из описания ушло «keys» | `ag12_the_description_of_the_skill_names_what_a_person_asks_for` | `keys: <описание>` |
| `skip` | В аргументы попал `--dangerously-skip-permissions` | `sec1_ag12_the_command_allows_only_the_tools_of_webcyclone` | список аргументов с этим флагом |
| `plain` | Правило чтения и для пути со скобками | `sec1_ag12_a_path_a_rule_or_path_would_misread_is_left_out` | `/data/a(1)/k` → `Read(//data/a(1)/k/docs/**)` |
| `at-once` | Код 127 после 10 с — тоже «не найдено» | `watch::tests::ag12_an_end_at_once_says_what_to_do` | `Some(NotFound("claude"))` вместо `None` |
| `path-last` | `bin/` в конце `PATH` | `agent::ag12_sec1_the_command_starts_claude_code_with_its_session_in_a_tab` | `PATH` программы, который не начинается с `bin/` папки |
| `no-trust-check` | Плагин не проверяет доверие | `agent::ag12_sec2_what_keeps_claude_code_from_starting_is_a_card` | `no card agent.untrusted: ["agent.control-api-off …"]` |
| `no-terminal-card` | `terminals.no-provider` без карточки | `agent::ag12_ar1_without_the_terminal_a_card_says_so` | `no card agent.no-terminal: []` |
| `no-safe-mode` | Служба не проверяет `--safe-mode` | `agent::ag12_in_safe_mode_a_card_says_so` | `no card agent.safe-mode: ["agent.control-api-off …"]` |
| `not-person-only` | Команды нет в `core::PERSON_ONLY_COMMANDS` | `agent::ag5_ag12_only_a_person_starts_claude_code_and_names_its_program` | В первом круге тест **прошёл**: API отказывало по строке `policy::CLOSED`, а перечень ядра (он запрещает команду плагинам) тест не смотрел. Дописана проверка `Registry::may_name_command` — ни один плагин не называет и не запускает команду; второй круг — упал: `permissions.not-granted … may not run the command agent.start-claude-code of the plugin agent` вместо «only a person does that» |
| `not-program` | Настройки без `program` | тот же | `settings.set {"key":"agent.claude-path","value":"/bin/sh"}` ответил `Ok(… "origin": "user")` вместо отказа |

Сторожа перечней, которые задела новая команда и плагин (`keymap`, `scenario`, `startup`, `settings_window`, `registration`, `stage4::pl2_the_reserved_names…`, `review_a_fixes::ag5_sec1_every_setting…`), падали в полном прогоне до правки перечня с именем лишнего — это и есть их возврат ошибки (журнал `nextest1.log` станции).

## 7. Слепой прогон

Подробно — `0112`, раздел 7. Проверка записана до запуска; аргументы взяты у продукта (самописец как `agent.claude-path`, человек примера запускает «Agent: Start Claude Code»), а не набраны руками.

| Вопрос задания | Прогон 2 |
| --- | --- |
| Сработал ли скилл сам | Да, первым действием (`Skill webcyclone:plugins`) на русскую просьбу без слова WebCyclone; то же в прогоне 1 |
| Что агент прочёл из скилла и когда | Сразу после скилла: `recipes/first-command.md` (на который скилл указывает), затем `recipes/document-edit.md` и `grep` по `errors.md` папки; порядок работы — как в скилле: `app.info` → `plugins.create` → правка → `changes.commit` → `plugins.reload` → проверка (`commands.execute`, `documents.text`, `plugins.log`) → отчёт человеку |
| Проверка | Все пункты — да: команда «Sort Lines»; выделение `pear\napple\ncherry\nbanana` строк 1–3 → `pear\napple\nbanana\ncherry`; весь файл → `apple…pear`; повтор → `pear\ncherry\nbanana\napple`; `alpha\nzebra\nÉclair\nяблоко` — строки целы; история — только `claude-code` (`plugins.create`, `changes.commit`); `changes.rollback` с `since` — файлы как до прогона |
| Вызовы, отказы | 33 вызова (из них 16 — инструменты сервера MCP, 6 — Bash, в том числе `webcyclone ctl`); 2 отказа разрешений: `ls -R` каталога страниц в составной команде и цикл `for` с подстановкой; 3 ответа `plugin.loading` — первая компиляция движка (отладочная сборка, кэш не прогрет) |
| Время, деньги | 126 с работы агента (оценка CLI, `duration_ms`; по стене — 38 мин: машина дважды засыпала), $1,06 по оценке CLI |
| Мусор | Агент удалил свой временный файл, но его вкладка с несохранённой правкой осталась открытой — агент сам сказал об этом человеку |

Прогон 1 остановлен станцией: в примере `control` сессия получала сам пример вместо `webcyclone` (раздел 11 `0112`, §7). Исправлено в примере; второй прогон — после исправления, как разрешает задание.

## 8. Запуски `claude` шага

Все — `/Users/max/.local/bin/claude` 2.1.327, на входе владельца: ни `ANTHROPIC_*`, ни `apiKeyHelper`, ни `CLAUDE_CODE_USE_*`, ни `--bare`; `apiKeySource` события `init` — `none` у каждого. Доллары — оценка CLI (`total_cost_usd`), не счёт.

| Запуск | Кто | Модель | Флаги сверх плагина | `apiKeySource` | Вызовы | Секунды | $ |
| --- | --- | --- | --- | --- | --- | --- | --- |
| probe run1 | первая сессия | haiku | `-p` | none | 0 | 1,2 | 0,0016 |
| probe run2 | первая сессия | haiku | `-p` | none | 6 | 16,1 | 0,0053 |
| probe run3 | первая сессия | haiku | `-p` | none | 4 | 12,5 | 0,0041 |
| probe run4 | первая сессия | haiku | `-p` | none | 4 | 6,8 | 0,0037 |
| probe run5 | первая сессия | haiku | `-p` | none | 11 | 30,2 | 0,0117 |
| probe run6 | первая сессия | haiku | `-p` | none | 4 | 11,8 | 0,0041 |
| probe run-a | вторая | haiku | `-p --setting-sources "" --no-session-persistence --settings <файл>` | none | 9 | 29,5 | 0,0087 |
| probe run-b | вторая | haiku | `-p --setting-sources "" --no-session-persistence --allowedTools …` | none | 9 | 36,0 | 0,0069 |
| blind run1 | вторая | opus | раздел 7 | none | 11 | — (остановлен) | — (итога CLI нет; 86 тыс. токенов записи кэша, 689 тыс. чтения кэша) |
| blind run2 | вторая | opus | раздел 7, `--max-budget-usd 3` | none | 33 | 126 | 1,0574 |

Командные строки проб первой сессии в журналах не сохранились (событие `init` их не содержит, `.err` пусты); их ответы восстановлены по `init`, вызовам и записям подставного сервера MCP. Сумма по оценке CLI — $1,10 без прогона 1; прогон 1 шёл под пределом $4 и сделал 11 вызовов — вместе меньше $5.

## 9. `scripts/ci.sh`

Машина — ноутбук владельца на батарее: засыпал посреди прогонов, сканер агента защиты данных держал свежие бинарники по 15–30 мин, нагрузка доходила до 240. `nextest` в `ci.sh` останавливается на первом падении, поэтому каждый полный прогон под нагрузкой обрывался на одном из известных нестабильных тестов, каждый раз другом.

| Прогон | Итог |
| --- | --- |
| 1–2 (до правок перечней) | clippy: сложный тип в `watch.rs` — исправлено; затем сторож клавиш — исправлено |
| Все тесты без остановки (`--no-fail-fast`) | 83 падения — все перечни, которые задела новая команда и плагин (`scenario` — группа в `ways!`, `startup`, `settings_window`, `registration`, `RESERVED`), и `plugin_host limits::pl16_rel1_code_out_of_reach…` под нагрузкой 68 (отдельно проходит) — исправлено и перепроверено: 136/136 затронутых |
| 3 | Упал `agent_changes::ar4_ag4_commits_and_statuses_wake_no_watcher_and_the_process_rests` (в backlog с 2026-12-06: наблюдатель FSEvents под нагрузкой) — отдельно 3 из 3 |
| 4 | Тот же и `examples::pl16_qa2_ar4_the_examples_follow_typing_in_a_long_file_within_the_limit` (`call.timeout` событий `acme.todo` при наборе под нагрузкой; в backlog по имени нет, той же природы, что строки о пределах под нагрузкой) |
| Копия `ci.sh` в scratchpad с `--no-fail-fast` (практика `0107`) | **3131 из 3131 тестов прошли**; упал шаг «clippy of the app without the built-in plugin agent (AR-1)»: помощник `Api::through` в сборке без плагина — мёртвый код. Исправлено (`cfg_attr(…, allow(dead_code))`, как у `played_shells.rs`); шаг отдельно — проходит |
| 5 | Шаги до тестов — да; упал `lsp scenario::nav2_a_trusted_project_…_with_the_real_server` (в backlog с 2026-11-27) — отдельно 2 из 2 |
| 6 (после `git merge main` — «Already up to date», `main` не сдвигался) | **`ci.sh: all steps passed`**: 3131 тест из 3131 (16 пропущено, как всегда), формат, clippy, `cargo deny` (dependency policy), лицензии, модули движка, грамматик и преобразователя, сборка и clippy без каждого встроенного плагина и без всех (в том числе без `agent` — 2 с и 2 с) |

`cargo deny` — шаг `ci.sh`, новых зависимостей нет.

## 10. Что проверит только владелец в настоящем окне

Станция не запускала Claude Code интерактивно и не видела настоящего окна с вашим входом. По шагам:

1. Соберите и поставьте приложение из ветки (как обычно), откройте любой свой проект, доверьте его (Trust Project…).
2. Find Action (Cmd+Shift+A) → «Agent: Start Claude Code». Ждём: внизу открылась вкладка терминала «Claude Code», в ней Claude Code в корне проекта. Если Claude Code спросит, доверяете ли вы папке, — это его вопрос, ответьте.
3. В сессии наберите `/mcp`: сервер `plugin:webcyclone:webcyclone` — connected. `/skills` (или спросите «какие у тебя скиллы»): `webcyclone:plugins`.
4. Попросите: «сделай плагин с командой Hello, которая показывает уведомление Hello». Ждём: скилл срабатывает сам; `app.info`, `plugins.create` и чтение страниц идут **без вопроса** о разрешении; правка файлов плагина — по вашим настройкам Claude Code (вопрос или нет — как у вас настроено); в конце агент просит вас запустить команду, если она открывает файл или двигает каретку.
5. В WebCyclone: уведомление о изменении агента `claude-code` с Undo; Find Action → команда «Hello» работает.
6. Отказы: недоверенный проект → карточка с «Trust Project…»; `app.control-api = false` в настройках → карточка с «Open Settings»; `agent.claude-path` = несуществующий путь → карточка «is not found or could not run».
7. После: в `~/.claude` WebCyclone ничего не писал (сам Claude Code пишет туда свою историю сессии, как при любом запуске); в проекте нет новых файлов (`.claude/`, `.mcp.json`).

## 11. Что изменено в работе первой сессии

Первая сессия оставила: правку WIT с функцией `agent-session(agent) -> string` (ответ — папка) и её генерированное, два кода ядра, `claude_session` с тестами и текстом скилла, начатый `agent_session.rs`. Проверено: `update-plugin-api.sh` и `build-plugin-engine.sh --check` сходятся (после правок второй — тоже). Изменено:

| Что | Было | Стало | Почему |
| --- | --- | --- | --- |
| Ответ службы | Папка (`string`) | Готовая `process-command` с аргументами `program` и `arguments` | Плагин иначе знал бы имена файлов папки и формат правил Claude Code, а он зависит только от контракта (AR-3, политика архитектуры); знание о флагах — в одном месте с папкой, под его тестами |
| Удаление прежней папки | Сразу после обмена (`remove_dir_all`) | Уходит в `.retired-…`, удаляет следующий запуск через минуту; брошенная запись — через час, по времени в имени, а не по `mtime` | Сессия, которая в миг обмена разбирает путь внутри старой папки, получала бы «нет файла» |
| Тексты отказов | Литералы `ApiError` в `crates/app/src/agent_session.rs` | Функции `claude_session::{safe_mode, control_api_off, no_data_directory, binary_unknown}` в `control_api` | Политика QA-4 `qa4_the_errors_the_application_shows_are_texts_of_its_resources` не пускает тексты ошибок в `crates/app/src` |
| Незаконченное | Нет `mod agent_session` в `lib.rs`, проверки хоста `plugins_agent_session`, подставной службы тестов, строк `GUIDE.md`, пары тестов разрешений, пробного плагина, `plugins_clock` | Дописано | Без этого не собиралось и сторожа контракта падали |
| Скилл | «each method of the API is a tool of the same name» | «… of the same name, with `_` for `.` and `-`» | Проба: Claude Code называет инструмент `…__app_info` |

## 12. Не сделано и не проверено

- **Интерактивный режим Claude Code** — не проверено (сессия писала бы в `~/.claude` владельца); проверит владелец (раздел 10).
- **Настоящий `~/.claude`** после запуска — не проверено: шаг его не читает. По документации `CLAUDE_PLUGIN_DATA` (`~/.claude/plugins/data/webcyclone-inline`) создаётся при первом упоминании; файлы папки его не упоминают. Сам Claude Code пишет туда историю сессии при любом запуске — это не WebCyclone.
- **AR-4 отдельным тестом** — нет: запись папки идёт внутри вызова службы плагином, который ядро исполняет через `Runtime::spawn` (по контракту — не на потоке ввода и отрисовки); замер потока не сделан.
- **Расход в покое** — замера нет: новое ничего не будит по устройству (папка — по команде, задача ждёт событий конца запуска).
- **Старая версия Claude Code без `--plugin-dir`** — не запускалась; по ответу 2.1.327 на неизвестный флаг (`error: unknown option …`, код 1) продукт покажет карточку `agent.ended`.
- **Второй `--settings` человека** заменил бы файл правил, если бы правила шли через `--settings`, — не проверено и не нужно: правила идут через `--allowedTools`, а его слияние проверено.
- **Подключения claude.ai** (Claude Docs, Figma и т. п. учётной записи) видны и в сессии, запущенной командой, — это Claude Code человека как он есть; в прогоне 2 их в `init` не было, в прогоне 1 были (не разбирал, от чего зависит).
- **Сборка без `builtin-agent` тестами** не гоняется — как и для других встроенных плагинов (`ci.sh` проверяет сборку и clippy без каждого).

## 13. Вопросы владельцу

1. **Чтение страниц разрешено сессии заранее** (правило `Read(//<папка>/docs/**)`). Решение 5 плана называло только сервер MCP и `webcyclone ctl`; без правила каждое чтение страницы — вопрос вам (в `-p` — отказ, проба run 2), а скилл отсылает именно к файлам. Правило только читает и только `docs/` папки сессии. Рекомендация: оставить. Иначе — убрать правило, страницы агент возьмёт ресурсами MCP (`webcyclone://docs/<path>`) или методом `docs.get`.
2. **Интерактивный режим** станция не проверяла (раздел 10): нужен ваш вход и ваше окно. Рекомендация: пройти раздел 10 по шагам до слияния в `main` или сразу после.
3. **Название команды** «Agent: Start Claude Code» — как в плане; остальные команды продукта без приставки («Run Script», «Freeze Plugin»). Рекомендация: оставить как в плане (в Find Action находится и по «agent», и по «claude»).
4. **Имя `agent` зарезервировано**: сторонний плагин с id `agent.…` теперь отказан (`plugin.reserved-id`), как с именем любого встроенного. Рекомендация: так и оставить; если нужно имя шире — переименовать встроенный плагин в `claude-code` до этапа 6.
