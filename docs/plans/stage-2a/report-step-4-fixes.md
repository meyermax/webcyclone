# Этап 2а, шаг 4: исправления по независимой проверке

Дата: 2026-11-29. Ветка `s2a-review` (станция «Исправления этапа 2а»), начата на `7aa1674` (`main` с файлом находок). Требования: REL-1, REL-3, UI-8, AR-4, SEC-2, QA-4. Решения — `docs/decisions/0044-fixes-of-the-review-of-stage-2a.md`. Находки — `docs/plans/stage-2a/review-findings.md` (номера ниже — оттуда). Значки наследования (7, 8, 11) не трогал — их делает станция «Проект в окне». Контракт (WIT) и `third_party/` не менялись; в ядре (`crates/core`) — запись файла пользователя целиком с `fsync`, блокировка файла и список доверенных под ней.

## Итог

| № | Находка | Что сделано | Тест (падает до исправления) | Настоящий бинарник |
| --- | --- | --- | --- | --- |
| 1 | Правка другого окна при открытом вопросе о выходе теряется | После ответа и после каждого круга записей изменённое собирается заново; «Save All» пишет всё изменённое на момент ответа, «Do Not Save» отбрасывает только перечисленное, о новом спрашивает (`crates/editor/src/tabs/leaving.rs`) | `ed5_ui8_save_all_writes_what_another_window_changed_while_the_question_was_open`, `ed5_ui8_do_not_save_asks_about_what_another_window_changed_since_the_question`, `ed5_ui8_with_autosave_a_change_of_another_window_is_written_before_quitting` | — |
| 9 | Cmd+Q, кнопка окна, Close Project при вопросе в другом окне молча пропадают | Открытый вопрос, который покрывает действие, выходит вперёд; более широкое действие заменяет узкий вопрос вопросом обо всём | `ui8_closing_while_the_question_before_quitting_is_open_brings_it_to_the_front`, `ui8_quitting_while_another_window_asks_before_closing_asks_about_everything`, `ed5_two_quits_in_a_row_and_a_quit_while_writing_quit_once_after_the_writes` | — |
| 2 | Ждущий проект без каталога собирается и затирает вкладки | Каталог проверяется в фоне до сборки; нет — окно «cannot be reached» с «Try Again», состояние остаётся; вкладки, которые «не достать» (корня нет, система отказала в чтении), остаются в наборе | `rel3_a_project_that_waits_whose_directory_is_away_keeps_how_it_was_left`, `rel3_a_tab_the_disk_refuses_to_read_stays_in_the_set` | Частично, ниже |
| 3 | Выход во время чтения вкладок пишет проект без вкладок | Пока вкладки открываются, в набор пишется состояние, из которого они открываются; так же Close Project и запись раз в 2 с | `rel3_quitting_while_the_tabs_are_read_again_keeps_them`; `rel3_closing_while_the_tabs_are_read_again_keeps_them` проверяет исход, гонку не воспроизводит (ниже) | — |
| 4 | Второй процесс открывает и пишет набор первого | Набор принадлежит процессу с блокировкой `session.lock`; второй открывает только названное и говорит почему | `ui8_rel3_a_second_webcyclone_neither_opens_nor_writes_the_set_of_the_first`, `ui8_one_process_keeps_the_set` | Да, ниже |
| 5 | Один каталог по двум настоящим путям — два проекта | Сравнение и по `dev`/`inode` | `ui8_one_directory_by_the_path_of_the_data_volume_is_one_project` | — |
| 16 | Каталог от системы во время чтения набора открывается вторым проектом | `open_found` проходит ту же проверку «уже открыт» | `ui8_a_directory_from_the_system_while_the_start_reads_the_set_opens_once` (30 итераций со случайным порядком задач) | — |
| 6 | Запуск без окна, пока чтение не кончится | Части чтения параллельно, предел `LOOK_LIMIT` = 1 с; непрочитанное — сообщением, проекты набора не теряются; `canonicalize` в главном потоке убран | `ar4_rel3_what_is_not_read_in_time_is_said_and_nothing_of_the_set_is_lost`, `ui8_a_set_kept_by_another_process_is_not_this_one_s` | Да, ниже |
| 10 | Приложение пишет набор, который не прочтёт | Один предел чтения и записи; забываются закрытые давно, затем вкладки с конца | `rel3_the_file_written_is_never_bigger_than_the_one_read` | — |
| 13 | Ошибка записи набора — только в stderr, без повтора | Сказать один раз, писать снова каждые 2 с | `rel3_a_set_that_cannot_be_written_is_said_once_and_written_again` | — |
| 14 | Нет `fsync` перед переименованием | `webcyclone_core::write_whole` для набора, недавних, доверенных | Потерю питания не проверить; временных файлов не остаётся (тесты) | — |
| 15 | Список доверенных без блокировки файла | Под `trusted-projects.lock` | `sec2_ui8_writers_of_two_processes_lose_no_trusted_project` | — |
| 12 | Сообщения восстановления — в коде | В ресурсах; новый тест QA-4 на тексты в коде ошибок | `qa4_the_errors_the_application_shows_are_texts_of_its_resources`, `qa4_texts_in_the_code_are_found_in_every_form_of_an_error` | — |

