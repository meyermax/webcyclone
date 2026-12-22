# Этап S, станция S3 «Окна программы»: несколько проектов, вкладки системы, восстановление, переключатель, доверие, меню, окно настроек (RS-3)

Дата: 2026-12-22. Ветка `s3-windows`, worktree `webcyclone.worktrees/s3-windows`, начата от `rune`. Решение — `docs/decisions/0164-rune-program-windows.md`. В `rune` и `main` не вливалось.

## 1. Итог

- **Окна проектов.** Процесс держит столько проектов, сколько открыл человек; каждый в своём окне, на macOS окна — вкладки системы (`0040`, `0043`). Последний закрытый проект оставляет окно приветствия: материал `Sidebar`, Open Project…, Recent Projects.
- **Восстановление** (`0041`, `0044`, `0047`): файл набора и его формат — `main`. Собирается только проект впереди, остальные ждут, пока на них посмотрят.
- **Переключатель проектов** (`0048`): поиск, ветки, значки с буквами, пропавшие каталоги.
- **Доверие проекту** (`SEC-2`, `0108`) и **меню программы** (`0043`).
- **Окно настроек** (`0026`, `0061`) с разделами и проверкой `main`; семейство шрифта кода — выпадающий список: JetBrains Mono NL, IBM Plex Mono, моноширинные семейства системы.
- **Выход и закрытие**: перенесены два шага, которых не было с этапа R: вопрос о работающих программах (`0073`) и ожидание того, что меняет файлы (`0062`, `0064`).

Что проверено и чем — разделы 3–7. Что не проверено — раздел 10.

## 2. Что где

Таблица модулей — раздел 1 решения `0164`. Кроме неё:

| Место | Что |
| --- | --- |
| `crates/ui/src/leaving.rs`, `leaving/questions.rs` | Шаги выхода: документы → что потеряют плагины → ожидание записи файлов |
| `crates/ui/src/dialog.rs` | Одна карточка вопроса для выхода и доверия, кнопка |
| `crates/ui/src/fonts.rs`, `assets/fonts/IBMPlexMono-*` | Второе семейство кода в сборке (Regular, 152 КиБ, OFL-1.1, запись в `NOTICE`) |
| `crates/app/tests/windows/` | Тесты с плагинами сборки: страницы настроек, деревья и вкладки после перезапуска, программа в терминале |
| `crates/app/tests/projects/main.rs` | Сто проектов открыты и закрыты: память и потоки |
| `crates/app/tests/scenarios/s3-*`, `scripts/benchmark/s3.txt` | Сценарии и бенчмарк |

## 3. Тесты `main` своей поверхности

«→» — где требование проверяется здесь. Имена даны без префикса `rs3_`.

