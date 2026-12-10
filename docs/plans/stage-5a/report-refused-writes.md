# Отчёт станции «Повтор отказанной записи» (шаг 5а, дополнение 2026-12-10)

Ветка `s5a-refused-writes`. Запись решения — `docs/decisions/0114-refused-writes-are-tried-again.md`. Требования: REL-1, REL-2, SEC-2, AR-4, UI-9, QA-2, QA-4.

## 0. Правки контракта, ядра и общих файлов

- **Контракт плагинов (WIT)** — не менялся. Скрипты WIT не запускались ради WIT; `sh scripts/update-plugin-api.sh` запускался только ради `docs/agent/errors.md` (тексты `fix` кодов в `crates/control_api/src/codes.rs`).
- **Ядро** (`crates/core`): новый модуль `writes/again.rs` (повтор), шов `writes` расширен (`create_dir_all`, `hard_link`, `exchange`, публичные `create`/`create_new`/`open`/`rename`/`rename_no_replace`; в тестах — `refuse_times`, `refuse_for`), `writes::failed` откладывает отказ внутри попытки, `refused_fix`/`refused_once_fix`; писатели ядра: `trust.rs` (`TrustedProjects::add` теперь возвращает будущее), `permissions/{grants,agents}.rs` (`change` возвращает `Written`, перемена — `Arc<dyn Fn>`), `storage.rs`, `settings/{mod,file}.rs` (операции настроек асинхронные), `keymap/store.rs`, `documents/disk.rs` (`write_unless` — одна попытка через ядро, новое `write_again`), `paths.rs`, `testing/runtimes.rs` (`ManualRuntime::timers`).
- **Встроенный плагин `agent`**: запуск сессии — фоновая задача `agent.starting` (раздел 8 записи `0114`).
- **Общие файлы**: `crates/ui/locales/en.toml` (только раздел `[write_refusal]`), `crates/app/locales/en.toml` (только `unwritten.fix_refused`), `crates/app/tests/policy/main.rs` (строка `mod writes;`), `docs/backlog.md` (строки в конце). `crates/ui/src/messages.rs` и `write_refusal.rs` не правились; `crates/app/src/application.rs`, `architecture.rs`, `Cargo.toml`, `Cargo.lock`, `ci.sh`, `deny.toml` — тоже.
- Новых зависимостей нет.

## 1. Что сделано

1. **Повтор** в одном месте ядра: `webcyclone_core::writes::write` (асинхронный конец `Written`, `then` для писателя без задачи) и `write_once` (одна попытка для того, кто ждёт на своём потоке). Очередь на файл, по одной попытке файла, порядок прихода; `Kind::Whole` заменяет ждущие, `Kind::Change` встаёт за ними; счёт попыток и времени — на файл; `Patience::Once` там, где решают сразу; `Stop` — документ останавливает свою ждущую запись при новом сохранении.
2. **Класс мест записи** — таблица раздела 3; сторож `crates/app/tests/policy/writes.rs`.
3. **Тексты** при `Failure::RefusedToProcess` — во всех местах (раздел 5).
4. **Наблюдаемое состояние**: `writes::waiting() -> Vec<Waiting { file, place, tries }>` и `writes::subscribe_waiting() -> Updates<()>` (как у других хранилищ ядра, без опроса). В строку состояния ничего не добавлено.
5. **Выход**: `writes::finish()` в начале `on_app_quit`; вопрос перед выходом и закрытием сохраняет с `Once`.

## 2. Числа и почему

Первая пауза 5 с, удваивается до 30 с, предел — 180 с от первой попытки файла и 8 попыток (первая тоже). Попытки: 0, 5, 15, 35, 65, 95, 125, 155 с при мгновенном отказе (проверено тестом `rel1_the_tries_end_at_the_limits_and_only_then_the_process_is_refused`: `[0, 5, 15, 35, 65, 95, 125]` и конец в 155 с); при вызовах, висящих по 10 с, — шесть попыток, конец в 155 с (по расчёту, не проверено: зависание вызова в тестах не моделируется). Почему: шторм — минута-две, после его конца запись ждёт ≤ 30 с (+10 с повисшего вызова); во время шторма — не больше 8 созданий и переносов на файл за 3 минуты против тысяч событий агента защиты; одиночный таймаут вне шторма проходит через 5 с.

## 3. Места записи: кто, чем, при отказе было → стало

Повтор «стало»: **А** — `Patience::Again` (до пределов), **О** — одна попытка (`Once`/`write_once`), **—** — мимо ядра с причиной (сторож называет).

