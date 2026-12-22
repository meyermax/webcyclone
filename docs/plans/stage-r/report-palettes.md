# Этап R, станция R4 «Палитры»: команды и клавиши ядра, Find Action, Search Everywhere, Recent Files, More Tool Windows, списки выбора плагинов (RU-6)

Дата: 2026-12-22. Ветка `r4-palettes` (от `rune`, фундамент R0), решение — `docs/decisions/0159-palettes-on-rune.md`. Эталон поведения — приложение на GPUI в `main` (`crates/ui/src/{commands.rs,double_tap.rs,find_action.rs,search/,navigation/,pick_lists/,tool_window_list.rs}`). Проверка — headless, по изменению 1 плана.

## 1. Итог

- **Клавиши раскладки ядра работают в окне на Rune**: сочетания и аккорды из реестра (раскладка по умолчанию, вклады плагинов, файл человека), условия — по ключам места, где фокус (контексты Rune `El::key_context`), приоритет — порядок раскладки, как в `main`; аккорд ждёт следующее нажатие 1 с; двойной Shift — Search Everywhere (настройка `ui.double-tap-interval`). Команды окна (`ui.*`) клавишами делаются в том же нажатии: напечатанное сразу после ⇧⌘A — запрос Find Action.
- **Палитры** — матовое стекло (`backdrop_blur` 30 и полупрозрачная заливка `popup-background` темы) поверх окна, пружина входа и выхода (масштаб 0,94 и прозрачность), модальность (Esc и щелчок мимо закрывают, фокус возвращается), ↑↓, PageUp/PageDown, Enter, подсветка совпадений, сильнейшее сочетание справа:
  - Find Action (⇧⌘A) — действия каталога в контексте, где был фокус; недоступные серым и не запускаются; список следует реестру и раскладке;
  - Search Everywhere (Shift Shift, ⇧⌘O — Files, ⌥⌘O — Symbols) — вкладки All, Files, Symbols, Actions, Text (Tab, Shift+Tab, мышь), результаты источников плагинов (`search` даёт файлы и текст), прежние держатся 80 мс, пока не пришли новые;
  - Recent Files (⌘E, плагин `navigation` с одной командой) — следует активному документу ядра, файл до текущего — первым;
  - More Tool Windows — окна реестра по столбцам с их сочетаниями, выбор показывает окно с фокусом;
  - списки выбора, вопросы и подтверждения плагинов (`pick-lists`, `dialogs`; ветки git, имя новой ветки) — те же палитры.
- **Переход к файлу и строке** — командой редактора `editor.open-file` через реестр (шов R3), с местом совпадения; без редактора палитра говорит «Cannot open it: …» и остаётся.
- **Не сделано** (раздел 7): окно Find in Files, Switcher, File Structure, вспышка строки прыжка (шов её не даёт), список над элементом строки состояния.
- Проверки: 56 тестов `ru6_` (+1 ждёт хоста видов R2), 3 сквозных сценария с эталонами дерева, 6 чисел headless-бенчмарка, снимки обеих тем; 30 мутаций: 28 убиты (три — после новых тестов), одна ждёт отложенного теста (M28), у одной код удалён как лишний (M29). `CARGO_INCREMENTAL=0 sh scripts/ci.sh` на ветке прошёл.

## 2. Что сделано, по файлам