| Файл `main` | Здесь |
| --- | --- |
| `application/projects.rs` (17) | → `projects/tests/together.rs`, `leaving.rs`, `opening.rs`. Не перенесены два теста о загрузках (`ui8_two_projects_download_the_same_file_once`, `ui8_a_download_of_a_project_that_closes_…`): это свойство ядра, оболочка в нём не участвует. `ui8_quitting_asks_once_about_the_documents_of_every_project` и `…brings_it_to_the_front` заменены: вопрос здесь в каждом окне (раздел 11, вопрос 1) |
| `application/project_switcher.rs` (9) | → `switcher/tests.rs` (9), `switcher/{badge,branch,list}.rs` (13) |
| `application/project_windows.rs` (12) | → `projects/tests/opening.rs`, `switcher/tests.rs`, `projects/{directory,titles}.rs`. Список недавних: `ui8_a_broken_list_…`, `ui8_without_a_directory_of_data_…` → `switcher/tests.rs`; тесты самого файла (`crates/app/src/recent.rs`) → `shell/recent.rs` |
| `application/menu.rs` (5) | → `projects/menu.rs`, `opening.rs` (`the_menu_follows_…`, `the_menu_without_a_window_…`). `ui1_each_command_that_runs_for_the_user_is_told_once` — о командах, не о меню: не перенесён |
| `application/trust.rs` (5) | → `projects/tests/trust.rs` (3). `rel1_the_programs_of_plugins_end_when_the_application_quits` → `ui8_rel1_closing_a_project_ends_its_programs_…` и `ru7_rel1_…` этапа R |
| `application/finishing.rs` (2) | → `leaving/tests.rs`: `rel1_ui8_what_changes_the_files_is_waited_for`, `rel1_a_program_that_changes_the_files_is_waited_for` |
| `application/settings_window.rs` (23), `settings_window/fields.rs` (2) | → `settings_window/tests.rs` (24), `fields.rs` (2), `crates/app/tests/windows/main.rs` (3) |
| `restore/restore.rs` (12) | → `projects/tests/restoring.rs`, `waiting.rs` |
| `restore/disk.rs` (11) | → `projects/tests/disk.rs`, `together.rs`, `projects/session/file.rs` |
| `restore/kept.rs` (5) | → `quitting_before_a_project_is_there_…`, `a_project_whose_directory_is_away_…`, `a_tab_the_disk_refuses_…`, `a_refused_set_…` |
| `restore/one_set.rs` (4) | → `a_second_program_…`, `directory.rs`, `the_directories_of_the_system_at_the_start_…`, `open_project_asks_for_one_directory_…` |
| `restore/refused.rs` (6) | → `a_refused_set_…`, `session/writer.rs`, `the_carets_are_written_when_the_program_goes_behind`. «Час набора» проверен правилом писателя (`the_carets_alone_are_written_once_a_minute`), а не часом событий |
| `restore/tabs.rs` (2), `restore/trees.rs` (2) | → `crates/app/tests/windows/restored.rs` (3; скрытое окно проверено в том же тесте, что и показанное) |
| `restore/windows.rs` (18) | → `projects/tests/waiting.rs`, `restoring.rs`, `leaving.rs`, `opening.rs`. Не перенесены `…the_question_asked_in_a_window_that_waits_is_not_lost` и `…quitting_goes_on_when_its_window_closes_while_it_writes`: у ждущего окна вопроса о чужих документах здесь не бывает. `ui8_ed5_quitting_while_closing_writes` отдельно не перенесён, ближайший — `quitting_while_a_window_asks_before_closing_…` |
| `restore/plugins.rs` (2) | Не перенесены: сторонние плагины в окне — не моя поверхность в этом этапе |
| `restore/control.rs` (2) | Не перенесены: API для агентов — станция S4 |
| `restore/servers.rs` (4) | Не перенесены: серверы языка — станция S1 |
| `system_tabs.rs`, `system_keys/` | Не перенесены: управляют AppKit через GPUI. Замена — раздел 7 и список для человека |

## 4. Прогоны

Полный `sh scripts/ci.sh` на коммите `08901b17` (последний с кодом, дальше только отчёт): **все шаги прошли**.

| Шаг | Итог |
| --- | --- |
| Формат, clippy, без предупреждений | прошли |
| Тесты | 2022 из 2022 за 88 с, 8 пропущены |
| Документация, зависимости, лицензии, модули wasm | прошли |
| Сборка и clippy без каждого встроенного плагина и без всех | прошли |
| Headless-бенчмарк | все строки в пределах (раздел 6) |

Предыдущий полный прогон, на `a5529fbb`, упал на clippy сборки без плагина git: лишний импорт в моём тесте. Исправлено.

Прогоны, которые шли во время сна компьютера и под нагрузкой пяти станций, не учтены: всё повторено.

## 5. Мутации

101 мутация; каждая запускала тесты своей части. Поймано 96. В первый раз выжили 12 из 73, а среди 28 мутаций кода, написанного после, — 8. Это дало новые проверки, ошибку с прокруткой (раздел 8) и убранный лишний код. Осталось пять, все объяснены:

