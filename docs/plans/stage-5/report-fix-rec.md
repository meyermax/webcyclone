# Этап 5, шаг 10: исправления проверки А — запись и воспроизведение

Дата: 2026-12-07. Ветка `s5-fix-rec`, начата на `181a996` (`main` с проверкой А). Требования: AG-9, AG-10, AG-11, REL-1, AR-4, QA-2. Решения — `docs/decisions/0101-review-a-fixes-recording.md`. Находки — `docs/plans/stage-5/review-a.md`, раздел 3: Н5, Н6, Н7, О3, О4. Машина: macOS 26.2, Rust 1.100.0; рядом работали станции «Исправления А: API», «Проверка Б» и другие (средняя загрузка 4–34).

## 1. Правки контракта, ядра и общих файлов

| Что | Правка |
| --- | --- |
| Контракт (WIT), модуль-движок, ядро (`core`) | Нет. `build-plugin-engine.sh` не нужен |
| **Область станции «Исправления А: API»** | `crates/control_api/src/methods/recording.rs` — только текст метода `recording.start` (порядок кода, секреты и буфер любого плагина, настоящие пути, выход WebCyclone); форма методов та же, `API_VERSION` тот же, `methods.stamp` не менялся; `docs/agent/methods.md` — скриптом `sh scripts/update-plugin-api.sh` |
| `crates/app/Cargo.toml` | +5 строк: `[target.'cfg(unix)'.dependencies] signal-hook = "0.4.6"` с комментарием |
| `Cargo.lock` | +1 строка: ребро `webcyclone-app` → `signal-hook` (крейт 0.4.6 уже был в дереве через `alacritty_terminal`) |
| `crates/app/src/application.rs` | +2 строки: `terminate::listen()` в `gpui_application()` |
| `docs/backlog.md` | −2 строки о нестабильном `ag11_qa2_no_console_replays_without_a_difference` (причина закрыта, раздел 4), +3 строки в конце (набранное в окно другого плагина; `ag9_qa2_no_console_a_minute_is_recorded`; два теста `config_repository`, раздел 10) |
| `crates/app/tests/application/main.rs` | +2 строки (`mod quit_recording`) |
| Тесты проверки А | Снят `#[ignore]` с четырёх тестов моих находок; их утверждения не менялись. Тесты Н1–Н4, О1, О2, О6 (станция API) не тронуты |

Продукт: `plugin_host` — `instance.rs` (ворота `starting`, место входа), `recording/mod.rs`, `marks.rs`, `places.rs`, `file.rs`, новый `recording/seen.rs`, `permissions/files.rs` (`known_in_project`, `found`), `lifecycle/project.rs` (`end_recordings`); приложение — `projects.rs` (выход ждёт записи), новый `terminate.rs` (SIGTERM). Справочник — `crates/plugin_api/GUIDE.md` (раздел записи), рецепт `docs/agent/recipes/record-and-test.md`.

## 2. Вывод

Все пять находок закрыты классом, а не одним случаем; формат записи `webcyclone-recording/1` не менялся (ни одного нового поля).

- **Н7.** Причина подтверждена по исходнику wasmtime 51.0.1: задача экспорта уходит в очередь wasmtime при первом опросе будущего вызова и не отменяется, когда будущее брошено; ворота `starting` открывались, и такая задача потом спрашивала `started` вместо следующего вызова. Теперь вход ставится в запись, когда код вызова начался (первый `interrupted` с ответом «можно»), ворота держатся, пока задача, отданная wasmtime, не спросит `started`, а вызов, чей код не исполнялся, в запись не попадает. Тест находки — 20 из 20; `ag11_qa2_no_console_replays_without_a_difference` под нагрузкой — **66 из 66** (раздел 4).
- **Н5.** `outside` решается по настоящему пути, который нашла проверка файлов (память, без диска); неизвестный путь — вне проекта.
- **Н6.** Пока идёт хоть одна запись, секреты и буфер обмена из вызовов любого стороннего плагина собираются в памяти и удерживаются во всех записях.
- **О3.** Метка — то, что поставила запись; короткие значения — от 2 знаков отдельным словом, 1 знак — весь текст.
- **О4.** Выход (Quit, система, конец stdin примера, SIGTERM) кончает записи и ждёт их файлов до 30 с; файл пишется целиком или не появляется. Настоящий процесс: 5 из 5 по каждому пути, выход 0,02–0,14 с.