| Где | Что |
| --- | --- |
| `crates/ui/src/palettes/keys.rs` | `Bindings`: привязки раскладки как аккорды Rune, ожидание аккорда, двойное нажатие; ключи места из `Tx::active_key_context`; подписи клавиш (`⇧⌘A`, `⇧ ⇧`) |
| `crates/ui/src/palettes/double_tap.rs` | Распознаватель двойного нажатия `main` на часах окна, с его тестами |
| `crates/ui/src/palettes/mod.rs` | Состояние палитр, `on_key` (раскладка первой), `poll` (раскладка, реестр, команды `navigation`, аккорд по таймеру, поиск, ответы списков), `run` (команды окна станции), открытие и закрытие, выбор, Find Action, More Tool Windows, подсветка; сцены `r4-*`; **`place_keys(s, tx)` — точка, куда R6 ставит ключи окон инструментов R2** |
| `crates/ui/src/palettes/search.rs` | Search Everywhere: вкладки, живые результаты, примечания, перевод `matches` из UTF-16 |
| `crates/ui/src/palettes/recent.rs` | Плагин `navigation` (`navigation.recent-files`), список недавних файлов |
| `crates/ui/src/palettes/pick_lists.rs` | Списки выбора, вопросы, подтверждения плагинов |
| `crates/ui/src/palettes/open.rs` | Открыть результат: `editor.open-file` с местом, команда с аргументами |
| `crates/ui/src/palettes/view.rs` | Вид палитры: стекло, вкладки, поле, строки, примечание, подсказки |
| `crates/ui/src/window.rs` (**файл R0, короткая правка**) | `App::modifier_keys()` в `app`: без него Rune не отдаёт одиночные модификаторы, и двойного Shift нет |
| `crates/ui/src/testing.rs` (конец файла) | `sample_views_with_focus`, `SAMPLE_FOCUS` — вид образца с фокусируемым элементом |
| `crates/ui/locales/en.toml` | `commands.recent_files`, разделы `[palettes]`, `[find_action]`, `[search_everywhere]`, `[navigation]`, `[recent_files]`, `[tool_window_list]`, `[pick_list]`, `[confirm]` (тексты `main`) |
| `crates/app/tests/palettes/main.rs` | Тесты со встроенными плагинами |
| `crates/app/tests/scenarios/r4-*.json`, `.flags`, `crates/app/tests/golden/scenario-r4-*.txt` | Сквозные сценарии и эталоны |
| `scripts/benchmark/r4.txt`; `scripts/benchmark.sh` (**файл R0, короткая правка**) | Пороги R4; новое число `input-to-list` (от метки `input` сценария до первого кадра со строкой `palette-row-0` по `--trace` Rune) |
| `docs/plans/stage-r/evidence/r4-*.png` | Снимки |

## 3. Числа

| Что | Число |
| --- | --- |
| От последней клавиши до кадра со списком (Go to File, release, `--realtime`, headless) | **16,7 мс** — следующий кадр при 60 Гц; порог `0028` — 100 мс |
| То же в debug-тесте, реальные часы, медиана 5 запросов | 0,47 мс (0,29–1,1 мс): ядро отвечает раньше следующего кадра |
| Палитра открыта, в покое (release, headless, 120 кадров) | кадров в движении 0; CPU кадра p95 0,22–0,25 мс (окно без палитры — 0,19) |
| Найдено клавиш раскладки, которые Rune читает | ядро — 26 нажатий; со встроенными плагинами — 80; ни одной нечитаемой |

## 4. Тесты и мутации

Тесты: `cargo test -p webcyclone-ui --features testing palettes::` (47 прошли, 1 отложен), `cargo test -p webcyclone-app --test palettes` (8), `cargo test -p webcyclone-app --test scenarios` (сценарии R0 и R4). Мутации — по одной, с откатом копией и новым временем файла; тест — тот, что держит утверждение.

