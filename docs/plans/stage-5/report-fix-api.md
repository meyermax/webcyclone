# Этап 5, шаг 10: исправления проверки А — запреты API управления, откат, пределы

Дата: 2026-12-07. Ветка `s5-fix-api`. Требования: AG-1, AG-4, AG-5, AG-6, SEC-1, SEC-2, REL-1, AR-4, PL-15, QA-2. Запись решения — `docs/decisions/0102-review-a-fixes-api.md`. Основа — отчёт проверки А `docs/plans/stage-5/review-a.md`.

## 1. Правки контракта, ядра и общих файлов

- **Контракт (WIT), только в коммите C3:** поле `program: bool` записи `setting` (`crates/plugin_api/wit/settings.wit`); выходы генератора (`sh scripts/update-plugin-api.sh`) и модуль-движок с отметкой (`sh scripts/build-plugin-engine.sh`) пересобраны; после слияния с `main` — пересобраны ещё раз. Версия контракта 0.4.0 не менялась: манифест без поля читается как раньше (`fields.flag`).
- **Ядро (`core`):** область агента (`for_agent`, `ForAgent`, `is_for_agent`) и `WithOrigin` в `call/origin.rs`; `call_at`, `run`, события в очереди и их слияние (`events.rs`, `running.rs`); `with_call_origin` возвращает прежнее и при панике; `SettingsStore::start` несёт область; раскладка: `Keymap::is_occupied` и правило «команда только человека не забирает клавиши нижнего слоя» (`keymap/resolve.rs`); `says_the_product` (`registry/check.rs`); файл отметок агентов `permissions/agents.rs`; `Grant::forget_for_agent` (C2).
- **`control_api`:** `Handlers::main/long` ставят область для методов действия; бюджет байт ответов в `server.rs` (`Limits::max_answer_bytes`, `max_connection_answer_bytes`, `Running::answer_bytes`); `settings.list` — поле `closed`; `policy::may_change_described` (C3); тексты методов, `errors.rs`, генератор `closed.md` (`pages.rs`). **API управления: 0.7.0** (на ветке 0.5.0; `main` к слиянию был 0.6.0), `methods.stamp` перезаписан.
- **`config_repository`:** модуль `saves` (новая зависимость крейта `sha2` — уже в дереве, `Cargo.lock` — одна строка), запись `settings.toml`/`keymap.toml` целиком при откате, `git.path` по слову человека, имя в отказе `changes.commit`, `close_settings` (C3).
- **`plugin_host`:** происхождение загрузки, `Lazy.for_agent`, `restart_answering`, `Job::ForAgent`, `in_task`, `AgentWrites` и `Pending.by_agent` папки глобальных плагинов, `LazyHandlers` событий и настроек, `Answers` (отметки агентов, C2 — снятие).
- **Общие файлы:** `Cargo.lock` (строка `sha2` у `webcyclone-config-repository`); `crates/app/tests/application/main.rs` — строка `mod review_a_fixes;`; `docs/backlog.md` — строки в конце. `scripts/ci.sh`, `deny.toml`, `architecture.rs`, `application.rs` не менялись. Области станций «Исправления А: запись» и «Проверка Б» не правил: их файлы пришли слиянием `main` без конфликтов, кроме `instance.rs`/`running.rs`/`lazy.rs` (часы обработчика `0104`) — разрешено построчно, их поведение сохранено.

## 2. Вывод

Все семь тестов находок этой станции проходят без `ignore` и без изменения утверждений: Н1, Н2, Н3, Н4, О1, О6 (приложение) и О2 (крейт репозитория); тесты записи (Н5–Н7, О3, О4) сняла станция «Исправления А: запись», они пришли слиянием. Сверх тестов находок — сторожа классов: каждый метод действия таблицы проверен на то, что код плагина, который он заставляет исполниться, — вызов агента (сторож нашёл две утечки, которых не было в отчёте: событие документа от команды редактора агента и загрузка после `recording.start`); каждая текстовая настройка ядра и встроенных плагинов говорит, называет ли она программу. Два решения до слова владельца — отдельные коммиты C3 и C2 (раздел 4).

Коммиты: C1 `26e7b1f` (без решений владельца), C3 `c62ba58` (настройки программ), C2 `ff49c1a` (код агента теряет `clipboard`/`secrets`), слияние `main` — `79af689`, отчёт — этот коммит.

## 3. Находки: причина, что сделано, тесты, возврат ошибки