| Место записи | Кто и чем пишет | При отказе было | Стало | Тест | Возврат ошибки |
| --- | --- | --- | --- | --- | --- |
| `trusted-projects.toml` (+`.lock`) | `core::trust::TrustedProjects::add`: замок, чтение, добавление, `write_whole`; задача проекта `app::trust::trust_now` | Карточка `trust.unwritable-file` сразу, «quit … start it again»; доверие до выхода | **А**, `Change`: замок и чтение повторяются целиком; карточка — одна, когда попытки кончились, новый текст; доверие в памяти сразу | `refused::rel1_sec2_a_trust_refused_for_a_moment_is_written_again_without_a_word`, `…_past_the_limits_is_one_card_and_holds_this_run`, `rel1_ar4_quitting_while_a_write_waits_does_not_wait_for_its_pause` | М1, М8 |
| `plugin-permissions.toml` | `core::permissions::GrantsFile::change` из `Answers::write` (plugin_host); ответ человека, выключение, «спросить снова», снятие буфера | Ошибка вызывающему (карточка `command_failed`), ответ до выхода | **А**, `Change`, целиком под замком с чтением (`0108`: чужие строки остаются); вызов возвращается сразу, конец — `Answers::tell_unwritten` → карточка в проекте впереди | `permissions::pl15_rel1_an_answer_refused_for_a_moment_is_written_again_whole`, `…_past_the_limits_is_one_card_and_holds_this_run` | М9 |
| `plugins-of-agents.toml` | `AgentMarksFile::change` из `Answers::mark` | Как ответы | **А**, `Change`, как ответы | по коду, общий путь с ответами | — |
| `session.toml` (+`session.lock`) | `app::session::save` → `session::file::write` → `write_whole` (фон); замок — `file::own` | Повтор писателем 2 с → минута; карточка по причине, при отказе — карточка окна | **А**, `Whole`, счёт на файл (карточка окна — не позже 155 с от первого отказа, хоть набор пишется каждую минуту); после конца — темп `0047` по одной попытке; выход — `Once`. Замок — одна попытка через шов (без замка — как до замка, `0044`) | restore: `refused::rel1_rel3_a_set_refused_for_a_moment_is_written_by_the_next_try`, `rel3_rel1_a_refused_set_is_tried_less_often…` (числа обновлены), core `rel1_a_newer_write_goes_on_with_the_tries_of_the_file` | М6, М13 |
| `recent-projects.toml` (+`.lock`) | `app::recent::remember` → `RecentFile::add`: замок теперь через `lock_for_writing` ядра | Карточка по причине; без повтора | **А**, `Change` | `refused::ui8_rel1_recent_projects…` (обновлён) | — |
| Документ человека | `editor::Document::save_with` → `core::documents::disk::write_again`; `still` — перед каждой заменой | Полоса «Not saved» и автоповтор 10 с → минута | **А**, `Whole`; новое сохранение останавливает ждущее (`Stop`) и пробует сразу; полоса — когда попытки кончились, дальше автоповтор `0047` по одной попытке; вопрос закрытия/выхода — `Once` | `refused::rel1_ed5_ar4_a_refused_save_is_done_again_and_never_lands_over_a_newer_one`; editor `documents refused::*` (обновлены, шаг через попытки) | М7 |
| Файлы, которые правят плагин и агент (`documents.apply`, откат правок агента) | `core::documents::service` и `editor::tabs` → `disk::write_if` | Ошибка вызова, всё или ничего | **О**: вызов решает сам (предел вызова плагина короче повтора); ошибка с новым текстом | editor `documents refused::pl7_rel1_…` | — |
| Сохранение документов по просьбе плагина или агента (`documents.save`; git перед переключением ветки) | `editor::tabs::save_for` → `language::save(…, Patience::Once)` | Ошибка вызова | **О**: вызывающий решает сразу (git не переключает ветку и говорит, какой документ не сохранён) | `branches::git4_a_document_that_is_not_saved_stops_the_checkout` (упал в `ci.sh` при повторе — см. раздел 6) | — |
| Хранилища плагинов (`plugin-data/…`) | `core::storage::Store::write` → `write_merged` (замок, чтение, слияние) | Изменения ждут следующей записи; карточка по причине (без проверки «процессу отказано») | **А**, `Change`; пока ждёт — хранилище не пишет другое, изменения в памяти; конец — задача исполнителя; карточка не дублирует карточку окна | `storage::tests::pl13_rel1_a_write_the_system_refused_is_done_again` | М12 |
| `settings.toml` (пользователя и проекта) | `core::settings` операция (чтение, правка ключа, запись) | Строка окна настроек «Not written, the value stays as it was» | **О**: значение возвращается прежним сразу; новый текст «change the setting again in a minute» | `settings_window::ui6_rel1_…` (текст обновлён), core `rel1_a_refused_setting_says_first_who_refused_and_to_try_in_a_minute` | М14 |
| `keymap.toml` | `core::keymap::store::write_edited` | Ошибка вызова | **О**, текст по причине | по коду | — |
| Новый файл настроек/раскладки из окна настроек | `ui::settings_window::make_file` (раньше мимо ядра) | Карточка | **О** через шов | по коду | — |
| Перенос данных старой сборки | `core::paths::move_old_data` | Сообщение, следующий запуск переносит | **О** (`write_once`), текст «moves by itself at the next start» | core `paths::tests::rel1_a_refused_move_is_a_message_and_the_files_stay` (обновлён) | — |
| Папка сессии агента | `control_api::claude_session::write` (раньше мимо шва) | Карточка `agent.session-not-written` сразу | **А**, `Whole`, вся папка; команда запускает фоновую задачу, вкладка — когда записалась; карточка — когда попытки кончились | `agent::ag12_rel1_a_folder_refused_for_a_moment…`, `…_past_the_limits_is_one_card_with_the_new_words`; прежние `ag12_*` проходят | М10 |
| Записи вызовов плагинов | `plugin_host::recording::file::write` (свой поток; раньше мимо шва) | Ошибка `recording.unwritable` | **А**, `Whole`, поток записи ждёт; при выходе — одна попытка (`finish` раньше) | по коду; прежние тесты записей проходят | — |
| Ключ записей `recording.key` | `recording::file::key` | Ключ процесса | **О** через шов | — | — |
| Каталог и сокет API управления | `control_api::socket`, `server` | `control.socket-unavailable`, API выключен | **—**: запуск API раз на запуск, состояния человека нет; выключить и включить `app.control-api` — запустить снова | сторож | — |
| Репозиторий настроек `configuration.git` | `config_repository` (очередь) и `git` — другой процесс | `changes.git-failed`, правка агента не принята | **—**: пишет `git`; агент повторяет правку (как запуск программ) | сторож | — |
| `plugins.create` (папка плагина) | `app::control::plugins::act` | Любая ошибка как «exists» (неточность, строка backlog) | **—** | сторож | — |
| Кэш байткода, замороженная копия, папка глобальных плагинов | `plugin_host::lifecycle::{bytecode,frozen,global}` | Кэш делается снова; заморозка — свой повтор 3×50 мс (`0046`) | **—** (строка backlog: перевести заморозку на ядро) | сторож | — |
| Загрузки (SEC-3) | `core::downloads` | Ошибка службы загрузок | **—**, как в `0047` | сторож | — |
| `--benchmark` | `app::benchmark` | — | **—** | сторож | — |
| Запуск программ (`tsc`, серверы) | `core::processes::child` | `processes.cannot-start` «the system does not let <program> run: Operation not permitted»; сервер языка не перезапускается сам, человек — `lsp.restart` (по коду, не проверено) | Не трогал (задание) | — | — |