| № | Мутация | Тест | Итог |
| --- | --- | --- | --- |
| M1 | точная привязка не находится | `ru6_ui1_keys_run_the_command_of_a_plugin` | упал |
| M2 | короткая привязка начала, стоящая позже, ждёт аккорд | `ru6_ui1_a_chord_runs_after_its_last_keystroke` | **выжила** в первом прогоне (тест ждал команду, а по таймеру аккорда она тоже приходила); тест проверяет «сразу» — упал |
| M3 | условие привязки не проверяется | `ru6_ui1_keys_go_to_the_next_binding_when_the_first_does_not_work` | упал |
| M4 | аккорд ждёт вечно | `ru6_ui1_a_chord_of_another_context_is_not_waited_for` | упал |
| M5 | `webcyclone:element` — обычный ключ, а не элемент | `ru6_ui1_the_context_is_what_rune_resolves_around_the_focus` | упал |
| M6 | ключи места не берутся у Rune | `ru6_ui1_rune_gives_the_key_handler_the_contexts_of_the_focus` | упал |
| M7 | интервал двойного нажатия вдвое длиннее | `…nav_6_the_interval…` | упал |
| M8 | поле палитры не спрашивает раскладку | `ru6_nav_6_a_double_shift_opens_search_everywhere` | упал |
| M9 | `on_key` окна берёт клавиши поля палитры | `ru6_ui1_a_binding_for_the_main_window_leaves_the_palette_its_keys` | упал |
| M10 | выделяется первая строка, а не первая доступная | `ru6_ui4_an_action_is_available_where_the_focus_was` | упал |
| M11 | недоступное действие запускается | то же | упал |
| M12 | щелчок мимо не закрывает | `ru6_ui4_escape_and_a_click_outside_close_the_palette` | упал |
| M13 | без масштаба на входе | `ru6_ui4_the_palette_springs_in_and_out_with_the_focus_in_its_field` | упал |
| M14 | прежние результаты не держатся 80 мс | `ru6_nav6_the_results_do_not_blink_while_the_user_types` | упал |
| M15 | место не передаётся `editor.open-file` | `ru6_nav7_recent_files_start_with_the_file_before_the_current_one` | упал |
| M16 | окна не по столбцам | `ru6_ui19_more_tool_windows_lists_every_window_and_shows_the_chosen_one` | упал |
| M17 | Recent Files не фильтрует | `ru6_nav7_recent_files_start_…` | упал |
| M18 | закреплённые пункты списка как все | `ru6_git4_a_list_of_a_plugin_loads_filters_and_runs_what_is_chosen` | упал |
| M19 | «Cancel» вопроса запускает команду | `ru6_git4_a_question_runs_its_command_only_by_its_button` | упал |
| M20 | поле не передаёт `text` | `ru6_git4_a_prompt_runs_its_command_with_what_was_typed` | упал |
| M21 | команды окна клавишами — в фоне, через плагин | `ru6_nav_6_a_double_shift_opens_search_everywhere` | **выжила** (плагин успевал ответить до следующего кадра); новый тест `ru6_ui4_what_is_typed_right_after_the_keys_of_the_palette_is_its_query` — упал |
| M22 | без `backdrop_blur` | `ru6_a_palette_is_frosted_glass_in_both_themes` | упал |
| M23 | вкладка Files показывает текст | `ru6_nav6_a_file_is_found_by_its_name_and_enter_opens_it` | упал |
| M24 | Recent Files не следит за редактором | `ru6_nav7_recent_files_follow_the_editor_of_the_person` | упал |
| M25 | текущий файл не уходит в конец | то же | упал |
| M26 | Find Action в пустом контексте | `ru6_ui4_an_action_is_available_where_the_focus_was` | **выжила** (в тесте фокуса нет нигде); новый тест `ru6_ui4_an_action_runs_in_the_place_the_focus_was` — упал |
| M27 | `cmd` ядра — Control Rune | `ru6_ui1_rune_reads_the_keys_of_the_default_keymap` | упал |
| M28 | фокус не возвращается при закрытии | `ru6_ui4_the_focus_goes_back_where_it_was` | **выживает в ветке**: тест отложен (`#[ignore]`) — в окне R0 нет фокусируемого элемента, окна инструментов R0 не рисуют нативные виды. После слияния с хостом видов R2 его запускает R6: `cargo test -p webcyclone-ui --features testing ru6_ui4_the_focus_goes_back -- --ignored` |
| M29 | защита от отпускания, которое Rune выводит при потере фокуса | `ru6_nav_6_the_taps_have_to_be_in_one_window` | выжила: Rune сам не отдаёт окну, потерявшему фокус, выведенное отпускание; защита удалена как лишняя, тест остался — он держит поведение Rune |
| M30 | предел `input-to-list` 1 мс | `scripts/benchmark.sh` | шаг упал: `BEYOND default input-to-list 16.7 limit 1` |

## 5. Тесты `main`, перенесённые и нет