Непроверенное проверкой (п. 8 задания) — без порчи и потерь, закреплено тестами: проект внутри проекта (`ui8_ed5_a_file_of_a_project_inside_another_one_is_never_written_over_silently`), загрузка закрытого проекта (`ui8_a_download_of_a_project_that_closes_spoils_nothing_of_another_one`), Find Usages без объявления с настоящим сервером (`nav3_find_usages_without_the_declaration_keeps_every_usage_with_the_real_server`).

## Что менялось

| Файл | Что | Находки |
| --- | --- | --- |
| `crates/editor/src/tabs/leaving.rs` (новый; вопрос вынесен из `tabs.rs`) | Реестр уходов `Leaves`, повторный сбор изменённого после ответа и после записей, правило «покрывает — вперёд, шире — заменяет» | 1, 9 |
| `crates/editor/src/tabs/reopen.rs` | `reopen` отдаёт задачу и вкладки, которые «не достать» (`NotRead::Unreachable`) | 2, 3 |
| `crates/app/src/session.rs` | Чтение при запуске частями с пределом `LOOK_LIMIT` (`look`, `Looking`), `Restored::Waits`; `restoring` и `kept` в снимке; проверка каталога ждущего проекта (`show`); владелец набора; повтор записи и сообщение; сообщения — ресурсы | 2, 3, 4, 6, 12, 13, 16 |
| `crates/app/src/session/file.rs` | `Owner`, `own` (`session.lock`), предел записи = предел чтения, запись через `write_whole` | 4, 10, 14 |
| `crates/app/src/session/waiting.rs` | Состояние «cannot be reached» и кнопка «Try Again» (`WAITING_RETRY_ID`) | 2 |
| `crates/app/src/projects.rs` | `Directory` (путь и `dev`/`inode`), `with_directory`, `know`; строка — ресурс | 5, 16, 12 |
| `crates/app/src/application.rs` | Ветка `Restored::Waits`; тексты `project_error` — ресурсы | 6, 12 |
| `crates/app/src/recent.rs` | Запись через `write_whole` | 14 |
| `crates/core/src/paths.rs`, `lib.rs`, `trust.rs` | `write_whole`, `lock_for_writing`; список доверенных под блокировкой файла | 14, 15 |
| `crates/app/locales/en.toml` | Тексты `session.*`, `project.*`, `projects.waiting_not_opened` | 12 и новые сообщения |
| Тесты | `tests/restore/kept.rs`, `tests/restore/one_set.rs` (новые), `tests/application/projects.rs`, `tests/lsp/acceptance.rs`, `tests/policy/strings.rs`, модульные в `session.rs`, `session/file.rs`, `core/trust.rs` | — |
| `tests/restore/restore.rs` | `rel3_after_a_crash…`: «упавший» запуск теперь отпускается (`drop`) перед следующим — как настоящий сбой, который снимает блокировку набора. Ожидания не менялись | 4 |