Сторож: `crates/app/tests/policy/writes.rs` — вызовы `std`, которые пишут файлы, в коде продукта вне строк с `writes::` роняют тест; перечень `AROUND` с причинами; второй тест следит, чтобы перечень не устарел.

## 4. Как повтор соотносится с состоянием `0047`

Отказ внутри попытки не включает «процессу отказано»; включает конец попыток (или отказ `Once`). Снимает — первая прошедшая запись в том же месте. Карточки писателей, которые `0047` гасит при отказе процесса (документы, набор, недавние; теперь и хранилища), гасятся и сейчас; карточка доверия, ответов, папки агента — есть (одна на запись).

## 5. Что видит человек — точные тексты

- Повтор прошёл — ничего.
- Карточка окна (`ui/locales/en.toml`, `write_refusal.text_mac`): «A program that protects this Mac, or the system, did not answer in time or refused this running WebCyclone to write files, and WebCyclone tried again by itself. It happens for a minute or two while many files are opened at once, as when projects start. The changes that are not saved stay in the window. What to do: save again, or do again what was not written, in a minute. Only if it is refused again and again: copy the text that is not saved to another place (Copy Text in the bar of the document), then quit WebCyclone and start it again; if that does not help either, ask the administrators of this Mac to allow WebCyclone.»
- Общие слова ядра (`writes::refused_fix(soon, last)`): «a program that protects this computer, or the system, did not answer in time or refused this running WebCyclone, and WebCyclone tried again by itself: {soon}; only if it is refused again and again, {last}; if that does not help either, ask the administrators of this computer to allow WebCyclone». Для одной попытки (`refused_once_fix`) — без «and WebCyclone tried again by itself».
- Доверие: `{refused_fix("trust the project again in a minute", "quit WebCyclone, start it again and trust the project again")}; until then the project is trusted only until the application quits`.
- Ответы: `refused_fix("answer again in a minute", "quit WebCyclone, start it again and answer again")`; отметки агента — «repeat what the agent did».
- Документ (`Failure::fix`): «…tried again by itself: save again in a minute; only if it is refused again and again, copy the text that is not saved, quit WebCyclone and start it again; …».
- Папка агента (`agent.session-not-written`): «…tried again by itself: start the agent again in a minute; only if it is refused again and again, quit WebCyclone, start it again and start the agent again; …»; карточка плагина `agent`: «Claude Code did not start: {message}. {fix}».
- Хранилище: «…: the changes are written with the next one, or do again in a minute what the plugin keeps; …».
- Настройка (одна попытка): «a program that protects this computer, or the system, did not answer in time or refused this running WebCyclone: change the setting again in a minute; only if it is refused again and again, quit WebCyclone, start it again and change the setting again; …»; клавиша — «change the key again in a minute»; файл из окна настроек — «open the file again in a minute»; запись вызовов — «record again in a minute».
- Набор и недавние (`unwritten.fix_refused`): «…and WebCyclone tried again by itself: it writes the file again with the next change, nothing is needed now; only if it is refused again and again, quit WebCyclone and start it again; …».
- Перенос данных: «…did not answer in time or refused this running WebCyclone: the file moves by itself at the next start of WebCyclone; only if it stays there again and again, ask the administrators…».
- Агентам (`docs/agent/errors.md`, генератор): к `fix` кодов `settings.unwritable-file`, `documents.unwritable`, `permissions.unreadable`, `paths.data-not-moved`, `storage.unwritable`, `keymap.unwritable-file`, `agent.session-not-written`, `trust.unwritable-file` добавлено: при отказе программы защиты WebCyclone уже пробовал сам — повторить через минуту.