## 3. Находки

| Находка | Причина | Что сделано | Тест находки (без `ignore`) | Свои тесты класса | Возврат ошибки |
| --- | --- | --- | --- | --- | --- |
| **Н7** | Вход ставился, когда `serve` брал запрос; `Deadlines::end` открывал ворота брошенного вызова, чья задача уже стояла в wasmtime | Вход — при первом `interrupted(call)` = «можно» (`Deadlines::unplaced`); `Deadlines::stage` + ворота держатся для брошенного после первого опроса; ответ до начала кода — `OpenedCall::early`, вход без кода не ставится | `recording replay::review_a::ag9_ag11_review_a_a_recording_made_while_events_are_ended_replays_without_a_difference` — проходит, 20 из 20 | `instance::tests::ag9_ag11_a_call_given_up_after_its_task_went_to_wasmtime_keeps_the_gate_until_it_starts`; `fixes_a::ag9_ag11_a_command_the_host_refuses_before_its_code_runs_is_not_recorded` (`call.too-many`, воспроизведение проходит) | Вход при взятии запроса → тест находки: «73 calls, 4 of them ended by the core before an answer: extra-call … calls[3] document-handler.event: the plugin calls settings.get». Ворота открываются брошенному → модульный тест: «its task asks `started` yet, left: None». Ответ до кода в конец записи → `ag9_ag11_a_command_the_host_refuses…` падает (`call.too-many` в записи) |
| **Н5** | `Places::is_outside` смотрел на имя пути, которое назвал плагин | `ProjectFiles::known_in_project`: настоящий путь открытого документа или найденный проверкой (`found`, до 1024 имён); неизвестный — вне проекта; аргументы `documents.apply` решаются после проверки | `recording review_a::ag10_review_a_a_file_outside_read_through_a_link_in_the_project_is_kept_out` — проходит | `fixes_a::ag10_a_file_outside_through_a_link_to_a_directory_is_kept_out` (ссылка-каталог; файл проекта — целиком), `…a_link_that_came_after_the_recording_started_is_outside`, `…every_function_of_the_class_outside_keeps_out_a_document_through_a_link` (`documents.text`, события документа, `documents.apply`, `resolve-code-action`) | По имени → все четыре: «"private note" is in the recording». Аргументы сразу → `replay::nothing::ag11_sec1_…` (правка файла проекта удержана как чужая) |
| **Н6** | Удержание знало лишь значения, прочитанные самим записываемым плагином | `recording::seen`: пока в процессе идёт запись, значения классов `withheld secret|clipboard` из вызовов любого стороннего плагина — в памяти (до 256 КиБ значение, 8 МиБ всего); каждая запись по концу удерживает и их; последняя запись кончилась — всё забыто | `application review_a::ag10_review_a_the_clipboard_given_by_another_plugin_is_not_recorded` — проходит | `fixes_a::ag10_a_secret_and_the_clipboard_another_plugin_got_are_kept_out` (секрет и буфер другого плагина через текст документа), `seen::tests::ag10_ar4_values_are_noted_only_while_a_recording_runs` | Мост не собирает → «"a-token-of-the-giver-0123456789" is in the recording». Не забывать → модульный: «forgotten» |
| **О3** | `is_mark` по виду строки `⟨…⟩` | `Marks::made` — множество меток записи; метка внутри текста не трогается; короткие значения — раздел 7 | `recording review_a::ag10_review_a_a_secret_in_a_text_that_looks_like_a_mark_is_kept_out` — проходит | `marks::tests::ag10_a_mark_is_what_the_recording_put`, `…ag10_short_values_are_replaced_where_they_can_be_told_apart`, `fixes_a::ag10_a_clipboard_like_a_mark_and_short_secrets_are_kept_out` | Метка по виду → «the secret is in the recording: [("bracketed", "⟨s3cr3t-token-of-review-a-0123456789⟩")]». Без правила слова → «left: "PIN 123."». Без правила целого текста → «left: "7"» |
| **О4** | Выход не кончал записи; поток писал файл, процесс кончался раньше | `ProjectPlugins::end_recordings` + `recording::Writing::wait` в `on_app_quit` (до `finishing::LIMIT`); файл через скрытый `.writing` и жёсткую ссылку; SIGTERM → `cx.quit()` (`terminate.rs`, `signal-hook`), через 32 с или по второму — конец сигналом | Теста в проверке не было; новый — `application quit_recording::ag9_rel1_a_recording_that_runs_when_the_application_quits_is_kept` (Quit человека → `cx.shutdown()`, как тесты выхода этапов 3–4) | `fixes_a::ag9_rel1_recordings_that_end_at_once_are_written_and_waited_for`, `file::tests::ag9_rel1_a_recording_is_whole_or_not_there`; настоящий процесс примера `control` — сценарий `docs/plans/stage-5/evidence/quit-recording.py` | Без конца записей и без ожидания → тест приложения падает на «kept by the time the process ends» (оба прогона). Настоящий процесс: без конца записей — `folder [] NOT KEPT` на обоих путях (выход 0,01 с); без слушателя SIGTERM — `exit -15`, `NOT KEPT` |