| № | Мутация | Почему не поймана |
| --- | --- | --- |
| 23 | Убрать `tx.live_only()` из ответа о прокрутке | Поведения не меняет: только избавляет от лишней сборки вида. Кадров в покое всё равно нет, это держит `ru6_windows_at_rest_stay_at_rest` |
| 34 | Escape закрывает список проектов | Своя обработка повторяла Rune (`El::modal`) — убрана |
| 51 | Фокус возвращается после окна настроек | То же — убрана |
| 66 | Абсолютное имя вкладки не открывается (`SEC-2`) | Проверка повторяла `ProjectPaths::resolve` ядра — убрана; само требование проверяет `rel3_sec2_names_out_of_the_project_open_nothing` |
| 87 | Предел ожидания будит окно в каждом кадре | Повторяла пробуждение, заказанное в начале ожидания (мутация 88 поймана), — убрана |

<details><summary>Пойманные мутации</summary>

| № | Мутация | Тест (без `rs3_`) |
| --- | --- | --- |
| 01 | каталог по другому пути — тот же проект | `ui8_the_same_directory_brings_its_project_to_the_front_by_every_way` |
| 02 | последний закрытый проект оставляет окно без проекта | `ui8_the_last_project_closed_leaves_the_window_without_a_project` |
| 03 | первый открытый проект закрывает окно без проекта | `ui8_the_window_without_a_project_opens_the_first_one` |
| 04 | следующий и предыдущий проект — по кругу | `ui8_next_and_previous_project_go_round` |
| 05 | один диалог каталога за раз | `ui8_open_project_asks_for_one_directory_at_a_time` |
| 06 | проект, который ждёт, собирается, когда на него смотрят | `rel3_only_the_project_in_front_is_put_together` и ещё 1 |
| 07 | фокус при запуске — ещё не взгляд человека | `rel3_the_focus_of_the_start_is_not_the_person_looking` |
| 08 | проект, бывший впереди, открывается впереди | `rel3_only_the_project_in_front_is_put_together` |
| 09 | закрытый проект помнит, как был оставлен | `rel3_a_closed_project_is_not_opened_again_and_keeps_how_it_was_left` |
| 10 | окно, закрытое после выхода, остаётся в наборе | `rel3_what_closes_after_quitting_stays_in_the_set` |
| 11 | отказ записи набора говорится один раз | `rel3_rel1_a_refused_set_is_said_once_and_written_when_it_can_be` |
| 12 | набор другой версии не переписывается | `rel3_a_file_of_the_set_that_cannot_be_used_is_told` |
| 13 | место окна запоминается | `rel3_ui8_a_window_opens_where_it_was` |
| 14 | место под вкладки — только у окон с одними границами | `ui8_the_window_has_room_for_the_tabs_of_the_system` |
| 15 | окно целиком помещается на дисплей | `rel3_a_window_opens_whole_on_the_display_where_it_was` |
| 16 | открытый проект становится недавним | `ui8_the_last_project_closed_leaves_the_window_without_a_project` и ещё 2 |
| 17 | Cancel в одном окне возвращает к работе все | `ed5_ui8_quitting_asks_in_every_window_and_cancel_keeps_them_all` |
| 18 | закрытое окно отпускает проект | `ui8_rel1_a_closed_project_leaves_nothing` и ещё 1 |
| 19 | в конце сеанса набор пишется сразу | `rel3_the_end_of_the_session_writes_the_set_at_once` |
| 20 | меню следует за клавишами | `ui8_the_menu_follows_the_window_and_the_keymap` |
| 21 | места курсора пишутся, когда программа уходит назад | `rel3_the_carets_are_written_when_the_program_goes_behind` |
| 22 | прокрутка не затирается, пока вкладку не показали | `rel3_the_scroll_is_kept_until_the_text_is_there` |
| 24 | прокрутка в файле — в формате main | `rel3_ui8_two_projects_open_again_as_they_were_left` |
| 25 | Return в вопросе о доверии не доверяет | `sec2_no_key_typed_while_the_question_appears_trusts_the_project` |
| 26 | вопрос выхода выводит своё окно вперёд | `ed5_ui8_quitting_asks_what_the_plugins_of_every_project_would_lose` |
| 27 | окно с вопросом не выскакивает второй раз | `ed5_ui8_a_change_of_another_window_while_one_asks_is_asked_about_too` |
| 28 | окно, отпустившее программу, не спрашивает снова | `ed5_two_quits_in_a_row_quit_after_the_writes` и ещё 4 |
| 29 | доверие одного проекта знают остальные окна процесса | `pl13_ui8_the_projects_of_one_process_have_one_store_of_a_plugin` |
| 30 | об ошибке файла настроек после запуска говорится | `ag6_ui15_an_error_in_the_file_is_shown_and_the_values_stay` |
| 31 | об ошибке файла клавиш после запуска говорится | `ui1_an_edit_of_the_keymap_file_counts_without_a_restart` |
| 32 | список проектов: имя раньше пути | `ui9_typing_finds_names_before_paths` и ещё 1 |
| 33 | нажатие кнопки проекта не теряет фокус | `ui9_a_click_on_the_button_opens_the_list_and_escape_closes_it` |
| 35 | поздний ответ диска не показывается | `ui9_ar4_the_list_does_not_wait_for_the_disk` |
| 37 | исчезнувший каталог не выбирается | `ui9_the_rows_have_the_branches_of_their_repositories` |
| 38 | выбор открытого проекта выводит его окно | `ui9_the_list_goes_to_an_open_project_and_opens_a_recent_one` |
| 39 | поиск настроек: все слова | `ui6_the_search_finds_settings_by_description_key_and_plugin` |
| 40 | изменение идёт в слой, который даёт значение | `ui6_a_value_of_the_project_is_changed_and_reset_in_its_file` |
| 41 | список семейств: пустое значение — обычный шрифт | `ui15_the_font_of_the_code_is_chosen_from_a_list` |
| 42 | семейство не из списка остаётся значением | `ui15_a_family_of_the_file_is_in_the_list_while_it_is_the_value` |
| 43 | семейство файла узнаётся без регистра | `ui15_a_family_of_the_file_is_in_the_list_while_it_is_the_value` |
| 44 | проблемы файла видны на странице | `ag6_ui15_an_error_in_the_file_is_shown_and_the_values_stay` |
| 45 | текст, который правят, не затирается | `ui6_an_edit_of_the_file_elsewhere_is_seen_and_used` |
| 46 | страница исчезнувшего плагина закрывается | `ui6_the_window_has_a_page_of_each_plugin_with_its_settings` |
| 47 | отказ записи виден в строке | `ui6_rel1_a_value_that_cannot_be_written_stays_and_its_row_says_why` |
| 48 | непонятный текст не пишется и назван | `ag6_a_text_that_does_not_fit_is_named_in_its_row` |
| 49 | отказ проверки назван | `ag6_a_text_that_does_not_fit_is_named_in_its_row` |
| 50 | уход из поля пишет значение | `ui6_a_text_is_written_when_the_focus_leaves_and_not_on_escape` |
| 52 | стрелки ходят по страницам | `ui6_the_pages_are_chosen_by_the_keyboard` |
| 53 | Enter входит в страницу | `ui6_the_pages_are_chosen_by_the_keyboard` |
| 54 | поиск окна находит только действия с клавишами | `ui1_ui6_the_keys_are_found_by_action_and_by_keys` |
| 55 | «только проблемы» | `ui1_a_conflict_is_seen_in_the_keymap_page` |
| 56 | правка клавиш видна в открытом окне | `ui1_an_edit_of_the_keymap_file_counts_without_a_restart` |
| 57 | правка файла видна в открытом окне | `ag6_ui15_an_error_in_the_file_is_shown_and_the_values_stay` и ещё 1 |
| 58 | плагины появляются и уходят | `ui1_ui6_the_actions_of_a_plugin_come_and_go_in_the_open_window` |
| 59 | файл человека не переписывается | `ui1_the_window_opens_the_files_and_makes_them_first` |
| 60 | IBM Plex Mono — свой, без установки | `ui15_the_font_of_the_code_is_chosen_from_a_list` и ещё 1 |
| 61 | вопрос о доверии один за раз | `sec2_the_project_is_trusted_when_the_person_says_so_and_stays_trusted` |
| 62 | доверие запоминается | `sec2_the_project_is_trusted_when_the_person_says_so_and_stays_trusted` |
| 63 | вкладка после пропавшей — текущая | `rel3_a_tab_whose_file_is_gone_is_not_opened_and_the_next_one_is_current` |
| 64 | файл, который диск не дал, остаётся в наборе | `rel3_a_tab_the_disk_refuses_to_read_stays_in_the_set` |
| 65 | ссылка наружу проекта не открывается (SEC-2) | `rel3_sec2_names_out_of_the_project_open_nothing` |
| 67 | файл вне проекта не хранится | `rel3_a_file_outside_of_the_project_is_not_kept` |
| 68 | открытое тем временем остаётся как есть | `rel3_what_the_person_opened_meanwhile_stays_as_it_is` |
| 69 | окно, которое ждёт, имеет кнопку проекта | `ui8_rel3_the_list_of_projects_brings_a_project_that_waits_to_the_front` |
| 70 | переименованный каталог открытого проекта назван | `ui8_a_directory_renamed_while_its_project_is_open_is_said` |
| 71 | тот же каталог в двух окнах — одно окно | `ui8_a_project_that_waits_is_not_put_together_beside_its_directory_open` |
| 72 | его вкладки открываются в другом окне | `ui8_a_project_that_waits_is_not_put_together_beside_its_directory_open` |
| 73 | одноимённые различаются и среди ждущих | `ui8_namesakes_are_told_apart_by_the_directory_above` и ещё 3 |
| 74 | ветка рабочей копии git worktree | `ui9_a_file_dot_git_names_the_repository` и ещё 1 |
| 75 | вопрос о том, что потеряет плагин | `ed5_rel1_the_question_comes_before_the_wait` и ещё 3 |
| 76 | отметки есть — окно не уходит сразу | `ed5_ui8_quitting_asks_what_the_plugins_of_every_project_would_lose` и ещё 1 |
| 77 | задача, меняющая файлы, — окно не уходит сразу | `rel1_ui8_what_changes_the_files_is_waited_for` |
| 78 | процесс, меняющий файлы, — окно не уходит сразу | `rel1_a_program_that_changes_the_files_is_waited_for` |
| 79 | конец сеанса не спрашивает плагины | `ed5_the_plugins_are_asked_about_after_the_documents` и ещё 1 |
| 80 | конец сеанса не спрашивает после документов | `ed5_the_plugins_are_asked_about_after_the_documents` |
| 81 | ответ окна помнится, пока отвечают другие | `ed5_ui8_quitting_asks_what_the_plugins_of_every_project_would_lose` |
| 82 | тот же вопрос не начинается заново | `ed5_ui8_what_a_plugin_would_lose_is_asked_about` |
| 83 | выход вместо закрытия — другой вопрос | `ed5_ui8_what_a_plugin_would_lose_is_asked_about` |
| 84 | ожидание не дольше предела | `rel1_ui8_what_changes_the_files_is_waited_for` |
| 85 | ожидание кончается с работой | `ed5_rel1_the_question_comes_before_the_wait` и ещё 1 |
| 86 | конец работы будит окно | `ed5_rel1_the_question_comes_before_the_wait` и ещё 1 |
| 88 | предел будит окно с начала ожидания | `rel1_ui8_what_changes_the_files_is_waited_for` |
| 89 | после вопроса — ожидание | `ed5_rel1_the_question_comes_before_the_wait` |
| 90 | Return не уходит | `ed5_ui8_what_a_plugin_would_lose_is_asked_about` |
| 91 | Return закрывает вопрос | `ed5_ui8_what_a_plugin_would_lose_is_asked_about` |
| 92 | Return закрывает вопрос о доверии | `sec2_no_key_typed_while_the_question_appears_trusts_the_project` |
| 93 | фокус вопроса на заголовке | `rel1_ui8_what_changes_the_files_is_waited_for` и ещё 1 |
| 94 | Cancel возвращает к работе все окна | `ed5_ui8_quitting_asks_in_every_window_and_cancel_keeps_them_all` и ещё 1 |
| 95 | вкладка ждёт кадра, в котором текст прокрутился | `rel3_the_scroll_is_kept_until_the_text_is_there` |
| 96 | одинаковые слова об одной работе — один раз | `rel1_a_program_that_changes_the_files_is_waited_for` |
| 97 | окно без фокуса ждёт и после старта | `rel3_a_window_without_the_focus_waits_after_the_start_too` |
| 98 | каталог, который открыла система, выходит вперёд | `ui8_rel3_the_directories_of_the_system_at_the_start_open_in_front_of_the_set` и ещё 1 |
| 99 | вкладки ждут файла настроек | `rel3_the_tabs_open_after_the_settings_are_read` |
| 100 | без каталога данных к диску не ходить | `ui8_without_a_directory_of_data_the_recent_projects_are_of_this_run` |
| 101 | после записи списка проблема снята | `ui8_a_broken_list_of_recent_projects_stops_nothing` |
| 102 | отказанная запись списка повторяется | `ui8_rel1_a_refused_list_of_recent_projects_is_written_when_it_can_be` |