## 6. Чем проверено

| Требование | Где |
| --- | --- |
| REL-1 | повтор, пределы, состояние `0047`, тексты; все тесты ниже |
| REL-2 | документ: старый текст не поверх нового, отметка «изменён», конфликт с диском при повторе (`ed5_rel2_…`), прежние тесты ED-5 `documents writes::*` и `autosave::*` проходят |
| SEC-2 | доверие (в памяти сразу, в файле после повтора, после перезапуска), ответы о разрешениях с чужой строкой (`0108`) |
| AR-4 | попытки не на потоке ввода; печать, пока запись ждёт; в покое ни таймера, ни потока; выход не ждёт пауз |
| UI-9 | список недавних проектов кнопки проекта: запись повторяется (`Change`), до неё — список этого запуска |
| QA-2 | каждый новый тест с идентификатором требования и проверен возвратом ошибки (таблица мутаций) |
| QA-4 | тексты: интерфейс — `crates/{ui,app}/locales/en.toml`; ошибки ядра — данные ошибок (`refused_fix`); страницы агента — генератором |

| Требование или пункт | Чем проверено | Результат |
| --- | --- | --- |
| П.1 повтор той же операцией, паузы, пределы (REL-1) | `cargo nextest run -p webcyclone-core --features testing writes::` — `rel1_a_refused_write_is_done_again_the_same_way_and_passes` (вызовы `[partial, partial, file]`), `rel1_the_tries_end_at_the_limits_and_only_then_the_process_is_refused` (попытки в 0, 5, 15, 35, 65, 95, 125 с, конец в 155 с), `rel1_a_write_whose_tries_ended_says_what_the_system_said`, `rel1_a_write_tried_once_ends_at_its_refusal`, `rel1_other_failures_are_not_done_again`, `rel1_a_refusal_for_a_time_ends_by_the_clock_of_the_test` | 12 из 12 (`writes::again`), 16+ с прежними `writes::tests` |
| Порядок записей одного файла, замена ждущей, остановка | `rel1_a_newer_whole_write_takes_the_place_of_the_one_that_waits`, `rel1_changes_of_a_file_keep_their_order`, `rel1_a_stopped_write_is_not_tried_again`, `rel1_a_newer_write_goes_on_with_the_tries_of_the_file` | там же |
| Доверие (SEC-2): преходящий отказ, отказ дольше предела, перезапуск | `cargo nextest run -p webcyclone-app --test application refused::` | `refused::` 10 из 10 (4 новых, прежние перестроены: шаг часов через попытки) |
| Ответы о разрешениях (`0108`: чужая строка остаётся) | `… --test application permissions::pl15_rel1` | 2 из 2 |
| Набор открытых проектов (REL-3) | `… --test restore refused::` | 6 из 6 |
| Папка сессии агента, команда запускается после повтора | `… --test application agent::ag12` | 6 из 6 (2 новых, 4 прежних) |
| Сохранение документа (ED-5, REL-2): старый текст не поверх нового, отметка «изменён», конфликт | app `rel1_ed5_ar4_a_refused_save_is_done_again_and_never_lands_over_a_newer_one`; editor `documents refused::ed5_rel2_a_file_changed_while_a_refused_save_waits_is_not_written_over`; editor `documents` целиком | app — проходит; editor `documents` 63 из 63 |
| Хранилища плагинов | core `storage::tests::pl13_rel1_a_write_the_system_refused_is_done_again`; прежний `pl13_a_refused_write_keeps_the_old_file_and_the_changes` стал `pl13_a_failed_write_…` с ENOSPC (отказ процессу теперь повторяется) | проходит |
| AR-4: главный поток не ждёт | app-тест документа печатает, пока запись ждёт, без хода часов; core `ar4_with_the_real_clock_a_thread_waits_only_while_something_waits` (повтор на потоке ядра, поток кончается) | проходит |
| AR-4: в покое нет таймеров | `ManualRuntime::timers() == 0` после конца записи (`rel1_a_refused_write_is_done_again…`, `rel1_the_tries_end…`, `rel1_other_failures…`, `ar4_rel1_quitting…`), поток ядра кончается | проходит |
| Выход не виснет | core `ar4_rel1_quitting_tries_once_more_and_waits_for_no_pause`; app `rel1_ar4_quitting_while_a_write_waits_does_not_wait_for_its_pause` (одна попытка, без хода часов) | проходит |
| Сторож класса | `… --test policy writes` | 2 из 2 |
| Тексты (QA-4) | app `REFUSAL` слово в слово; settings `ui6_rel1_…`; core `rel1_a_refused_setting_says_first…`; `docs/agent/errors.md` генератором | проходит |
| `sh scripts/ci.sh` | после `git merge main` (пустое: `main` не сдвинулся) | «ci.sh: all steps passed», тестов 3157 из 3157 |