## Проверка

| Что | Команда | Результат |
| --- | --- | --- |
| Новые и затронутые тесты, несколько `SEED` | `SEED=1, 7, 42, 1000 cargo nextest run -p webcyclone-app --test restore --test application -E 'binary(restore) \| test(/ed5_ui8_\|ui8_quitting_while_another\|ui8_closing_while_the_question\|ed5_two_quits\|download_of_a_project_that_closes\|inside_another_one\|^documents::ed5_\|ui8_close_project_asks\|ui8_quitting_asks_once/)'` | 60 из 60 при каждом `SEED` |
| Гонка находки 16 | `ui8_a_directory_from_the_system_while_the_start_reads_the_set_opens_once`, 30 итераций со своим порядком задач каждая | Проходит; без проверки в `open_found` падает на итерации с `seed = 4` (A открыт дважды) |
| Модульные | `cargo nextest run -p webcyclone-app --lib -E 'test(/never_bigger\|one_process_keeps\|ar4_rel3_what_is_not_read\|kept_by_another_process/)'`, `cargo nextest run -p webcyclone-core -E 'test(/sec2_ui8_writers/)'` | Прошли |
| Find Usages без объявления, настоящий `tsc --lsp` | `cargo nextest run -p webcyclone-app --test lsp -E 'test(/nav3_find_usages_without_the_declaration_keeps/)'` | Прошёл: x интерфейса — 4 использования (сокращённое свойство, деструктуризация, литерал, `p.x`), параметр x — 1 (сокращённое свойство), `pick` — 4 (два вызова, импорт, вызов в другом файле, сигнатур нет), `main` — 2 (импорт, вызов) |
| QA-4 | `cargo nextest run -p webcyclone-app --test policy -E 'test(/qa4/)'` | 6 из 6 |
| Все тесты и проверки | `sh scripts/ci.sh` | До слияния с `main`: все шаги прошли, 1493 теста прошли, 3 пропущены (как до шага). Не с первого раза: форматирование, clippy (`cloned_ref_to_slice_refs` в тестах) и новый тест Find Usages, который брал строки прошлого поиска, пока не пришёл ответ нового (под нагрузкой); теперь он ждёт заголовок своего поиска и при сбое говорит, что видел — 10 прогонов подряд и полный прогон тестов сервера прошли. После слияния — ниже |

### Проверка возвратом ошибки

Скрипт вне репозитория (`mutate.py` в scratchpad): правка на месте, нужные тесты, файл обратно из копии с обновлением времени; после всех прогонов `git diff` сверен с сохранённым до прогонов — совпал.