</details>

## 6. Числа (`scripts/benchmark/s3.txt`)

Из того же прогона `ci.sh`: release, без окна; средняя нагрузка машины в начале прогона — 15.

| Сцена | Что | Значение | Предел |
| --- | --- | --- | --- |
| `s3-welcome` | первый кадр, мс | 6,18 | 50 |
| `s3-welcome` | кадры с анимацией в покое | 0 | 0 |
| `s3-welcome-dark` | процессор на кадр, p95, мс | 0,070 | 2 |
| `s3-project-list` / `-dark` | процессор на кадр, p95, мс | 0,136 / 0,112 | 2 |
| `s3-settings` / `-dark` | процессор на кадр, p95, мс | 0,134 / 0,151 | 4 |
| `s3-settings-keymap` | процессор на кадр, p95, мс | 0,176 | 4 |
| `s3-settings-keymap` | то же при прокрутке колесом, мс | 4,019 | 16,7 |
| `s3-running-dark` | процессор на кадр, p95, мс | 0,146 | 2 |
| `s3-project-list`, `s3-settings`, `s3-settings-keymap`, `s3-running` | кадры с анимацией | 1 | 2 |

При нагрузке 30–45 p95 был больше в 2–4 раза (прокрутка колесом — 4,34 мс), тоже в пределах. Время кадра на экране headless не измеряет, в настоящем окне я его не мерил.