Возврат ошибки делался копией файла → правка → прогон → восстановление копией с новым временем изменения (скрипт в scratchpad станции, в репозиторий не входит). Тринадцать мутаций `plugin_host`, все пойманы (M7 — после добавления модульного теста ворот: тест находки её не ловит, см. раздел 7), две мутации приложения и две на настоящем процессе.

## 4. Н7: числа

| Что | Итог |
| --- | --- |
| Тест находки, `--stress-count 20` | 20 из 20 (загрузка 5–7) |
| Без правки (до исправления, первый запуск) | Падал: «41 calls, 8 of them ended by the core before an answer: extra-call … calls[3]…, other-answer calls[17] (`call.timeout` записан, `ok` при воспроизведении)» |
| `replay::examples::ag11_qa2_no_console_replays_without_a_difference` под нагрузкой раздела 7 проверки: 3 цикла всего бинарника `recording` × 12 итераций и 2 цикла этого теста × 15, одновременно | **66 из 66** (36 в циклах бинарника, 30 в одиночных), средняя загрузка 4,5–31 за 24 мин; 3 × 12 × 59 тестов бинарника — ни одного падения |
| Проверка А при той же схеме до исправления | 3 из 12 падений в циклах бинарника, 1 из 40 в одиночных |
| `examples::ag9_qa2_no_console_a_minute_is_recorded` (строка `docs/backlog.md` станции «Чтение») | 36 из 36 в тех же циклах — строку оставил, дописал наблюдение в конец backlog |

По этим числам строки `docs/backlog.md` о нестабильности `ag11_qa2_no_console_replays_without_a_difference` (от станций «Обзор и рецепты» и шага 9, часть А) убраны. `ROUND` в `replay/examples.rs` оставлен.

## 5. Требование или пункт задания → чем проверено

`REC` — `cargo nextest run -p webcyclone-plugin-host --test recording`, `LIB` — `… --lib`, `APP` — `cargo nextest run -p webcyclone-app --test application`.

| Пункт | Чем проверено | Итог |
| --- | --- | --- |
| 1. Н7: тест находки | `REC -E 'test(ag9_ag11_review_a_a_recording_made_while_events)' --stress-count 20` | 20 из 20 |
| 1. Н7: пример под нагрузкой | Раздел 4 | 66 из 66 |
| 1. Н7: формат | Полей не добавлено; записи прежних тестов (`untrusted`, `answers` — рукописные) читаются; `ag11_rel1_review_a_recordings_written_by_hand_run_no_service` проходит | Держит |
| 2. Н5 и класс | Раздел 3 | Проходит |
| 3. Н6 и класс; без расхода в покое | Раздел 3; без записи — одна загрузка атомарного числа в мосте (`seen::recording`), ни потоков, ни таймеров (по коду); модульный тест `seen::tests::ag10_ar4_values_are_noted_only_while_a_recording_runs`: значение до записи не собрано, после конца последней записи всё забыто | Проходит |
| 4. О3, короткие значения | Раздел 3, раздел 7 | Проходит |
| 5. О4: настоящий путь выхода | `APP quit_recording::…`: запись есть, 4 входа, читается, скрытых файлов нет, выход < 30 с | Проходит |
| 5. О4: настоящий процесс | `python3 docs/plans/stage-5/evidence/quit-recording.py <scratch> 5`: пример `control` со своим `WEBCYCLONE_CONFIG_DIR`, `ctl recording.start`, три `commands.execute`, `recording.list` (4), конец stdin или SIGTERM | stdin 5 из 5, SIGTERM 5 из 5; выход 0,02–0,04 с и 0,02–0,14 с при загрузке до 34 |
| 6. Документация | `sh scripts/update-plugin-api.sh` (`methods.md`); `APP -E 'test(/^recipes::/)'`; `cargo nextest run -p webcyclone-control-api` — 83 из 83 | Проходит |
| «Держит» раздела 6 проверки | `ag11_rel1_review_a_recordings_written_by_hand_run_no_service` и весь `REC` | Проходит |
| Все тесты `plugin_host` | `cargo nextest run -p webcyclone-plugin-host` | 265 из 265 (3 пропущены — прежние `ignore`) |
| Затронутые тесты приложения | `APP -E 'test(/^(recording|replay|review_a|quit_recording|recipes|faces)::/)'` | 33 из 33 |
| QA-1 | `sh scripts/ci.sh` — раздел 10 | Раздел 10 |