| Ошибка в коде | Упал тест |
| --- | --- |
| «Save All» пишет только перечисленное | `ed5_ui8_save_all_writes_what_another_window_changed…` |
| «Do Not Save» выходит сразу, без повторного сбора | `ed5_ui8_do_not_save_asks_about…`, `ed5_ui8_with_autosave_a_change_of_another_window…` |
| Покрывающий вопрос не выходит вперёд | `ui8_closing_while_the_question_before_quitting_is_open…` |
| Узкий вопрос не уступает широкому | `ui8_quitting_while_another_window_asks_before_closing…` |
| Уход, который пишет, не покрывает новый | `ed5_two_quits_in_a_row_and_a_quit_while_writing…` (выход дважды) |
| Состояние восстановления не хранится | `rel3_quitting_while_the_tabs_are_read_again_keeps_them` (0 вкладок в файле). `rel3_closing_while_the_tabs…` **не упал**: на исполнителе тестов файлы прочитаны раньше, чем закрытие кончается, при любом порядке задач (пробовал 20 итераций); тест оставлен как проверка исхода, гонку держит тест выхода — закрытие берёт то же состояние (`capture`) |
| Ждущий проект собирается без проверки каталога | `rel3_a_project_that_waits_whose_directory_is_away…` |
| Вкладка «не достать» выбрасывается | `rel3_a_tab_the_disk_refuses_to_read_stays_in_the_set` |
| Нет блокировки набора | `ui8_one_process_keeps_the_set`, `ui8_rel3_a_second_webcyclone…` |
| Блокировка не отпускается при выходе | `ui8_rel3_a_second_webcyclone…` |
| Корни сравниваются только по пути | `ui8_one_directory_by_the_path_of_the_data_volume…` |
| Проверка «уже открыт» в `open_found` убрана | `ui8_a_directory_from_the_system_while_the_start_reads_the_set…` (seed 4) |
| Нет предела записи набора | `rel3_the_file_written_is_never_bigger_than_the_one_read` |
| Ошибка записи говорится каждый раз | `rel3_a_set_that_cannot_be_written…` — **сначала не упал**: карточка сообщений сама склеивает одинаковые. Тест дописан: пользователь закрывает карточку, следующие неудачные записи её не возвращают — теперь падает |
| Неудачная запись не повторяется | `rel3_a_set_that_cannot_be_written…` |
| Список доверенных без блокировки файла | `sec2_ui8_writers_of_two_processes_lose_no_trusted_project` |
| Непроверенный в срок проект забывается | `ar4_rel3_what_is_not_read_in_time…` |
| Текст ошибки в коде | `qa4_the_errors_the_application_shows_are_texts_of_its_resources` |
| Изменённый документ перечитывается с диска (для проверки теста вложенных проектов) | `ui8_ed5_a_file_of_a_project_inside_another_one…` |
| Из использований убирается весь файл объявления | `nav3_find_usages_without_the_declaration_keeps_every_usage…` |
| Брошенная загрузка не убирает свою часть (`remove_leftovers` и `RemoveOnDrop` выключены вместе) | `ui8_a_download_of_a_project_that_closes…`. Одна общая часть на две загрузки — **не упал**: вторая загрузка убирает часть первой раньше, чем пишет свою |

## Настоящий бинарник и настоящее окно

Release-бинарник `target/release/webcyclone` и пример `window_pictures` из `target/debug` этой рабочей копии; свой `WEBCYCLONE_CONFIG_DIR` в scratchpad; окна — по PID (`osascript -l JavaScript windows.js <pid>`); процессы завершались по PID. `/Applications/WebCyclone.app` и каталог данных владельца не трогались.

| Находка | Как | Результат |
| --- | --- | --- |
| 6, замер для предела | Набор из пяти проектов, `--report-startup`, 6 запусков, временная печать времени чтения (снята) | Всё чтение при запуске — 2,3; 3,5; 4,5; 2,7; 2,5; 5,1 мс |
| 6 | `settings.toml` — именованный канал (чтение не кончается), в наборе один проект | Через 0,5 с окон нет, через 3 с — окно проекта; в выводе `look 1.0476s done false` и сообщение «the settings of the user: they were not read in 1 s…» в окне (`evidence/step-4-settings-not-read-in-time-light.png`). До исправления — 10 с без единого окна (находка 6) |
| 4 | Процесс 1 без каталога (в наборе p1, p2), процесс 2 с каталогом p3 | Окна процесса 2 — только `p3`, в выводе «another WebCyclone that runs keeps the projects…»; файл набора после процесса 2 тот же байт в байт (`cmp`). После `kill -9` процесса 1 (сбой) третий запуск открыл p1 и p2 — блокировку упавшего система сняла |
| 2 | Пример: набор (a впереди, b ждёт со вкладкой), после появления окон каталог b переименован; `command app.close-project` закрывает a, окно b становится ключевым | Окно b: «The directory of the project cannot be reached (No such file or directory (os error 2)); the disk it is on may be away. How it was left is kept» и «Try Again» (`evidence/step-4-waiting-directory-away-{light,dark}.png`); после выхода у b в файле набора — вкладка `src/main.ts` 1:3. Вывести вперёд окно b командой Next Project или шагом `activate` в настоящем окне не удалось: система не делает ключевым окно процесса, который не впереди (окно выходит вперёд, но не активно) — поэтому закрытие a |