| Тесты `main` | Перенесены (`ru6_…`) | Не перенесены и почему |
| --- | --- | --- |
| `crates/app/tests/commands/bridge.rs` | `ui1_keys_run_the_command_of_a_plugin` (и `…without_focus`), `ui1_a_command_that_is_not_available_is_not_called` / `…go_to_the_next_binding…`, `ui1_a_chord_runs_after_its_last_keystroke`, `ui1_a_chord_of_another_context_is_not_waited_for`, `ui1_after_a_change_of_the_file_old_keys_stop_and_new_ones_work`, `ui1_keys_follow_the_registry`, `ui1_the_context_is_what_is_focused` (два теста контекста Rune) | `ui1_bindings_are_replaced_and_not_collected`, `ui1_the_action_runs_a_command_without_keys`, `ui1_the_context_is_of_the_window_that_got_the_key` — про привязки и действия GPUI и про два окна; `ag6_…refused`, `rel1_…told…`, `rel1_…loop…`, `ar4_a_command_that_hangs…` — раннер и сообщения R0 (тот же код, что в `main`), карточки — R1; `ui1_the_layer_decides_whatever_the_contexts_are` — порядок раскладки держат тесты аккордов и сочетаний, отдельного нет |
| `crates/app/tests/commands/keys.rs` | `qa3_notice_names_the_source_of_the_default_keymaps`; разбор клавиш — `ui1_rune_reads_the_keys_of_the_default_keymap`, `ui1_rune_reads_every_binding_of_the_built_in_plugins` | остальные — разбор клавиш GPUI |
| `crates/app/tests/shell/main_thread.rs` | `ui4_other_threads_ask_the_window_to_do_a_command_of_the_core`, `ui4_what_is_typed_right_after_the_keys_of_the_palette_is_its_query` | три теста порядка клавиш и текста редактора — нужен редактор R3; `ag6_without_a_window…` — R0 (`window::not_yet`) |
| `crates/app/tests/application/find_action.rs` | `ui1_the_default_keys_open_the_palette`, `ui4_the_query_finds_the_best_match_and_enter_runs_it`, `ui4_the_arrows_and_the_mouse…`, `ui4_the_strongest_shortcut_is_shown`, `ui4_escape_closes…` и `ui4_a_click_outside…` (возврат фокуса — отложенный тест), `ui1_a_binding_for_the_main_window_leaves_the_palette_its_keys`, `ui4_the_palette_opens_with_an_empty_query_and_only_once`, `ui4_an_action_is_available_where_the_focus_was` (два теста), `ui4_the_list_follows_the_plugins`, `ui4_the_palette_has_the_focus…` (фокус поля); стекло — `a_palette_is_frosted_glass_in_both_themes` | `ui4_enter_right_after_typing…` — ввод через IME, только в настоящем окне; `ui4_the_list_follows_the_keymap`, `ui4_the_list_changes_and_enter_runs…` — тот же путь, что у реестра, отдельно не перенесены; `ui4_the_focus_goes_to_the_editor…`, `ui4_what_moves_the_focus_closes…` — фокус редактора и дерева (R2, R3), R6; `ar4_the_palette_does_not_wait_for_plugins` — палитра читает каталог из памяти, запуск — раннером R0; `ar1_…without_the_plugin_of_the_interface` — плагин `ui` R0 регистрирует всегда |
| `crates/app/tests/application/double_tap.rs` | `nav_6_a_double_shift_runs_its_command…` (окно и палитра), `nav_6_a_double_shift_runs_the_binding_of_the_place`, `nav_6_other_uses_of_shift…` (буква между, долгое нажатие, медленно), `nav_6_the_interval_is_a_setting`, `nav_6_find_action_shows_a_double_shift` (подпись `⇧ ⇧`), `nav_6_the_taps_have_to_be_in_one_window` | `nav_6_a_double_shift_that_runs_nothing_types_nothing` — про клавишу-заменитель GPUI; из «других жестов» — щелчки, колесо, кнопки мыши между нажатиями (Rune не отдаёт их `on_key` окна, раздел 7), IME, Caps Lock |
| `crates/app/tests/application/search.rs` | `nav6_a_file_is_found_by_its_name_and_enter_opens_it`, `nav6_a_double_shift_opens_search_everywhere`, `nav6_the_tabs_are_switched_with_the_keyboard`, `nav6_the_actions_are_the_ones_of_find_action`, `nav6_the_results_do_not_blink_while_the_user_types`, `nav6_the_tab_of_text_finds_lines` + `nav7_enter_opens_the_place_of_the_match` (аргументы `editor.open-file`); примечание вкладки символов без источника | `nav6_the_symbols_come_from_a_source_of_a_plugin`, `nav6_a_result_runs_a_command_with_its_arguments` — не успел (путь тот же, что у пунктов списков плагинов); `nav7_ui21_find_in_files…`, `nav7_a_wrong_regular_expression_is_told` — окна Find in Files нет; `nav7_what_is_not_saved…` — редактор R3; `nav6_the_list_follows_the_watcher…` — плагин `search`, не окно |
| `crates/app/tests/application/find_in_files.rs` | — | окна Find in Files нет (раздел 7) |
| `crates/app/tests/application/navigation.rs` | `nav7_recent_files_start_with_the_file_before_the_current_one…`, `nav7_typing_filters_recent_files_in_their_order`; слежение за редактором — `nav7_recent_files_follow_the_editor_of_the_person` | `nav7_…gone_from_the_disk…`, `nav7_…is_marked…` — отметка удалённого файла не сделана; 15 тестов Back/Forward и кареток — редактор R3 |
| `crates/app/tests/application/structure.rs` | — | File Structure и окно Structure не сделаны (раздел 7) |
| `crates/app/tests/application/keyboard.rs` | — | Switcher не сделан; вкладки и разделения — R3; окна по клавишам — R1 |
| `crates/app/tests/application/keymap.rs` | — | Проверяют реестр всей сборки, включая плагин редактора (R3: 111 действий без сочетаний); без окна — R6 после слияния |
| `crates/app/tests/application/pick_lists.rs` | `ar4_a_list_says_that_it_loads_and_takes_what_is_typed_meanwhile` и `git4_a_list_opens…and_runs_what_is_chosen` (один тест, посередине), `git4_a_prompt_asks_again_with_what_was_typed_and_why`, `rel1_a_list_and_a_prompt_close_when_their_plugin_goes`; вопрос — `git4_a_question_runs_its_command_only_by_its_button` | список над элементом строки состояния — не сделан; `ui8_…window_of_its_project` — одно окно на этапе |
| `crates/app/tests/builtin/{search,search_scale}.rs` | — | Тесты плагина `search` без окна (на `TestAppContext` GPUI как исполнителе); плагин не менялся; перенос на пул ядра — R6 или следующий этап |
| `crates/ui/src/double_tap/tests.rs` | 8 тестов распознавателя и имён | два — про клавишу-заменитель и `Kbd` GPUI |
| `crates/ui/src/commands/context.rs` | — | предикаты GPUI; условия ядра проверяются напрямую (`Condition::holds`) |
| `crates/ui/src/search/label.rs` | оба | — |
| `crates/ui/src/pick_lists/prompt.rs` | — | выделение имени файла до расширения в поле — не сделано |
| `crates/ui/src/navigation/{structure,symbols}.rs` | — | окно Structure и File Structure не сделаны |