| Находка | Причина | Что сделано | Тест находки (без `ignore`) | Свои тесты класса | Возврат ошибки → что сказал тест |
| --- | --- | --- | --- | --- | --- |
| Н1, ч. 1 | `by_agent` ставил только `commands.execute`; загрузка модуля — с `Default`; обёртки хоста (`Filtered`, `LazyHandlers` событий и настроек) звали код плагина после `await` и теряли происхождение (и глубину цепочки); задания проекта, задачи и потоки теряли область | Область агента в ядре; её ставит сервер для каждого метода действия; её несёт каждый переход потока; загрузка — с происхождением запроса; `Running` держит происхождение на каждом шаге future обработчика | `application review_a::ag5_review_a_code_an_agent_makes_run_gets_no_clipboard` | сторож `review_a_fixes::ag5_every_method_that_acts_makes_code_run_as_the_agent` (14 методов); `plugin-host lifecycle agent::ag5_sec1_the_secrets_are_refused_to_code_a_method_of_an_agent_makes_run` (секреты — служба тестов, связка ключей не трогается) | `Handlers::long` без области → «loaded: copied by the person»; запись изменения без области → «changed: copied by the person»; сторож: без `WithOrigin`, без области в `in_task`, без `Job::now`, без `by_agent` папки — по «got the clipboard»; без `Lazy.for_agent` — «loaded: host.not-connected» |
| Н1, ч. 2 (C2) | Выданное человеком плагину остаётся, когда код пишет агент | Изменение кода агентом (и Redo человека) снимает `clipboard` и `secrets` до ответа человека; вопрос и уведомление говорят «its code changed by an agent» | — | `review_a_fixes::ag5_sec1_a_plugin_whose_code_an_agent_changed_asks_for_the_clipboard_again` (диалог Allow, правка человека не снимает, коммит агента снимает, ответ возвращает); `core permissions::tests::ag5_sec1_a_change_of_the_code_by_an_agent_takes_back_the_clipboard_and_the_secrets` | без снятия → «not done in time: asked again»; чтение буфера оставлено → тест ядра; вопрос молчит → «Copier (acme.copier)» |
| Н2, Н3 (C1) | Репозиторий читал `git.path` при каждой операции | `git.path` — с первой операции и после сохранения человеком в WebCyclone | `review_a::ag4_review_a_a_change_of_git_path_rolls_back`, `…::ag4_ag5_review_a_the_undo_of_the_person_runs_no_program_an_agent_named` — прошли уже в C1 | `config_repository tests::search::ag4_ag5_a_git_path_an_agent_writes_runs_nothing_and_rolls_back` | перечитывать всегда → «the git an agent named ran» |
| Н2, Н3, О1 (C3) | Настройки программ открыты агенту (`0097`, раздел 9) | Признак `program` у описания; отказ `control.person-only`; `closed` в списке; репозиторий отказывает `changes.commit`/откату агента, меняющим закрытую настройку | `review_a::ag5_review_a_no_program_an_agent_names_starts_without_the_person` | сторож `review_a_fixes::ag5_sec1_every_setting_that_could_name_a_program_says_whether_it_does`; `…::ag5_a_setting_that_names_a_program_is_the_persons_by_every_face` (три лица); `config_repository tests::search::ag5_ag4_a_setting_only_a_person_changes_is_not_committed_or_rolled_back_by_an_agent` | признак не читается → тест О1 и трёх лиц; признак снят с `shell-arguments` → сторож: «terminal.shell-arguments of terminal»; проверка репозитория снята → тест крейта и трёх лиц |
| Н4 | «Занято» — только привязки в силе | Занятые — и снятые `[[unbind]]` привязки слоёв по умолчанию и плагинов; команда «только человек» не забирает клавиши нижнего слоя | `review_a::ag5_review_a_keys_an_agent_took_away_are_not_free_for_a_closed_command` | `review_a_fixes::ag5_keys_the_person_unbound_are_not_free_for_a_closed_command`, `…::ag5_keys_a_plugin_binds_after_an_agent_are_the_plugins_not_the_closed_commands`, `…::ag5_a_key_binding_of_a_plugin_of_an_agent_names_no_closed_command`; `core keymap::tests::ag5_*` (2) | без снятых → «cmd-a» привязан к `app.trust-project` и тест ядра; без обратного правила → тест приложения и `tests.rs:1349` |
| О2 | Отметки «сохранено человеком» — в памяти одного процесса | Отметки на диске под замком репозитория с отпечатком байт | `config_repository tests::review_a::ag4_review_a_a_save_of_the_person_in_another_process_is_theirs` | `tests::saves::*` (4) | диск не читается → тест находки и 3 из 4; без отпечатка и предела → 2 |
| О5 | Ответы в очереди без предела байт | Бюджет 64 МиБ процесса и 32 МиБ подключения, взятый пределом метода до его начала | (теста проверки не было) | `control-api channel_tests::messages::rel1_clients_that_read_nothing_hold_at_most_the_budget_of_answers`, `…::rel1_a_connection_that_asks_for_much_is_refused_before_the_answer_is_made`; замер — раздел 5 | бюджет не отказывает → оба теста |
| О6 | Подстрока `webcyclone` | Сравнение без знаков, со сведением похожих букв; id и «made by an agent» в уведомлении и вопросе | `review_a::ag5_pl15_review_a_a_plugin_is_not_named_like_the_product` | `core registry::tests::sandbox::pl15_ag5_a_name_that_reads_as_the_product_is_refused_however_it_is_written`; `review_a_fixes::pl15_ag5_the_question_names_the_id_and_that_an_agent_made_the_plugin`; `core permissions::agents::tests::ag5_a_mark_of_an_agent_is_kept_by_plugin_and_place` | старая проверка → оба теста имени; отметка не читается → «Updates (acme.asks)» |
| Неудобства | Строгое `ProjectPaths::name`; отказ без имени | `documents.text`: `./`, `//`, другой регистр на ФС без регистра; отказ `changes.commit` называет имя | — | `review_a_fixes::ag2_ag6_documents_text_takes_a_name_written_another_way` (три лица); `config_repository tests::attribution::ag6_ag4_a_refused_name_of_the_configuration_says_the_name_to_give`; тест проверки А `ag4_ag5_review_a_changes_commit_takes_names_of_the_configuration_only` и тесты отказов шага 4 — без правки | без `tidy` / без поиска в регистре → тест трёх лиц; без имени → тест крейта |
| П. 8, гонка А | Ответ `plugins.reload` брал статус до шага, который начал сам | `restart_answering`: шаг отвечает отправителю reload | — | `plugin-host lifecycle window::pl18_ag3_a_reload_ends_when_the_files_fixed_meanwhile_are_loaded`; рецепт `plugin-error` снова прямой (исправленный `acme.typo` → `running`) | без отправителя → тест хоста |
| П. 8, гонка Б | Хранилищам о файле отката говорил только опрос раз в 500 мс | Изменение и откат отвечают после перечтения хранилищами каждого проекта | — | три теста `control_actions` без `read_files_again`; рецепт `ide-settings` снова читает раскладку после отката | без перечтения → 3 теста |
| П. 10 | `git read-tree -m -u` удаляет и создаёт файл (опыт: 14% чтений — нет файла, 2% — пуст); тест ждал первого следствия | Откат пишет `settings.toml`/`keymap.toml` переименованием до `read-tree`; тесты ждут уведомления об откате | `control_actions::ag4_ui1_a_series…` (ожидание — конец отката) | `config_repository tests::rollback::ag4_rel1_a_reader_never_sees_the_settings_missing_during_a_rollback` | без записи целиком → «reads that found no file, and an empty one» |