## 7. Настоящее окно

Сборка проверки `WebCycloneCheckS3.app` со своим идентификатором и своим `WEBCYCLONE_CONFIG_DIR`; три временных проекта. Проверялся коммит `5152571d`; после него изменились порядок «настройки, потом вкладки», список недавних и помощники тестов — в настоящем окне это не повторено.

| Что | Итог | Снимок |
| --- | --- | --- |
| Запуск без проекта | Окно приветствия 760×480 с материалом `Sidebar` | `s3-real-welcome.png` |
| `open -a … <каталог>` трижды в работающую программу | Три проекта — вкладки одного окна; окно приветствия закрылось; под полосу вкладок оставлено место | `s3-real-tabs.png` |
| `open -a` с уже открытым каталогом | Его вкладка вышла вперёд, четвёртой не появилось | — |
| Выход с тремя проектами (`NSRunningApplication.terminate`) | Процесс закончился примерно за 50 мс, в наборе все три | — |
| Три перезапуска подряд | Окно на прежнем месте и прежнего размера; впереди тот же проект (до исправления — другой, раздел 8) | — |
| Выход, пока в терминале работает программа | Вопрос с её именем, процесс жив; повторный запрос выхода ничего не меняет; после `SIGTERM` не осталось ни программы, ни её процесса | `s3-real-running.png` |
| Запуск, когда каталога одного из проектов нет | Остальные открылись, карточка говорит, какого нет | `s3-real-gone.png` |
| Покой с тремя проектами, 20 с | 0,02 с процессора | — |
| Память с тремя проектами (собран один) | 142 МБ `phys_footprint` | — |