## Что не сделано и не проверено

| Что | Почему |
| --- | --- |
| Гонка Close Project во время чтения вкладок тестом | Исполнитель тестов не даёт закрытию закончиться раньше чтения; путь тот же, что у выхода (тест есть) |
| Потеря питания после записи (`fsync`) | Не воспроизводится на этой машине; проверено, что временного файла не остаётся |
| Зависший `canonicalize` корня набора настоящим сетевым томом | Нет такого тома; механизм — модульный тест `Looking` и именованный канал вместо настроек |
| Переименование сервером в проекте внутри проекта | Не проверено настоящим сервером; запись доходит до другого проекта как запись другой программы — тот же путь, что у сохранения (тест есть) |
| Тексты ошибок разбора файла недавних — в коде | Вне находок; строка в backlog |
| Windows и Linux | Не запускается, как весь этап |

## Слияние с main

`git merge main` после коммита исправлений: `main` ушёл на `d124111` (влиты системные вкладки и меню станции `s2a-tabs` и значки трудных объявлений). Конфликты два:

| Файл | Что | Как решено |
| --- | --- | --- |
| `crates/app/src/session.rs`, `open_found` | `main`: окна запуска собираются во вкладки одного окна (`tabs::begin_gathering` до цикла, `tabs::gather(впереди)` после); здесь: цикл с каталогами и проверкой «уже открыт», ждущий проект впереди (`Restored::Waits`) | Оба: `begin_gathering` перед циклом этой ветки; `gather` получает окно проекта впереди, а если впереди ждущий — его окно |
| `crates/app/tests/lsp/acceptance.rs` | Обе ветки добавили тесты в конец файла | Оба набора тестов |

Без конфликтов слились `projects.rs` (`add_waiting` с `Directory` и вступлением во вкладки `join_front_group`), `application.rs`, `lib.rs`, `locales/en.toml`, `docs/backlog.md`. После слияния: `sh scripts/ci.sh` — все шаги прошли, 1506 тестов прошли, 4 пропущены (как на `main`).

Настоящим release-бинарником на слитом коде повторены находки 4 и 6: второй процесс открыл только `p3`, сказал о другом WebCyclone, файл набора первого не изменился (`cmp`); при `settings.toml`-канале окно проекта через 1 с с сообщением. Находка 2 на слитом коде: после закрытия вкладки `a` вкладка `b` вышла вперёд, но окно не стало ключевым (приложение, запущенное из терминала, со слитым кодом стартует неактивным — `startup content inactive`), поэтому показ не начался; вкладка `b` в наборе осталась. Снимки «cannot be reached» в `evidence/` — с кода до слияния.

## Вопросы владельцу

1. **Сообщение во втором процессе.** Процесс, который запущен при работающем WebCyclone (бинарник из терминала), теперь не открывает и не пишет набор — так решил оркестратор по плану. Сверх задания он говорит об этом в окне: «another WebCyclone that runs keeps the projects that were open; this one opens only the directories it is given, and does not remember them». Оставить сообщение или молчать?
2. **Предел запуска 1 с.** Если за секунду не прочитались файл набора, настройки или каталог проекта (сетевой том, спящий диск), запуск открывает прочитанное и говорит о непрочитанном; проект, каталог которого не проверился, ждёт в своём окне и проверяется при показе. Секунда — в 200 раз больше обычного чтения (5 мс). Устраивает ли число?
3. **Окно ждущего проекта без каталога** показывает «cannot be reached» и кнопку «Try Again» (новый вид, его не было в плане). Так оставить?
4. **Вопрос при выходе при нескольких окнах.** Cmd+Q, пока в другом окне проект спрашивает перед закрытием, теперь заменяет тот вопрос вопросом обо всех проектах; кнопка окна или Close Project, пока открыт вопрос о выходе, выводит его окно вперёд. Это поведение задание просило выбрать — выбрано так (`0044`).