Опыт пункта 10 (скрипты в scratchpad станции): 150 × 2 `git read-tree -m -u` файла 12 КБ при читателе в цикле — 281 633 чтения, нет файла 38 954, пуст 6 386; с предзаписью переименованием и `update-index` — 282 563 чтения, 0 и 0.

## 4. Два решения по рекомендации проверки — отдельные коммиты

| Коммит | Что | Как отменить |
| --- | --- | --- |
| C3 `c62ba58` | Настройки программ закрыты агенту, признак `program` в WIT | `git revert c62ba58`. После слияния `main` и C2 — четыре конфликта: `review_a_fixes.rs` (граница тестов C3 и C2: убрать тесты C3, оставить тест C2), `docs/agent/README.md` (одна строка обзора: убрать предложение о настройках программ, оставить о коде агента), модуль-движок и его отметка (`sh scripts/update-plugin-api.sh`, затем `sh scripts/build-plugin-engine.sh`). Тест О1 возвращает свой `#[ignore]`, тест шага 5 `ag5_ag6_a_setting_is_checked_before_anything_is_committed` — прежнюю строку о `git.path`; Н2 и Н3 остаются зелёными — их держит C1. Пробная отмена: конфликты названы `git revert --no-commit`; сборка после разрешения — **не проверена** |
| C2 `ff49c1a` | Код, изменённый агентом, теряет `clipboard`/`secrets` до ответа человека | `git revert ff49c1a`; после слияния — один конфликт в `crates/control_api/src/pages.rs` (строка таблицы рядом со строкой слияния: оставить строку без предложения о коде агента), затем `sh scripts/update-plugin-api.sh`. **Проверено** пробной отменой: сборка и 20 тестов (`review_a_fixes`, `review_a`, `permissions`) прошли; дерево возвращено к `79af689` |