Снимки сцен без окна — `s3-*.png` там же; список семейств шрифта — `s3-settings-font.png`.

**Только человек** (нет права управлять клавиатурой и меню):

1. Меню: Settings…, File → Open Project… / Recent Projects / Close Project, Window → Zoom / Next Project / Previous Project; то же при закрытых окнах.
2. Вытащить вкладку в отдельное окно и вернуть: место под полосой вкладок уходит и появляется.
3. Полный экран и выход из него.
4. Cmd+Q при несохранённых документах в двух проектах: вопрос по очереди, Cancel оставляет оба.
5. Обычный запуск на переднем плане с двумя проектами: собран только передний.

## 8. Найдено и исправлено

Ошибки этапа R:

- Программа в терминале при закрытии проекта и выходе завершалась без вопроса, а `git checkout` или коммит обрывались посередине: шаги `leaving` и `finishing` из `main` не были перенесены.
- Ошибка в файле настроек или клавиш, появившаяся после запуска, не показывалась.
- После вопроса при выходе фокус не возвращался в текст.
- Список недавних проектов: запись, в которой система отказала, не повторялась; без каталога данных список терял проекты этого запуска; сообщение о сломанном файле оставалось и после того, как файл записан заново. Нашёл перенос двух тестов `main`, которые я сперва счёл не своими.

