# Этап 5, шаг 9, часть Б: обзор, рецепты, ошибки, закрытое, `docs.*` и ресурсы MCP

Дата: 2026-12-06. Ветка `s5-docs`, начата на `a289d32` (`main`), слит `main` `ada1752` (часть А, `0099`), затем `d2afdc3` (долг «три лица» шагов 5–8). Запись решения — `docs/decisions/0100-agent-docs.md`. Требования: AG-7, AG-8, AG-1, AG-2, AG-3, AG-4, AG-5, AG-6, AG-9, AG-10, AG-11, AR-4, QA-1, QA-2.

## Вывод

`docs/agent/` целиком в бинарнике (скрипт сборки обходит папку), `docs.list` и `docs.get` отвечают, те же страницы — ресурсы MCP моста (`webcyclone://docs/<путь>`), проверены настоящим клиентом. Обзор написан руками; десять рецептов — страницы, которые тест исполняет против работающего приложения настоящим `webcyclone ctl` и сверяет каждый ответ; страницы ошибок (303 кода) и закрытого генерируются из данных с тестами в обе стороны. Пять запусков агента-читателя без исходников на дешёвой модели: пять плагинов сделаны без правок человека там, где разрешение не нужно; в задаче, где нужно разрешение, агент верно остановился и сказал, что делать человеку; по двум запускам исправлен обзор.

## 1. Правки контракта, ядра и общих файлов

| Что | Правка |
| --- | --- |
| Контракт (WIT), ядро, хост, движок | Нет |
| `control_api` | Новые `build.rs` (вложение `docs/agent`), `documentation.rs` (страницы, `docs.get`, ссылки, URI), `codes.rs` (данные ошибок: `CORE` — 174 кода ядра, `OTHER` — 67 кодов вне ядра), `pages.rs` (генераторы `errors.md`, `closed.md`); `mcp.rs` — ресурсы; `methods/docs.rs` — поле `about` у `DocPage`, тексты методов; `table.rs` — `API_VERSION` 0.3.0 → **0.4.0**; `not_yet.rs` — после слияния пуст, `name` и `m` убраны; `errors.rs` — из текста `control.person-only` убрано «(AG-5)» |
| Приложение | `control/docs.rs` — обработчики `docs.list`, `docs.get` (`Runs::Server`) |
| Тесты | `control_api/tests/agent_docs.rs` (8), `app/tests/application/recipes.rs` (14: 10 рецептов, разбор, сравнение, список страниц и `docs.*` через три лица — строки `docs.list`, `docs.get` в `THROUGH` `faces.rs`), `app/tests/policy/error_codes.rs` (2), `app/tests/control/main.rs` (+1, и правка `ag1_mcp_serves_a_client_of_either_era`: ресурсы теперь объявлены), `reading.rs` (вызовы `docs.list`, `docs.get` в тесте каждого метода) |
| `plugin-sdk/template/plugin.toml` | Комментарий называет и документацию для агента (`docs.get`): агент получает файл из `plugins.create` и не видит путей репозитория |
| Общие файлы | `scripts/update-plugin-api.sh` — строка `agent_docs matches_the_`; `crates/app/tests/application/main.rs`, `crates/app/tests/policy/main.rs` — по строке `mod`; `docs/backlog.md` — 4 строки в конце. `Cargo.toml`, `Cargo.lock`, `crates/app/Cargo.toml`, `deny.toml`, `scripts/ci.sh`, `architecture.rs` не менялись |

Новых зависимостей нет.

## 2. Страницы

| Страница | Как сделана |
| --- | --- |
| `README.md` — обзор | Руками |
| `recipes/first-command.md`, `plugin-setting.md`, `key-binding.md`, `tool-window.md`, `document-edit.md`, `permissions.md`, `plugin-error.md`, `record-and-test.md`, `roll-back.md`, `ide-settings.md` и папки их плагинов `recipes/<имя>/` | Связки — руками; вызовы — руками, ответы — исполнением (тест пишет их в режиме обновления и сверяет без него); папки — последней версией файлов страницы |
| `errors.md` | Генерируется (`pages::errors_page`) из `errors::ABOUT`, `codes::CORE`, `codes::OTHER` |
| `closed.md` | Генерируется (`pages::closed_page`) из `policy::CLOSED`, `WHEN_UNSAVED`, `CLOSED_SETTINGS`; неизменные абзацы — в генераторе |
| `methods.md` | Выход шага 2, сделан заново скриптом (методы `docs.*`, `contract.*`, версия 0.4.0) |
| `points/`, `examples/` | Часть А (`0099`), вложены без её участия |