## 5. О5: замер настоящим процессом

Пример `control` (отладочная сборка, `WEBCYCLONE_CONFIG_DIR` — свой временный каталог), документ `big.txt` 3 МиБ открыт `editor.open-file`; 16 подключений × 8 `documents.text` без чтения; `ps -o rss`. Сценарий — свой файл `slow_readers.py` в scratchpad станции (пример не правился).

| Сборка | Покой | Пик | Через 12 с после ухода клиентов | `app.info` отвечает |
| --- | --- | --- | --- | --- |
| До (бюджет снят временной правкой, затем возвращён) | 155 МиБ | 621 МиБ (+466) | 360 МиБ | да |
| После (`26e7b1f`) | 155 МиБ | 181 МиБ (+26) | 180 МиБ | да |

Проверка А мерила +423 МиБ при тех же 16 × 8 × 3 МиБ.

## 6. Требование или пункт задания → чем проверено

| Пункт | Чем проверено | Итог |
| --- | --- | --- |
| 1, ч. 1 — `by_agent` всех вызовов по методу агента; сторож | тест Н1, сторож 14 методов, тест секретов хоста; 2 + 4 + 1 возврата ошибки | Сделано; две утечки сверх отчёта найдены сторожем и закрыты |
| 1, ч. 2 — снятие выданного, текст вопроса | тест приложения через диалог, тест ядра; 3 возврата | Сделано (C2) |
| 2 — настройки программ, признак, сторож, `commit`/`rollback` | тесты О1, трёх лиц, сторож настроек, тест крейта; 3 возврата | Сделано (C3); откат и Undo не зависят от `git.path` уже в C1 |
| 3 — Н4, обратный порядок, `[[key-binding]]` | 1 + 3 + 2 теста; 2 возврата | Сделано |
| 4 — О2 | тест находки + 4 | Сделано |
| 5 — О5 | 2 теста сервера; замер раздела 5 | Сделано |
| 6 — О6 | тест находки + 3 | Сделано |
| 7 — неудобства | 2 теста; тесты отказов шага 4 и проверки А без правки | Сделано |
| 8 — две гонки, рецепты | тест хоста; 3 теста без `read_files_again`; рецепты `plugin-error`, `ide-settings` прямые (14 из 14 рецептов, 3 прогона) | Сделано; гонка «сестра» — граница |
| 9 — страницы | `closed.md`, `errors.md`, `methods.md`, `points/setting.md` — скриптом; обзор, `ide-settings`, `plugin-error`, GUIDE — руками; `agent_docs` и `reference` тесты | Сделано |
| 10 — файл настроек при откате | опыт; тест крейта; ожидание теста серии | Продукт: файл исчезал. Исправлено |

## 7. Что осталось границей (подробно — `0102`, раздел 9)

Плагин, который откладывает чтение буфера до вызова человека (закрыто частью 2 только для кода агента); код человека, пишущий буфер в консоль, `diagnostics.list` и `documents.text` как обратный канал; фоновые задачи редактора после метода; правка файлов мимо API (`0089`); окно между сохранением человека во втором процессе и записью отметки; вызов сразу после `changes.commit` (гонка «сестра»); откат человеком отката агента не снимает выданного.

## 8. Изменения существующих тестов (утверждения находок не менялись)

- `review_a::ag4_ag5_review_a_the_undo_of_the_person_runs_no_program_an_agent_named`: ожидание — конец Undo (уведомление «Rolled back»), не первый записанный файл: задача, говорящая человеку об откате, иначе переживала тест («app was released before async operation completed»). Утверждение `!runs.exists()` прежнее.
- `control_actions::ag4_ui1_a_series…`: ожидание конца отката (п. 10). Три теста `control_actions` — без `read_files_again`, они теперь сторожат гонку Б.
- `plugins_window::pl18_every_action…`: «loaded again» говорится после загрузки — ожидание и статуса, и уведомления.
- `permissions::pl15_a_person_answers…`: уведомление называет id («Asker (acme.asker)»).
- `agent_changes::ag6_ui1_a_repository_that_does_not_work…`: «нет git» — после сохранения человеком `settings.toml` (правило `git.path`).
- `config_repository tests::isolation`: вред от настроек `git` показан на файле плагина (`settings.toml` откат больше не пишет через `git`); `tests::search::sec2_…`: новый `git.path` — после сохранения человеком.
- `recipes`: `reloads` сравнивается по виду (1 или 2 по времени наблюдателя).
- C3: `control_actions::ag5_ag6_a_setting_is_checked_before_anything_is_committed` — длинный текст на `terminal.font-family`, `git.path` — отказ (было допущение шага 5).
- C2 → C1 совместимость: у плагина, созданного агентом, «made by an agent» важнее «its code changed».