Остальное, найденное проверками в этой ветке:

- **Проект менялся сам после запуска** (нашла проверка в настоящем окне). Новое окно считало, что фокус у него есть, пока система не скажет иначе. Окну за другой вкладкой или за другими программами она не говорит ничего, поэтому через две секунды ждущий проект собирался, а в набор записывался как бывший впереди. Следующий запуск открывал не тот проект. Тест — `rel3_a_window_without_the_focus_waits_after_the_start_too`.
- Прокрутка восстановленной вкладки записывалась нулём, если программа уходила назад в кадре, в котором появился текст (нашла мутация).
- Восстановленные вкладки открывались, не дожидаясь файла настроек: человек, который выключил сервер TypeScript, изредка увидел бы при запуске предложение его скачать. Тест — `rel3_the_tabs_open_after_the_settings_are_read`.
- Окно с вопросом при выходе выскакивало вперёд снова и снова.
- Имя, ведущее из проекта наружу, открывалось; вкладка, которую диск не дал прочесть, пропадала из набора; у ждущего окна не было кнопки проекта; нажатие на кнопку проекта отнимало фокус у редактора.

Не моё: фокус окна инструмента с нативным видом (`NativeView::focus_key`) в `rune` не используется — после `terminal.toggle` набранное не доходит до оболочки, пока не нажмёшь на экран терминала. Чинит S2 в своей ветке; мой тест терминала сначала нажимает на экран.

## 9. Правки общих файлов