## 6. Новые тесты продукта

| Тест | Что говорит без правки |
| --- | --- |
| `LIB instance::tests::ag9_ag11_a_call_given_up_after_its_task_went_to_wasmtime_keeps_the_gate_until_it_starts` | «its task asks `started` yet; left: None» |
| `LIB recording::marks::tests::ag10_a_mark_is_what_the_recording_put` | Без множества меток: «left: {"bracketed": "⟨s3cr3t-token⟩", …}» |
| `LIB recording::marks::tests::ag10_short_values_are_replaced_where_they_can_be_told_apart` | «left: "PIN 123."» / «left: "7"» |
| `LIB recording::file::tests::ag9_rel1_a_recording_is_whole_or_not_there` | Без уборки оборванных записей: «left: [".greet-1-00000000.writing", ".other-2-00000000.writing", "greet.json"]» |
| `LIB recording::seen::tests::ag10_ar4_values_are_noted_only_while_a_recording_runs` | «forgotten» |
| `REC fixes_a::ag10_a_file_outside_through_a_link_to_a_directory_is_kept_out`, `…a_link_that_came_after…`, `…every_function_of_the_class_outside…` | «"private note" is in the recording» |
| `REC fixes_a::ag10_a_secret_and_the_clipboard_another_plugin_got_are_kept_out` | «"a-token-of-the-giver-0123456789" is in the recording» |
| `REC fixes_a::ag10_a_clipboard_like_a_mark_and_short_secrets_are_kept_out` | «left: "PIN 123."», «left: "7"» |
| `REC fixes_a::ag9_ag11_a_command_the_host_refuses_before_its_code_runs_is_not_recorded` | `call.too-many` в тексте записи |
| `REC fixes_a::ag9_rel1_recordings_that_end_at_once_are_written_and_waited_for` | `Writing::wait` не ждёт: «left: 1» (не дописанных); `end_recordings` ничего не отдаёт: «left: 0» (их число) |
| `APP quit_recording::ag9_rel1_a_recording_that_runs_when_the_application_quits_is_kept` | «the recording of a plugin that ran when the application quit is kept by the time the process ends» (без конца записей и без ожидания) |

## 7. Что стало границей

- Порядок входов — порядок начала кода; микрозадачи QuickJS внутри чужого вызова приписаны тому вызову (как в `0095`). Порядок, в котором wasmtime запускает ждущие задачи, тест с плагином не задаёт: правило ворот проверено модульным тестом.
- `outside`: открытый документ — по настоящему пути, найденному, когда он открылся (как у проверки разрешений); неизвестный путь удерживается — сравнимость теряется, содержимое нет.
- Н6: значение, полученное до начала записи; изменённое плагином; вытесненное сверх 8 МиБ; набранное человеком в окно другого плагина (`typed`, строка в backlog).
- Короткие значения: 2–3 знака внутри слова (`v123x`), 1 знак не целым текстом, число JSON.
- О4: ожидание файлов при выходе держит главный поток до 30 с в худшем случае (диск не пишет); `SIGKILL` и падение запись не сохраняют.

## 8. Что не проверено