## После слияния: нестабильный тест Find Usages

Первый прогон `sh scripts/ci.sh` оркестратора при слиянии (средняя загрузка 16) упал на `lsp acceptance::nav3_find_usages_without_the_declaration_keeps_every_usage_with_the_real_server`: «the usages of pick after "export function pi": not in 30 s; the window Find has ["4 usages of x in 2 files", …]».

**Причина — тест, не продукт.** Тест делает пять поисков подряд, три из них — имени `x`. Он ждал строку заголовка окна Find с именем («… of x in …»), а такую строку показывал и поиск перед ним: третий поиск принимал ответ второго, тест ставил каретку для четвёртого и возвращал фокус в редактор, и тут приходил ответ третьего. Окно Find по ответу берёт фокус (`set_usages` → `tool_windows.show(FIND_WINDOW, true)`, NAV-3: Enter открывает выбранное), и сочетание четвёртого поиска уходило в окно Find, где оно ничего не делает. Доказательство — временная печать фокуса и каретки в сообщении о сбое: во всех семи сбоях фокус в `"tool-window": {"editor.find-results"}`, каретка на месте (`217` — после «export function pi»), в окне — ответ третьего поиска. В продукте второй Find Usages из редактора запускается всегда: новый поиск отменяет идущий (`asking_tool`), и поздний ответ отменённого поиска не показывается.

**Исправление теста.** Поиск закончен, когда после нажатия в редакторе фокус перешёл в окно Find и заголовок называет имя; перед нажатием тест проверяет, что фокус в редакторе («the key of the search goes to the editor»), а сообщение о сбое называет, где фокус. Пределы времени и повторов не менялись.

| Что | Команда | Результат |
| --- | --- | --- |
| До исправления, под нагрузкой | 3 параллельных `cargo nextest run -p webcyclone-app --test lsp -E 'test(/nav3_find_usages_without_the_declaration_keeps/)' --stress-count 70` (средняя загрузка 17–21) | 203 из 210, 7 сбоев с фокусом в окне Find |
| После исправления | то же; затем 6 параллельных по `--stress-count 40` (загрузка 21–23) | 210 из 210; 240 из 240 |
| Возврат ошибки в продукт: ответ Find Usages не берёт фокус (`show(FIND_WINDOW, false)`) | тот же тест | Упал с сообщением, где фокус |
| Возврат прежнего ожидания (по заголовку) | — | Это и есть прогон «до»: 7 сбоев на 210 |
| Остальные новые тесты ветки, которые ждут потоки или задачи фона (`download_of_a_project_that_closes`, вопросы при выходе, вложенные проекты, `kept::`, `one_set::` — 16 тестов) | 3 параллельных `--stress-count 20` | 960 из 960 |
| Тест загрузки отдельно (настоящие потоки) | 3 параллельных `--stress-count 70` | 210 из 210 |

Остальные тесты ветки идут на исполнителе тестов GPUI, порядок задач которого задаёт `SEED` (они уже прогонялись с четырьмя `SEED`); тест гонки запуска — 30 итераций со своим порядком каждая. Ожиданий «по прежнему состоянию» в них нет: каждый ждёт события своего действия (шаг исполнителя до появления проекта, ответ вопроса, файл набора после записи).

`git merge main` — «Already up to date» (`4f95fa6`). `sh scripts/ci.sh` — все шаги прошли, 1506 тестов прошли, 4 пропущены.