Полный прогон тестов рабочего пространства (`cargo nextest run --workspace --locked --no-fail-fast`, нагрузка машины 28–35 от соседних станций): 3157, прошли 3152, упали 5 — `config-repository tests::find::rel1_a_git_that_hangs_is_ended_at_its_limit`, `find::ag6_no_git_is_a_refusal_with_advice`, `search::sec2_the_git_of_git_path_runs_and_a_new_one_is_taken`, `search::ag4_ag5_a_git_path_an_agent_writes_runs_nothing_and_rolls_back` (по 10 с), `core processes::tests::sec1_pl12_a_program_of_a_third_party_plugin_is_found_in_the_path_of_the_user` (20 с): поиск `git` и программы в `PATH` пользователя через оболочку входа не успел. Код этих мест не менялся; отдельно все пять прошли (0,7–3,1 с). Строка в backlog.

Первый прогон `ci.sh` после работы упал на `branches::git4_a_document_that_is_not_saved_stops_the_checkout`: git сохраняет документы перед переключением ветки через `documents.save` и ждал повтора минуты. Исправлено: сохранение по просьбе плагина или агента — одна попытка (`Patience::Once`), тест проходит.

### Возврат ошибки (мутации)

Скрипт в scratchpad: подставить ошибку, запустить названный тест, восстановить файл из копии с новым временем изменения. Каждый тест падает с понятным сообщением:

| № | Возврат ошибки | Тест | Что сказал тест |
| --- | --- | --- | --- |
| М1 | отказ процессу не считается отказом (не ждёт) | `writes::again::rel1_a_refused_write_is_done_again_the_same_way_and_passes` | «it waits» |
| М2 | отказ внутри попытки включает состояние `0047` сразу | `rel1_the_tries_end_at_the_limits_and_only_then_the_process_is_refused` | «refused before the tries ended» |
| М3 | новая запись целого файла не заменяет ждущую | `rel1_a_newer_whole_write_takes_the_place_of_the_one_that_waits` | «ended» |
| М4 | изменение встаёт перед ждущими | `rel1_changes_of_a_file_keep_their_order` | `["b", "a"]` вместо `["a", "b"]` |
| М5 | `finish` ничего не делает | `ar4_rel1_quitting_tries_once_more_and_waits_for_no_pause` | «tried once more» |
| М6 | замена начинает предел заново | `rel1_a_newer_write_goes_on_with_the_tries_of_the_file` | «the tries never end» |
| М15 | задача повтора в покое ставит таймер | `rel1_a_refused_write_is_done_again…` | «AR-4: nothing waits, no timer» 1 ≠ 0 |
| М12 | хранилище — одна попытка | `storage::pl13_rel1_a_write_the_system_refused_is_done_again` | «never refused» |
| М14 | старый совет у настройки | `settings::file::rel1_a_refused_setting_says_first…` | разница текстов |
| М11 | `std::fs::write` в `app/src/recent.rs` | policy `writes::rel1_every_write_of_the_product_goes_through_the_core` | `crates/app/src/recent.rs:108: fs::write(` |
| М8 | доверие — одна попытка | app `refused::rel1_sec2_a_trust_refused_for_a_moment…` | «waits for its next try» `[]` |
| М9 | попытка ответа не читает файл заново | app `permissions::pl15_rel1_an_answer_refused_for_a_moment_is_written_again_whole` | «the answer, and the line of the other process» — строки `acme.other` нет |
| М7 | документ не начинает новую запись после остановки старой | app `refused::rel1_ed5_ar4_a_refused_save…` | «one write of the file waits: the newer one» `[]` |
| М10 | папка агента — одна попытка | app `agent::ag12_rel1_a_folder_refused_for_a_moment…` | «waits for the next try» (`[]`) |
| М13 | набор — одна попытка | restore `refused::rel1_rel3_a_set_refused_for_a_moment…` | `[]` вместо `[session.toml]` |
| М16 | карточка доверия после конца попыток не показывается | app `refused::rel1_sec2_a_trust_refused_past_the_limits…` | «one card, not one a try: []» |
| М17 | `still` не смотрит на диск перед повтором | editor `documents refused::ed5_rel2_a_file_changed_while_a_refused_save_waits…` | «not written over»: `let a1;` вместо `let theirs;` |

## 7. Что не проверено

- **Настоящий агент защиты в тестах недоступен**: отказ — шов `writes::refuse*`, вызов отказывается сразу; «вызов висит 10 с» не моделируется — расчёт шести попыток при таких вызовах не проверен.
- Установленное приложение под настоящим штормом не запускалось (запрет задания: не грузить машину владельца).
- Повтор с настоящими часами (поток ядра) проверен одним тестом ядра (`ar4_with_the_real_clock_a_thread_waits_only_while_something_waits`, 5 с), в приложении — нет: тесты приложения идут на часах GPUI-теста.
- Записи вызовов, отметки агентов, раскладка, файл из окна настроек — переведены, отдельных тестов отказа нет (общий путь с проверенными).
- Что при отказе запуска программы (`processes.cannot-start`, `lsp.restart`) — по коду, не проверено.

## 8. Вопросы владельцу

1. **Две карточки при отказе, который не проходит** (доверие, ответы, папка агента): карточка писателя и карточка окна `0047`. Рекомендация: оставить — карточка писателя говорит, что именно держится только до выхода; карточка окна — что процессу отказано и что делать.
2. **Настройки и клавиши — одна попытка**, не повтор: значение сразу возвращается прежним и окно настроек это говорит. Рекомендация: так и оставить; повтор в фоне поменял бы значение позже без слова.
3. **Заморозка плагина и репозиторий настроек** пишут мимо повтора ядра (своя попытка ×3 у заморозки, `git` — другой процесс). Рекомендация: строка backlog, перевести заморозку на `writes::write`; репозиторий — оставить, агент повторяет сам.
4. **Строки «запись ждёт» в строке состояния** — делает «Индикатор операций» по `writes::waiting()`. Рекомендация: показывать только после 10 с ожидания, чтобы преходящий отказ оставался незаметным.