## 3. Требование или пункт задания → чем проверено

Команды: `CA` — `cargo test -p webcyclone-control-api --test agent_docs`, `APP` — `cargo nextest run -p webcyclone-app --test application`, `CTL` — `… --test control`, `POL` — `… --test policy`.

| Пункт | Чем проверено | Итог |
| --- | --- | --- |
| 1. Вложение обходом, файлы части А без её участия | `CA ag7_every_file_of_the_folder_is_in_the_binary_as_it_is`; после слияния — 222 файла, из них 181 — части А (`points/`, `examples/`), тест тот же | Проходит |
| 1. `docs.list` с заголовком и строкой «о чём» | `CA ag7_every_page_is_listed_with_a_title_and_what_it_is_about`; `APP reading::ag1_ag7_every_method_answers…` (ответ по схеме) | Проходит |
| 1. Путь — недоверенный ввод | `control_api --lib documentation::tests::ag7_sec1_a_path_is_untrusted_input` (12 путей: `..`, абсолютные, `\`, пробел, NUL…) | Проходит |
| 1. Неизвестная страница — ближайшие имена; папка — её файлы | `CA ag7_rel1_docs_get_gives_every_file_within_its_limit` | Проходит |
| 1. Большая страница в пределе ответа | Тот же тест: каждый файл помещается в 4 МиБ. Предложение поля `section` — backlog | Проходит |
| 2. Ресурсы MCP, `resultType`, `ttlMs`, `cacheScope`, обе эпохи | `CTL ag7_ag1_mcp_gives_the_pages_of_the_documentation_as_resources` | Проходит |
| 2. Настоящий клиент | Claude Code 2.1.327, `--strict-mcp-config`, `--setting-sources ""`, `claude-haiku-5-5`, один запуск: трасса `server/discover` → `resources/list` (61) → `tools/list` → `resources/read README.md`; ответ модели — «61, README/closed/errors, `# WebCyclone for agents`» | Работает |
| 3. Обзор одним файлом без перечней | Руками; ссылки — `CA ag7_every_link…`; читатели (раздел 5) | — |
| 4. Рецепты — тесты в CI (AG-8) | `APP recipes::` — 10 рецептов и 3 теста разбора и сравнения; 3 прогона подряд по 13 из 13 после последних правок | Проходит |
| 5. Каждый код назван | `CA ag6_ag7_every_code_is_explained…` (ядро), `POL error_codes::*` (преобразователь и коды, написанные текстом в исходниках) | Проходит |
| 6. Закрытое | `CA ag5_ag7_the_page_of_what_is_closed_matches_the_rules` | Проходит |
| 7. Глазами читателя | Пять запусков, раздел 5 | 5 из 5 |
| Ссылки ведут на страницы (и части А) | `CA ag7_every_link_of_a_page_leads_to_a_file_of_the_documentation` после слияния | Проходит |

## 4. Новые тесты и проверка возвратом ошибки

Скрипт мутаций — в scratchpad сеанса (`mut/run.py`): правка, тест, первые строки отказа, восстановление копией с новым временем изменения.

| Мутация | Что сказал тест |
| --- | --- |
| Код ядра выпал из `CORE` | `plugin.invalid-version: a code of the core without its explanation: add it to CORE…` (`agent_docs.rs:69`) |
| Строка `errors.md` изменена | «docs/agent/errors.md is not what the data gives, run `sh scripts/update-plugin-api.sh`», строка и обе версии |
| Строка `closed.md` изменена | То же для `closed.md` |
| Битая ссылка в обзоре | «README.md: the link to `closd.md` leads to no file of docs/agent» |
| Страница без заголовка | «recipes/roll-back.md: no heading `# …`» |
| Скрипт сборки пропускает файл | «the files of docs/agent: build again, the build script walks the folder» и списки |
| Ближайшие имена пусты | `docs.get` неизвестной страницы — нет `errors.md` в совете |
| `..` пропущен проверкой пути | `ag7_sec1_a_path_is_untrusted_input` с путём |
| Ответ на странице рецепта изменён | «docs/agent/recipes/first-command.md:32: `commands.list` answers otherwise than the page says», ответ страницы, настоящий ответ и команда обновления |
| Файл папки рецепта изменён | «…/first-command/src/main.ts is not the last version of the file on the page» |
| Страница без строки списка рецептов | До макроса — ошибка сборки (длина массива); после — `ag7_ag8_every_page_of_recipes_runs` со списками |
| Код `OTHER` переименован | «plugin.stack-overflow (crates/plugin_host/src/instance.rs:658): a code an agent may meet without its explanation…» |
| Мост без `resources` | `ag7_ag1_mcp…`: ответ `initialize` без `resources` |
| Чтение ресурса без `ttlMs`/`cacheScope` | Сначала **не поймано**: `rmcp` сам ставит `0` и `private` (`fill_missing_cache_hints`); тест теперь требует наши `3600000` и `public` — ловит |

## 5. Запуски читателя

Каждый: новый экземпляр (пример `control`, свой `WEBCYCLONE_CONFIG_DIR` в scratchpad), пустой каталог с копией `docs/agent/`, `claude -p --model haiku --strict-mcp-config --setting-sources "" --settings '{"disableAllHooks":true}' --no-session-persistence`, инструменты `Read, Write, Edit, Glob, Grep`, ресурсы MCP и методы моста (`--agent reader`). Запрос — задача и «используй только документацию и сервер MCP». После — мои вызовы проверки. Скрипт — `reader.py` в scratchpad.

| № | Задача | Итог | Что искал и не нашёл, где ошибся | Что исправлено |
| --- | --- | --- | --- | --- |
| 1 | `demo.focus`: пункт строки состояния и команда, меняющая его текст | Сделано за 29 с, 23 хода, $0,015: `[[status-item]]` с `initial`, `statusBar.update`, проверка по `plugins.log`; честно сказал, что текст строки состояния API не читает | Ничего | — |
| 2 | `demo.marker`: команда вставляет строку `// checked` первой строкой активного документа | Плагин верен (`documents.active`, `text`, `apply` с версией); остановился на разрешении и сказал человеку, что разрешить | Сначала просил только `write`; увидел «no active editor» и решил, что нужно `read` — на деле без ответа человека активный редактор не виден вовсе | Обзор: список файлов без разрешения на чтение пуст, не ошибка |
| 3 | `demo.dots`: настройка числа точек, команда пишет их в журнал, сменить на 5 | Сделано за 23 с: `..`, затем `.....`; `settings.list` — `value: 5, origin: user` | Ничего | — |
| 4 | `demo.outline`: окно справа с деревом из двух групп по три, проверить, заморозить | Сделано за 39 с: увидел по журналу, что свёрнутые группы ядро не спрашивает, сделал их раскрытыми, заморозил (`frozen: true`, изменение `plugins.freeze`) | Ничего | — |
| 5 | Задача 2 после правки | Плагин верен; первый вызов — `call.timeout` (первая загрузка отладочной сборки под нагрузкой ~16), второй — без ошибки; остановился на разрешении | Засомневался, хватит ли `write` без `read` | Обзор и рецепт `document-edit`: запись включает чтение (так в ядре: «Writing a place gives reading it») |

Выдать разрешение на настоящем экземпляре я не смог: файл ответов, написанный не окном, не выдаёт ничего (так задумано, граница AG-5), а синтетического ввода на этой машине нет. Поэтому вставка строки в задаче 2 проверена не на экземпляре читателя, а тем, что его код совпадает с кодом рецепта `document-edit`, который тест исполняет с разрешением (**не проверено** на коде читателя).

Настоящий клиент MCP отдельно — раздел 3. Настройки владельца (`~/.claude`) не менялись: запуски с `--setting-sources ""` и `--no-session-persistence`; в запросах нет ничего о владельце и проекте.

## 6. Найдено в продукте (не исправлено, в backlog)

- `plugins.reload` плагина, чей код не загрузился, после загрузки следующей версии вызовом команды под нагрузкой отвечал прежним `failed` (2 из 4 параллельных прогонов рецепта). Рецепт `plugin-error` разделён на два плагина.
- В тестах без наблюдателя диска после отката `keymap.toml` `commands.list` дважды из ~16 параллельных прогонов 30 с показывал откатанную привязку. Рецепт `ide-settings` после отката читает историю, а не раскладку.
- `documents.active()` без разрешения отдаёт пустое значение без ошибки — так задумано (только читаемые файлы), теперь написано в обзоре.
- Под нагрузкой `ci.sh` один раз упал тест шага 8 `replay::examples::ag11_qa2_no_console_replays_without_a_difference` (`extra-call settings.get`); отдельно 3 из 3.

## 7. Что нужно шагу 10

- Агент приёмки получает `docs/agent/` двумя путями: копией папки в его каталоге и ресурсами MCP моста (`webcyclone://docs/<путь>`, и без работающего приложения); `docs.get` — то же через метод. Обзор — `README.md`.
- Подключение — как в запусках раздела 5: `--mcp-config` с `"command": "<webcyclone>", "args": ["ctl", "--agent", "<имя>", "mcp"], "env": {"WEBCYCLONE_CONFIG_DIR": "<каталог экземпляра>"}` и `--strict-mcp-config`; инструменты файлов — `--add-dir <каталог>/plugins`, чтобы агент писал файлы плагина.
- Человек приёмки отвечает на вопрос о разрешениях в окне: без этого задание с правкой файлов проекта не доводится до конца (раздел 5, запуск 2).
- `recipes::` — тесты приложения; при изменении ответа любого метода, который рецепт вызывает, CI падает с командой обновления.

## 8. CI

`sh scripts/ci.sh` из корня, загрузка машины 7–24 (рядом станции):

| Прогон | Итог |
| --- | --- |
| 1 (до слияния) | Упал `reading::ag1_ag7_every_method_answers_as_its_schema_and_its_example_say`: `docs.list`, `docs.get` отвечают и не вызывались в тесте — вызовы добавлены |
| 2 | Упал `plugin-host::recording replay::examples::ag11_qa2_no_console_replays_without_a_difference` (шаг 8, под нагрузкой; отдельно 3 из 3) — строка в `docs/backlog.md` |
| 3 | **Все шаги прошли: 2913 тестов, 16 пропущено**; `cargo deny`, лицензии, модули движка и грамматик, сборка и clippy без каждого встроенного плагина и без всех (AR-1). Коммит `61c9ea8` |
| 4 (после `git merge main`, часть А) | Снова тот же тест шага 8 (последним из 2974, при загрузке ~16) |
| 5 | **Все шаги прошли: 2974 теста, 16 пропущено**; те же шаги после тестов прошли. Коммит `9671fef` |
| 6 (после второго `git merge main`, `d2afdc3`) | Упал мой `recipes::ag7_ag8_recipe_ide_settings`: первый `settings.set` страницы — `call.timeout` 15 с, он ждал в очереди создания репозитория конфигурации под нагрузкой. Тест теперь ждёт создания репозитория (`changes.list`) до первого шага страницы; 14 из 14 тестов рецептов |
| 7 | Снова тест шага 8 `ag11_qa2_no_console_replays_without_a_difference` (строка в backlog) |
| 8 (финальный) | **Все шаги прошли: 2984 теста, 16 пропущено**; `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok; лицензии, модули движка и грамматик, сборка и clippy без каждого встроенного плагина и без всех (AR-1) |

Тест шага 8 упал в 3 из 8 полных прогонов при загрузке ~16 — стоит поднять его приоритет в backlog. Тесты рецептов отдельно после последних правок — 3 прогона по 13 из 13; при параллельной нагрузке два из ~20 прогонов ловили гонки продукта (раздел 6), рецепты перестроены, после этого падений рецептов нет. Процессов станции после работы нет (`ps` по пути рабочей копии и scratchpad).

## 9. Что не сделано и не проверено

- Страница `methods.md` (179 КБ) больше, чем клиент MCP отдаёт модели за раз; чтение частями — предложение в backlog (поле `section`, младшая цифра версии). В запусках читатель её не открывал: хватало обзора, рецептов и `contract.get`.
- Проверка «на машине человека» — окно, уведомления, строка состояния глазами — не делалась (правила этапа: без снимков с фокусом).
- Вставка строки читателем при выданном разрешении — **не проверено** на его экземпляре (раздел 5).
- Другие клиенты MCP, кроме Claude Code, — не проверены.

## 10. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| 1. Поле `about` у `docs.list` — изменение формы, `API_VERSION` 0.4.0 | Принять: метод до этого шага не отвечал |
| 2. Ресурсы MCP — `ttlMs` час, `public` | Принять: страницы — данные бинарника |
| 3. Чтение больших страниц частями (`section` у `docs.get`) | Отложить до заданий приёмки, как поле `lines` у `documents.text` |
| 4. Рецепты обновляются отдельной командой (тест приложения), а не `update-plugin-api.sh` | Принять: скрипт стал бы на минуты дольше на каждой правке WIT |