- Выход по системе (Dock, конец сеанса) настоящим процессом — нужен выход по AppleEvent; путь тот же (`on_app_quit`), проверен тестом приложения и концом stdin.
- Ожидание при выходе, когда диск не пишет 30 с, — не моделировал.
- Порядок, при котором брошенная задача wasmtime запускается раньше задачи следующего вызова, на настоящем плагине (при проверке А задачи шли в обратном порядке) — по коду и модульному тесту ворот.
- `language-handler.format` в записи: сторонний поставщик не может иметь `formatting` (`contribution.trust`), проверен `resolve-code-action` того же класса.
- Секреты в тестах приложения (связка ключей системы) — секрет другого плагина проверен в `plugin_host` с секретами в памяти.

## 9. Зависимости и `cargo deny`

Новый крейт не добавлен: `signal-hook` 0.4.6 (Apache-2.0 OR MIT) уже был в `Cargo.lock` через `alacritty_terminal`; теперь он и прямая зависимость `webcyclone-app` на `cfg(unix)`. `unsafe` в нашем коде нет. `cargo deny --locked check` — шаг `ci.sh`, раздел 10.

## 10. CI

| Прогон | Итог |
| --- | --- |
| 1 (до коммита) | Шаг tests остановился на 1655 из 3007: `config-repository tests::find::ag6_no_git_is_a_refusal_with_advice` и `…rel1_a_git_that_hangs_is_ended_at_its_limit` — `changes.git-timeout: git --version: git did not end in 10s` при загрузке ~20. Крейт не менялся и от моих не зависит (`cargo tree`); отдельно `--stress-count 3` — 1 из 3: первый запуск только что записанного скрипта ждёт агентов защиты. Строка в конце backlog. `agent_changes::ar4_ag4_…_the_process_rests` здесь прошёл (32 с) |
| 2, 3 | Шаг tests: `application agent_changes::ar4_ag4_commits_and_statuses_wake_no_watcher_and_the_process_rests` («the condition did not become true» — наблюдатель FSEvents не увидел правку в срок `eventually`) — нестабильный из backlog (станция «Чтение»: «2 из 3 прогонов `ci.sh`»); отдельно `--stress-count 3` — 3 из 3 |
| 4 | **Все шаги прошли**: 3007 тестов, 23 пропущено (тесты находок других станций, замеры); `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok; модули преобразователя, движка, грамматик — из своих исходников; сборка и clippy без каждого встроенного плагина и без всех (AR-1). Коммит `7c2cdd6` |
| `git merge main` | `fc35d5c` (проверка Б) — без конфликтов; сценарий выхода на новом примере `control`: stdin 3 из 3, SIGTERM 3 из 3 |
| 5 (после слияния) | Шаг tests: `application diff::ar4_show_diff_does_not_wait_for_git` («git works for 20 s; the window Git reads None») — нестабильный из backlog (2026-12-01); отдельно `--stress-count 3` — 3 из 3 |
| 6 (после слияния) | **Все шаги прошли**: 3008 тестов, 31 пропущен (тесты находок проверок А и Б других станций, замеры); `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok; модули из своих исходников; AR-1 — сборки и clippy без каждого встроенного плагина и без всех. Загрузка во время прогона 13–25 |

Отчёт дописан после прогона 6: тесты его не читают. Процессов станции после работы нет (`pgrep` по пути `s5-fix-rec/target`).

## 11. Что нужно следующим шагам

- Станция «Исправления А: API»: текст `recording.start` в `crates/control_api/src/methods/recording.rs` поменян этой станцией (раздел 1) — при слиянии сохранить обе правки.
- Приёмка: рецепт `record-and-test` говорит о выходе и о порядке кода; запись агента, оставшаяся после выхода, — «найденное на диске» (`0098`, раздел 9).

## 12. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| 1. SIGTERM теперь не убивает WebCyclone сразу, а выходит, как при выходе по системе (данные плагинов, сессия, записи, концы программ), не дольше 32 с; второй SIGTERM — сразу. Так и оставить? | Да: сохраняется то, что раньше терялось, а второй сигнал оставляет быстрый выход |
| 2. Короткие удержанные значения: 2–3 знака — отдельным словом, 1 знак — только целым текстом (`0101`, раздел 4) | Принять: строже — запись превращается в метки и не сравнивается |
| 3. Общий список удержанного (Н6) собирает только секреты и буфер обмена, не набранное в окно другого плагина | Оставить, строка в backlog; собирать `typed`, если владелец сочтёт это вводом, который надо удерживать везде |