## 9. Что не проверено

- Настоящий наблюдатель FSEvents против гонки «он раньше `follow_plugins`» для метки агента — проверено только удержанием `AgentWrites` в тестах без наблюдателя (сторож), по коду.
- Права TCC программ, которые запускает WebCyclone, — по памяти (как у проверки А).
- Чувствительная к регистру ФС для `documents.text` — ветка теста, не исполнялась (APFS без регистра).
- Окно и уведомления глазами в настоящем окне — нет (правила этапа).
- Полный расход 16 × 8 × 15 МиБ — не запускал (память машины владельца).
- Windows и Linux.

## 10. CI и слияние

| Прогон | Итог |
| --- | --- |
| C1, 1 | `agent_changes::ag6_ui1_a_repository…` — мой новый порядок `git.path` (тест поправлен); `ar4_ag4_commits_and_statuses…` — нестабильный из backlog |
| C1, 2 | `plugin_sandbox_c::pl16_rel1_a_chain…` — из backlog, отдельно 12 из 12 |
| C1, 3 | `ar4_ag4_commits…` и `diff::ar4_show_diff_does_not_wait_for_git` («git works for 20 s», загрузка 25–30) |
| C1, 4 | `review_a::ag4_ag5…undo…` — «app was released…» (ожидание поправлено, 5 из 5) |
| C1, 5 | формат |
| C1, 6 | **все шаги, 3017 тестов** → `26e7b1f` |
| C3, 1–4 | тест шага 5 с прежним допущением `git.path` (поправлен); блок GUIDE без `program` (поправлен); `storage::…refused_write…` — `Operation not permitted` агента защиты; `activation::pl3_ar4…` — из backlog |
| C3, 5 | **все шаги, 3021 тест** → `c62ba58` |
| C2, 1–3 | файл ответов переписывался без надобности (поправлено); приоритет текстов «made»/«changed» (поправлено); `activation::pl3_rel1_what_changes…` под нагрузкой, отдельно 8 из 8 |
| C2, 4 | **все шаги, 3023 теста** → `ff49c1a` |
| Слияние `main` | конфликты: `running.rs`, `lazy.rs` (часы обработчика `0104` + область агента), `server.rs` (`trusted` + бюджет), `act.rs`, тексты `plugins.reload` и `closed.md`, версия API (0.7.0), тесты в конце файлов; генерируемое и модуль-движок — скриптами. Крейты 1066 из 1066, приложение 1355 из 1355 до `ci.sh` |
| Слияние, `ci.sh` | формат (поправлен), затем **все шаги, 3074 теста, 16 пропущено** → `79af689` |
| Отчёт (этот коммит), `ci.sh` | **все шаги, 3074 теста, 16 пропущено** |

`cargo deny --locked check` — шаг `ci.sh` (advisories, bans, licenses, sources ok в каждом зелёном прогоне). Новых зависимостей в дереве нет (`sha2` уже был).

Процессы после работы: `ps` по пути рабочей копии и scratchpad — моих нет (пример `control` завершался сценарием; после замеров `pgrep` пуст).

## 11. Что нужно следующим шагам

- Новый метод действия — строка в сторож `review_a_fixes::ag5_every_method_that_acts_makes_code_run_as_the_agent`; новый переход в другой поток там, где может начаться код плагина, — нести `is_for_agent()` (`ForAgent`, `Job::now`).
- Новая текстовая настройка ядра или встроенного плагина — `program` или строка `NOT_PROGRAMS` с причиной.
- После слияния ветки с WIT других станций — `update-plugin-api.sh` и `build-plugin-engine.sh`.

## 12. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| 1. Оставить C3: настройки программ (`git.path`, `terminal.shell-path`, `terminal.shell-arguments`, `lsp.node`, любые с `program`) — только человеку | Оставить |
| 2. Оставить C2: код плагина, изменённый агентом, теряет `clipboard` и `secrets` до ответа человека | Оставить |
| 3. Откат человеком отката агента не снимает выданного (снимает Redo) | Принять как границу; иначе — вид откатываемого изменения в ответе репозитория |
| 4. Бюджет ответов: 64 МиБ на процесс, 32 МиБ на подключение (два `documents.text` наибольшего размера) | Принять; поднять, если агенты будут упираться в `control.too-many` |