## 6. Снимки и сценарии

| Файл | Что |
| --- | --- |
| `r4-find-action.png`, `r4-find-action-dark.png` | Find Action в светлой теме с пустым запросом и в тёмной с запросом `tool`: подсветка совпадений, сочетания справа, недоступные действия серым |
| `r4-search-everywhere.png`, `r4-search-everywhere-dark.png` | Search Everywhere: вкладка All с группами в светлой, Files с `README.md` и `greet.ts` в тёмной (`--realtime`, плагин `search` отвечает на своих потоках) |
| `r4-recent-files.png` | Recent Files |
| `r4-tool-windows-dark.png` | More Tool Windows в тёмной теме |
| Сценарий `r4-find-action` | ⇧⌘A, набор `more tool`, Enter → More Tool Windows, `term` → строка «Terminal ⌥F12» |
| Сценарий `r4-search-everywhere` (`--realtime`) | два Shift, Tab на Files, `greet` → `greet.ts src` |
| Сценарий `r4-go-to-file` (`--realtime`) | ⇧⌘O, метка `input`, `greet` → `greet.ts`; его же трасса — число `input-to-list` |

Снимки без окна: материал — плоский оттенок; размытие стекла видно по надписи пустого редактора под палитрой.

## 7. Что не сделано и не проверено