| Файл | Что |
| --- | --- |
| `window.rs`, `lib.rs`, `project.rs` | Окно знает свой проект из `Program`; общее у процесса (`Shared`); слои вопросов; сцены |
| `leaving.rs` | Шаги выхода (раздел 2) |
| `shell/title_bar.rs`, `shell/recent.rs`, `shell/mod.rs`, `shell/cards.rs`, `shell/frame.rs`, `shell/tests.rs` | Список проектов переехал в `switcher/`; карточки окна без проекта; место под вкладки системы |
| `editor/mod.rs`, `editor/plugin.rs` | Место курсора и прокрутки для набора; открытие файла с диска для восстановления |
| `tool_windows/mod.rs`, `tool_windows/panel.rs` | Состояние деревьев и вкладок окна для набора |
| `palettes/mod.rs`, `palettes/tests.rs` | Команды проектов и настроек в Find Action |
| `fonts.rs`, `testing.rs`, `locales/en.toml` | IBM Plex Mono; помощники тестов; тексты (5 неиспользуемых убраны) |
| `crates/app/src/lib.rs`, `NOTICE`, `crates/app/tests/{startup,shell_refusal,scenarios,policy}` | Запуск через `Program`; лицензия шрифта; ожидания тестов. Эталоны дерева перезаписаны |

Контракт плагинов, API для агентов, права, `third_party` и список зависимостей не менялись.

## 10. Не сделано и не проверено

- Пять проверок для человека из раздела 7 не сделаны.
- Все проверки в настоящем окне шли с `open -g` (программа за другими окнами), чтобы не отнимать у вас фокус. Запуск на переднем плане проверен только headless (`the_focus_of_the_start_is_not_the_person_looking`).
- Второго монитора не было: выбор экрана проверен расчётом (`a_window_opens_whole_on_the_display_where_it_was`).
- Не перенесённые тесты `main` — раздел 3.
- **Гонка, которая изредка валит бенчмарк.** Сцена `r3-10k` открывает документ раньше, чем прочитан файл настроек. Плагин сервера языка тогда не знает о `typescript-server = false` и показывает карточку «The TypeScript language server is not found»: `animating-frames` 61 при пределе 3. Так вышло в одном прогоне бенчмарка. Гонка старше моей ветки: на сборке без моих правок с медленно читаемым файлом настроек — 2 раза из 6. S1 нашла её тоже, сцена исправлена в её ветке (`editor/sample.rs`), поэтому здесь я сцену не трогал и предел не поднимал.
- **Тест этапа R один раз упал.** `ru5_ed5_a_file_changed_on_the_disk_comes_in_or_is_asked_about` в одном полном прогоне не дождался изменения файла за 20 с; отдельно прошёл 40 раз из 40. Вероятная причина, не доказана: слежение за диском начинается в фоне, а тест пишет файл, не дожидаясь начала. Код слежения и тест те же, что в `rune`; не менял.

## 11. Вопросы владельцу

1. **Вопрос при выходе.** Сейчас каждое окно спрашивает о своих документах по очереди; в `main` — один вопрос на все проекты. Варианты: (а) оставить; (б) один вопрос в переднем окне со списком чужих документов. **Рекомендую (а)**: у каждого документа есть кнопки рядом с его текстом, ничего не теряется.
2. **Порядок проектов и вкладок.** Порядок в списке проектов — порядок открытия; Rune не отдаёт порядок вкладок. После запуска проект, бывший впереди, встаёт последней вкладкой: он открывается последним, чтобы оказаться впереди. Варианты: (а) принять до поддержки в своей копии Rune; (б) открывать в порядке набора и затем выводить нужный вперёд — вкладки встанут верно, но при запуске мелькнёт чужой проект. **Рекомендую (а)** и просьбу к SF ниже.
3. **IBM Plex Mono несём сами** (152 КиБ, только Regular): в сборке Rune для macOS этого файла нет. Варианты: (а) так; (б) показывать семейство, только если оно установлено. **Рекомендую (а)**: вы назвали его в списке.
4. **Escape в поле настроек** закрывает окно и оставляет прежнее значение; нажатие мимо окна сначала записывает поле. **Рекомендую оставить.**
5. **Экран окна** узнаётся по имени и рабочей области: идентификатора Rune не отдаёт. Два одинаковых монитора могут поменяться местами. **Рекомендую принять.**

Просьбы к станции SF: высота и видимость полосы вкладок (`ChromeInsets`), порядок вкладок группы, `request_quit`, который видно headless.