| Что | Почему, кто |
| --- | --- |
| Окно Find in Files (`0145`), Open in Find Window, `ui.find-in-files` | Не успел: окно со своим перемещением, предпросмотром и окном Find — отдельная работа. Команды отказывают `ui.no-window`. Следующий шаг этапа или R6 |
| Switcher (⌃Tab), Back и Forward, File Structure, окно Structure, открыть закрытую вкладку | Команды плагина `navigation` `main`; им нужны вкладки и каретки редактора R3 и место символов; следующий этап |
| Вспышка строки прыжка | Шов `editor.open-file` её не даёт; редактор R3 может делать её сам при открытии с местом |
| Список плагина над элементом строки состояния (`PickAnchor::StatusItem`) | Сейчас посередине окна; нужен ключ элемента строки состояния R1 |
| Подпись «Asked by the plugin …» сторонних плагинов | Сторонних плагинов в окне на этапе нет |
| Отметка открытого документа, чей файл удалён, в Recent Files; выделение имени до расширения в поле | Не успел |
| Нажатие мыши между двумя Shift | Rune не отдаёт `on_key` окна событий указателя; нужно, чтобы оболочка (R1) сообщала о нажатиях — сейчас Shift-щелчок, Shift-щелчок подряд откроет Search Everywhere |
| Возврат фокуса после закрытия палитры | Код есть (`Tx::return_focus`), тест отложен до хоста видов R2 (M28) |
| Только в настоящем окне | Настоящий двойной Shift через AppKit (`flagsChanged` → `Key::Modifier`), ввод IME в поле палитры, вид стекла над настоящим содержимым окна и над системным материалом — R6 при приёмке в настоящем окне, снимки `screencapture`. Станция их не делала: без окна проверено всё, что Rune может сыграть |

## 8. Швы и вопросы

- **R6**: в `palettes::place_keys(s, tx)` поставить ключи окон инструментов R2 — `tool_windows::focused_context_keys(s).unwrap_or_else(|| keys::context_keys(tx))` (R2 сообщил функцию 2026-12-22); запустить отложенный тест возврата фокуса; тесты `main` `keymap.rs` — после плагина редактора R3.
- **R1**: нажатия мыши между двумя Shift (раздел 7); ключ элемента строки состояния для списков плагинов.
- **R3**: команда `editor.open-file` с параметрами `path`, `line`, `character` (как в `main`) — палитры берут параметры из реестра; `DocumentStore::set_active` при смене вкладки и каретки — по нему живёт Recent Files; вспышка строки прыжка — на стороне редактора.
- Правки файлов R0: `crates/ui/src/window.rs` (`.modifier_keys()` в `app`), `scripts/benchmark.sh` (число `input-to-list`), конец `crates/ui/src/testing.rs`.
- **Вопрос владельцу 1.** Подтверждение плагина (`dialogs.confirm`) сделано палитрой из двух строк: «Cancel» первой и выделенной, кнопка плагина второй. В `main` это был диалог с кнопками. Оставить так или нужен диалог?

## 9. Прогоны

`CARGO_INCREMENTAL=0 sh scripts/ci.sh` на ветке 2026-12-22 (рядом собирались другие станции): «all steps passed».

| Шаг | Время |
| --- | --- |
| format, clippy, no warnings | 5 + 99 + 41 с |
| tests: 1667 прошли, 9 пропущены (8 — как у R0, 1 — отложенный тест R4) | 419 с (из них прогон 165 с) |
| сборки и clippy без каждого встроенного плагина (AR-1) | 3–94 с каждая |
| headless benchmark: R0 и R4 в порогах, `input-to-list` 16,7 мс | 90 с |
