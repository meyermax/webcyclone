# Этап R, станция R1 «Оболочка»: места окон инструментов, полосы, заголовок, строка состояния, карточки (RU-3, RU-8)

Дата: 2026-12-22. Ветка `r1-shell`, worktree `webcyclone.worktrees/r1-shell`, начата от `rune` (фундамент R0). Решение — `docs/decisions/0156-rune-shell.md`. План — `docs/plans/stage-r.md` (строка R1, «Швы»); изменение 1 (GPUI нет, проверка headless) учтено.

## 1. Итог

- **RU-3 выполнено** в пределах этапа: заголовок, нарисованный окном, со строкой после «светофора» и кнопкой проекта со списком недавних проектов (тот же файл, что у `main`); полосы с кнопками окон реестра в трёх видах, линия перед сторонними, «…»; места слева, справа и внизу (от полосы до полосы) и центр редакторов; размеры мест `main` (280 и 200), край в зазоре тянет место и прячет его у полосы, Stretch/Shrink, Hide Active, Hide All, Jump to Last, Focus Editor, Escape в окне инструмента; острова `0142` обрезкой Rune без накладок по углам; мягкое свечение карточки с фокусом пружиной без скачка; подложка — материал `Sidebar` с оттенком слоем и `ColorScheme` по теме (фундамент R0, закрыт тестами).
- **RU-8 выполнено**: строка состояния из `StatusItems` (стороны и порядки, элементы редактора — шов для R3), индикатор операций `0115` с отрезком на петле рендерера, список операций с Stop; занятость — `El::looping`, окно без занятости не рисует ни кадра; карточки уведомлений над строкой состояния справа — текст, кнопка-команда, крестик, повторный `show` меняет ту же карточку, информирующее прячется само через 10 с с паузой под указателем, вход и выход пружиной; карточки сообщений окна и отказа записи.
- **Проверка headless (RU-9 своей поверхности)**: 46 тестов модуля `crates/ui/src/shell` и 8 тестов `crates/app/tests/shell`, `shell_refusal` на `rune::Runtime`, 4 сквозных сценария `r1-*` с эталонами дерева доступности, бенчмарк `scripts/benchmark/r1.txt` в `ci.sh`, мутации — раздел 5, снимки обеих тем и настоящего окна — раздел 7.

## 2. Что сделано

| Где | Что |
| --- | --- |
| `crates/ui/src/shell/places.rs` | Модель мест без Rune по правилам `main` (`0090`): окна сторон в порядке реестра, окно впереди, показано ли место, размер, фокус, последнее окно с фокусом, известные окна (100), места без окон, вернувшееся за 5 с окно, `place_states`/`restore` (для файла сессии следующего этапа) |
| `shell/frame.rs` | Подложка, тело, острова, края `edge-*` (тянутся, курсор, прячут место у полосы), свечение `<карточка>-glow` |
| `shell/stripes.rs` | Кнопки окон: три вида, `checked` для читалки, подсказка «Название  ⌘1», «…», линия, что не помещается (`hidden`) |
| `shell/title_bar.rs`, `shell/recent.rs` | Заголовок, кнопка проекта, список (Open…, этот проект, недавние), запись проекта первым в `recent-projects.toml` |
| `shell/status_bar.rs` | Элементы плагинов и редактора (`DocumentStatus` ставит R3), индикатор операций, список, Stop |
| `shell/cards.rs` | Карточки уведомлений, «не используется», ошибок команд, отказа записи; таймер по часам окна |
| `shell/icons.rs` | Картинки значков контракта (`0143`) для Rune |
| `shell/mod.rs` | Подписки на ядро (реестр, элементы, уведомления, операции, отказ записи), команды окна R1, клавиши, буфер обмена Rune, сцены `r1-hidden`, `r1-busy`, `r1-busy-dark`, `r1-cards`, `r1-cards-dark`, `r1-project-list`, `r1-card` |
| Общие файлы | `look.rs`, `messages.rs` (`set_on_screen`), `project.rs` (`Project::user`), `testing.rs` (помощники в конце), `ui/Cargo.toml` (`toml`), `locales/en.toml`, `crates/app/tests/support/mod.rs` (`sample_copy`), `crates/app/tests/scenarios/main.rs` (копия образца), `crates/app/tests/startup/main.rs` (тест R0 ждал имя кнопки проекта заглушки «sample», теперь — подпись `main` «Project sample: …»), эталоны R0 `scenario-r0-window*.txt` перезаписаны (в них оболочка R1) — решение `0156`, раздел 9. Швы R0 сохранены: `Shell::shown`, `Shell::messages` (сообщения окна, последние 32), элемент `project-button` в окне без проекта |

Швы для других станций (R6 сводит при слиянии):

- **R2**: `s.shell.shown` остаётся и держится в шаге с местами; фокус и последнее окно — `s.shell.places` (`has_focus`, `last`, `focus`); `content(s, cx, id)` кладётся в карточку места целиком. R2 сделал свой `tool_windows/icons.rs` — два модуля значков свести в один (R2 предупреждён, переписка 2026-12-21).
- **R3**: элементы редактора в строке состояния — поле `s.shell.status.document`; фокус редакторов — ключ `island-editors` (карточка фокусируемая; поле ввода R3 внутри неё получит фокус от `Tx::focus` R3, если R3 захочет).
- **R4**: «…» запускает `ui.more-tool-windows`; кнопки, не поместившиеся на полосу, — `stripes::hidden(s, height)`.

## 3. Тесты `main` своей поверхности: перенесено и нет

Каталог тестов `main` из «Швов» (раздел 7, строка R1). «→» — тест ветки, который держит то же требование.

| Тест `main` | Здесь |
| --- | --- |
| `shell/islands.rs`: `ui16_the_bottom_place_spans_…`, `ui16_every_card_has_its_four_corners_rounded`, `ui19_a_line_parts_…`, `ui19_a_column_keeps_…` | → `ru3_ui16_ui2_the_places_lie_around_the_editors_with_their_bands_and_gaps`, `ru3_ui16_every_card_is_clipped_to_its_rounded_corners` (вместо четырёх накладок — обрезка), `ru3_ui2_ui19_every_window_has_a_button_at_its_edge_and_a_line_parts_third_party_ones`, `ru3_ui19_a_column_keeps_the_buttons_it_has_room_for` (те же числа 184/183, 189/188, 48, 84) |
| `islands.rs`: `ui19_buttons_a_column_has_no_room_for_are_in_the_list_only` | Частично: `stripes::hidden` в `ru3_ui19_…`; окно 1000×320 headless-рантайм не меняет (размер задан при создании), список «…» — палитра R4 |
| `islands.rs`: `ui19_more_lists_every_tool_window…`; `ui17_the_interface_has_inter_at_13` | R4 (палитра); шрифт — R0, заголовок окна — R2 |
| `shell/look.rs`: `ui14_the_columns_have_square_buttons…` | → `ru3_ui14_the_stripes_have_square_buttons_with_big_icons_apart`; строки, плашки, значки ячеек — R2 |
| `shell/stripes.rs`: `ui2_every_tool_window_has_a_button…`, `ui2_a_button_runs_the_command…`, `ui2_the_tooltip…`, `ui2_a_window_that_is_not_open_at_start…`, `ui2_escape_in_a_tool_window…`, `ui2_the_keys_make_a_place…`, `ui2_the_edge_of_a_place…` | → `ru3_ui2_ui19_…`, `ru3_ui2_ui18_every_built_in_window_has_its_button_with_its_icon` (app), `ru3_ui2_a_button_runs_the_command_of_its_window`, `ru3_ui2_the_tooltip_…`, `ru3_ui2_a_place_has_the_windows_of_its_side…`, `ru3_ui2_show_brings_…`, `ru3_ui2_escape_…`, `ru3_ui2_the_keys_make_a_place_bigger_and_smaller` + `ru3_ui2_the_keys_stretch_…`, `ru3_ui2_the_edge_of_a_place_is_dragged_to_resize_it` + `ru3_ui2_the_edge_drags_…`; `pl9_a_tree_node…` — R2 |
| `shell/status_bar.rs`: `ui7_the_items_of_plugins…`, `pl9_notifications_are_shown…`, `pl9_what_only_informs…` | → `ru8_ui7_the_items_of_the_status_bar_are_on_their_sides_by_their_order`, `ru8_pl9_notifications_are_cards_with_buttons_that_run_commands`, `ru8_pl9_what_only_informs_hides_by_itself_unless_the_pointer_is_over_it` |
| `status_bar.rs`: `ui7_the_status_bar_shows_the_caret…`, `…counts_again_only…`, `…follows_the_current_tab` | Текст каретки → `ru8_ui7_the_caret_says_…`; откуда документ, пересчёт и вкладки — R3 (шов `document`) |
| `shell/messages.rs`: три теста REL-1 | → `ru8_rel1_what_is_not_used_is_one_card_and_a_failed_command_another`; `application/not_true.rs` — отзыв ошибок там же (`withdraw`) |
| `shell/operations.rs`: `ui10_a_longer_one…`, `ui10_several…`, `ui10_the_list…`, `ui10_the_stop_button…` | → `ru8_ui10_the_operations_are_the_indicator_and_its_list`, `ru8_ui10_the_list_says_what_an_operation_does_and_whose_it_is` |
| `operations.rs`: `ui10_an_operation_shorter_than_the_threshold…`; `ui10_the_list_is_used_with_the_keys` | Порог 500 мс — правило ядра (`Operations::shown`), окно рисует, что ядро даёт; клавиши в списке (Tab до Stop, Enter) — не перенесено, кнопка Stop сейчас не в порядке Tab (раздел 8) |
| `shell/themes.rs`: `ui5_what_the_system_draws_follows_the_theme`; `ui11_the_button_with_the_focus_has_the_accent…`, `ui14_the_plates_and_the_shown_button…` | → R0 `ru3_the_window_asks_the_appearance_of_its_theme`; `ru3_ui11_the_button_of_a_window_has_three_looks`; плашки строк — R2; остальное (`ui.select-theme`, отображение ролей) — R0/`view-api` и плагин `ui` |
| `shell/title.rs`: `ui11_the_button_of_a_window_has_three_looks`, `ui11_hide_closes_the_place_and_the_button_brings_the_window_back…`, `ui11_every_window_of_a_side_is_reached…` | → `ru3_ui11_…`, `ru3_ui2_the_commands_of_the_places_hide_show_and_bring_back` и модель; клавиши окон — R4; заголовок места, «—», его значки — R2 |
| `shell/tool_windows.rs` (места): размещение, появление и уход с плагином, toggle с фокусом, показ без фокуса, Hide мышью, край, окно позади, `open-at-start` первого появления, места, положенные назад | → `ru3_ui16_ui2_…`, `ru3_ar1_the_places_follow_the_tool_windows_of_the_registry`, `ru3_ui11_toggle_…`, `ru3_ui2_show_brings_…`, `ru3_ui2_a_button_runs_…`, `ru3_ui2_the_edge_…`, `ru3_a_window_that_comes_again_finds_its_place_as_the_person_left_it`, `ru3_a_window_that_comes_back_soon_is_shown_again`, `ru3_rel3_places_are_put_back_as_far_as_their_windows_are_there`; `pl9_a_hidden_window_is_not_asked` — R2; `ui2_panels_are_not_dragged`, `ui4_a_panel_does_not_fill_the_window` — перетаскивания окон и Zoom в Rune-окне нет вовсе |
| `shell/responsiveness.rs`, `shell/tabs.rs` | Содержимое окон (R2), вкладки (R3) |
| `application/interface.rs`: `ui4_a_place_that_a_button_hides…` | → `ru3_ui2_a_button_runs_…` (кнопка = команда через раннер); меню `ui4_no_menu…` — R4 и следующий этап |
| `application/project_switcher.rs`: `ui9_the_button_has_the_name…` (имя), `ui9_a_click_on_the_button_opens_the_list_and_escape_closes_it` | → `ru3_ui9_the_button_of_the_project_opens_its_list_of_recent_projects`; несколько открытых проектов, ветки, поиск, бейджи — следующий этап |
| `application/refused.rs`: `rel1_the_window_says_once…` | → `ru8_rel1_the_refusal_of_the_system_to_write_is_one_card_until_a_write_works`; остальные — ядро (повторы записи, доверие), закрытие проекта, выход — следующий этап |
| `builtin/themes.rs`: `ui5_there_is_a_light_and_a_dark_theme`, `ui5_a_theme_has_one_opaque_color…`, `ui5_the_appearance_is_what_the_colors_are`, `ui5_text_stands_out…`, `ui11_the_button_with_the_focus_stands_out…`, `ui14_the_shown_button…`, `ui5_the_contrast_is_the_one_of_wcag` | → `crates/app/tests/shell/themes.rs` (те же четыре, текст тот же) и `crates/app/tests/shell/main.rs`; `git3_…diff`, `ui18_ui19_…icons…`, `ui18_nav8_…`, `ui12_…scheme`, команды тем — не перенесены: дифф и значки по пикселям — R2/R3, команды — плагин тем, его тесты в крейте |
| `application/{window_events,project_window,visible,finishing}.rs`, `themes.rs` (цвета кода) | API управления, закрытие проекта — следующий этап; окно Project — R2; цвета кода — R3 |
| Тесты модулей `crates/ui/src`: `main_window_options…` (заголовок окна macOS), `file_statuses` | Окно macOS — R6 в настоящем окне; статусы файлов в деревьях — R2 |
| `crates/ui/src/icons/tests.rs` (не в списке «Швов», значки — R1 по `0143`) | → `crates/ui/src/shell/icons/tests.rs`: шесть тестов; проверка контраста картинок по пикселям (`seen`) — не перенесена |

## 4. Тесты станции

`crates/ui/src/shell` (46): модель мест (12), значки (6), вид оболочки (26, в т. ч. три R0), список недавних (1), константы размеров (1). `crates/app/tests/shell_refusal` (1): карточка отказа записи — отдельным бинарником, потому что отказ — состояние процесса (под `cargo test` в общем бинарнике он мешал соседним тестам; в `ci.sh` nextest и так даёт процесс на тест). `crates/app/tests/shell` (7): кнопки встроенных окон со значками, контраст полос и карточек в обеих темах, четыре теста тем `main`, WCAG. `crates/app/tests/scenarios`: `r1-hide-and-show` (`--realtime`: нажатие кнопки Project показывает с фокусом, второе прячет — через ядро), `r1-project-list`, `r1-cards-dark` (сцена), `r1-busy` (сцена); эталоны `crates/app/tests/golden/scenario-r1-*.txt`. Трижды подряд — без расхождений.

## 5. Мутации

Скрипт: одна правка в одном месте, тест, который держит утверждение, должен упасть; файл возвращён из копии с новым временем.

| № | Файл | Мутация | Тест | Итог |
| --- | --- | --- | --- | --- |
| 0 | `places.rs` | toggle прячет показанное окно и без фокуса | `ru3_ui11_toggle_…` | упал |
| 1 | `places.rs` | Hide All не открывает спрятанные им места | `ru3_ui2_hide_all_…` | упал |
| 2 | `places.rs` | новое окно открывает место всегда, не по `open-at-start` | `ru3_ui2_a_place_has_…` | упал |
| 3 | `places.rs` | Stretch не ограничен комнатой редакторов | `ru3_ui2_the_keys_stretch_…` | упал |
| 4 | `places.rs` | вернувшееся за 5 с окно не показывается снова | `ru3_a_window_that_comes_back_soon_…` | упал (первая правка не собралась — переделана) |
| 5 | `places.rs` | окно, которое было, открывает место всегда | `ru3_a_window_that_comes_again_…` | упал |
| 6 | `places.rs` | `restore` выносит вперёд окно другой стороны | `ru3_rel3_places_…` | упал |
| 7 | `frame.rs` | кольцо акцента у карточки с фокусом — 0 | `ru3_the_glow_…` | упал |
| 8 | `mod.rs` | команды окна применяются без анимации (`Tx::instant`) | `ru3_the_glow_…` (скачок свечения) | упал |
| 9 | `frame.rs` | край, отпущенный у полосы, не прячет место | `ru3_ui2_the_edge_of_a_place_…` | упал |
| 10 | `frame.rs` | нижнее место без полосы в ползазора | `ru3_ui16_ui2_the_places_lie_…` | упал |
| 11 | `frame.rs` | карточка не обрезается (`clip_rounded`) | `ru3_ui16_every_card_is_clipped_…` | упал |
| 12 | `stripes.rs` | встроенные окна не идут прежде сторонних | `ru3_ui2_ui19_every_window_…` | упал |
| 13 | `stripes.rs` | нет линии перед сторонними | `ru3_ui2_ui19_every_window_…` | упал |
| 14 | `stripes.rs` | показанная кнопка без фона | `ru3_ui11_the_button_of_a_window_…` | упал |
| 15 | `stripes.rs` | кнопки полосы забирают фокус (без `preserve_focus_on_press`) | `ru3_ui2_a_button_runs_…` (второе нажатие показывает вместо «спрятать») | упал |
| 16 | `stripes.rs` | нехватка высоты снимает и верхние кнопки вместе с нижними | `ru3_ui19_a_column_keeps_…` | упал |
| 17 | `stripes.rs` | подсказка с одним пробелом | `ru3_ui2_the_tooltip_…` | упал |
| 18 | `stripes.rs` | полоса без отступа 4 сверху | `ru3_ui14_the_stripes_…` | упал |
| 19 | `status_bar.rs` | правые элементы не от края | `ru8_ui7_the_items_…` | упал |
| 20 | `status_bar.rs` | метка занятого элемента без петли | `ru8_ui7_the_items_…` (`animating`) | упал |
| 21 | `status_bar.rs` | нет текста «(1 char)» | `ru8_ui7_the_caret_…` | упал |
| 22 | `status_bar.rs` | нет «+N» других операций | `ru8_ui10_the_operations_…` | упал |
| 23 | `status_bar.rs` | строка остановленной операции не уходит сразу | `ru8_ui10_the_operations_…` | упал |
| 24 | `status_bar.rs` | в списке нет «чья» операция | `ru8_ui10_the_list_says_…` | упал |
| 25 | `cards.rs` | указатель не останавливает время карточки | `ru8_pl9_what_only_informs_…` | упал |
| 26 | `cards.rs` | ошибки «не используется» не по очереди сообщений | `ru8_rel1_what_is_not_used_…` | упал |
| 27 | `cards.rs` | закрытая карточка не сбрасывает «что видит человек» | `ru8_rel1_what_is_not_used_…` | упал |
| 28 | `cards.rs` | карточка без своей пружины входа | `ru8_pl9_notifications_are_cards_…` | **выжила** в первом прогоне: стандартный переход Rune тоже проявляет; тест проверяет теперь сдвиг справа — упал |
| 29 | `cards.rs` | кнопка уведомления не прячет его | `ru8_pl9_notifications_are_cards_…` | упал |
| 30 | `cards.rs` | та же ошибка команды — вторая карточка | `ru8_rel1_what_is_not_used_…` | упал |
| 31 | `title_bar.rs` | список открывается без фокуса | `ru3_ui9_the_button_…` | упал |
| 32 | `title_bar.rs` | недавний проект не открывается | `ru3_ui9_the_button_…` | упал |
| 33 | `recent.rs` | открытый проект в конец списка | `ru3_ui8_the_recent_projects_…` | упал |
| 34 | `mod.rs` | Escape в окне инструмента не отдаёт фокус | `ru3_ui2_escape_…` | упал |
| 35 | `mod.rs` | места не следуют реестру | `ru3_ar1_the_places_follow_…` | упал |
| 36 | `mod.rs` | чтение буфера отвечает «пусто» | `ru3_a_plugin_writes_and_reads_…` | упал |
| 37 | `mod.rs` | отказ записи не доходит до карточки | `ru8_rel1_the_refusal_…` (повторена после переноса теста в `shell_refusal`) | упал |
| 38 | `mod.rs` | Hide Active ничего не делает | `ru3_ui2_the_commands_…` | упал |
| 39 | `mod.rs` | Stretch/Shrink ничего не делают | `ru3_ui2_the_keys_make_…` | упал |
| 40 | `icons.rs` | картинка «@20x20» только больше 20 pt | `ru3_ui18_a_window_on_a_stripe_…` | упал |
| 41 | `icons.rs` | маска без `icon_one_color` | `ru3_ui11_a_mask_…` | **выжила**: дерево элементов Rune не говорит, как нарисован значок (цвет элемента тот же); проверено глазами на `r1-glow-*.png` — значок Project белый на акценте |
| 42 | `icons.rs` | TSX — картинка TypeScript | `ru3_ui18_the_type_…` | упал |
| 43 | `icons.rs` | тело SVG с первой строкой-комментарием | `ru3_ui18_every_icon_…` | упал |
| 44 | `look.rs` | боковое место 272 вместо 280 | `ru3_the_places_keep_the_sizes_of_main` (в первом прогоне направлена на тест раскладки, который берёт число из `look`, — выжила) | упал |

Итог: 44 из 45 упали, одна выжила с объяснением (№41). Тесты R0, которые станция не меняла по смыслу (`ru3_the_underlay_…`, `ru3_the_window_asks_…`, `ru2_a_window_without_a_project_…`), — с мутациями R0.

## 6. Числа (headless-бенчмарк, release, `scripts/benchmark/r1.txt`)

2026-12-22, нагрузка машины 60–96 (соседние станции собирают):

| Сцена | Число | Получено | Предел |
| --- | --- | --- | --- |
| `default`, `dark` (R0) | кадров в движении | 0 | 0 |
| `r1-hidden` (все места спрятаны) | кадров в движении / CPU p95 | 0 / 0,70 мс | 0 / 2 |
| `r1-busy`, `r1-busy-dark` (занятый элемент и операция) | CPU кадра p95 | 0,55 / 0,40 мс (p50 0,18–0,31) | 4 |
| `r1-cards-dark` (три карточки) | кадров в движении | 0 | 0 |
| `r1-card` (карточка приходит из ядра и закрывается крестиком, `--realtime`) | кадров в движении за 120 | 17 | 60 |

Первый прогон нашёл ошибку: окно в покое рисовало 42 кадра — приход данных ядра (элемент git, список недавних) шёл с `Tx::animated()`. Теперь пружиной двигаются только места и карточки, строка состояния и заголовок принимают данные сразу; покой снова 0. Под нагрузкой 96 p95 `default` R0 один раз дал 2,2 мс при пределе 2 (p50 0,23) — это шум машины, повтор — 0,27.

## 7. Снимки (свидетельства, не эталон)

`docs/plans/stage-r/evidence/`, release, без окна (`--snap`, материал — плоский оттенок):

| Файл | Что |
| --- | --- |
| *Девять из этих снимков переснял этап S (`docs/decisions/0171`)* | Вместо `r1-window-dark`, `r1-busy-*`, `r1-cards-*`, `r1-hidden-*`, `r1-project-list-light` и `r1-glow-dark` здесь лежало окно по умолчанию: имя сцены ушло в Rune одним аргументом с `--scene`. `r1-glow-dark` снят на сборке этапа S, поэтому в нём есть дерево и значки, которых у R1 не было |
| `r1-window-light.png`, `r1-window-dark.png` | Окно с образцом: полосы со значками, место Project, острова |
| `r1-glow-light.png`, `r1-glow-dark.png` | Нажатие в место Project: свечение карточки, кнопка в виде «с фокусом» (акцент) |
| `r1-busy-light.png`, `r1-busy-dark.png` | Занятый элемент и индикатор операции с отрезком |
| `r1-cards-light.png`, `r1-cards-dark.png` | Карточки: «не используется», уведомление стороннего плагина с кнопками, информирующее |
| `r1-project-list-light.png`, `r1-project-list-dark.png` | Список кнопки проекта |
| `r1-hidden-light.png`, `r1-hidden-dark.png` | Все места спрятаны |

Настоящее окно macOS (`screencapture -l` по номеру окна процесса, release, временная конфигурация):

| Файл | Что видно |
| --- | --- |
| `r1-real-window-light.png`, `r1-real-window-dark.png` | Заголовок нарисован окном, «светофор» поверх него, кнопка проекта начинается после «светофора» (`Cx::chrome_insets`, headless его не показывает); оформление окна светлое и тёмное по теме из настроек; подложка — материал с оттенком |

## 8. Прогон `ci.sh`

`WEBCYCLONE_TEST_RUST_TOOLCHAIN=…/rust-1.100.0-aarch64-apple-darwin CARGO_INCREMENTAL=0 caffeinate -i sh scripts/ci.sh` на коде итогового коммита, 2026-12-22, нагрузка машины 47–56: **все шаги прошли**. Тесты workspace (nextest) — 1664 прошли, 8 пропущены (как у R0: сеть и настоящий сервер языка); тесты — 242 с, модули грамматик — 161 с, сборка и clippy без каждого встроенного плагина — 3–34 с каждая, headless-бенчмарк — 21 с (числа — раздел 6: покой 0 кадров, занятость p95 0,15–0,19 мс). Два первых прогона упали на своём: clippy — тест R0 `startup` читал поле `Shell::messages` (возвращено как шов R0), формат — новый файл теста.

## 9. Что не сделано и что не проверено

- **Размытие материала над пёстрым фоном** (оставлено R0 для R1): снимки настоящего окна сделаны над ровным фоном рабочего стола — видно, что подложка прозрачная и тонирована, но не то, что она размывает пёстрое. Проверить с пёстрым окном позади — R6.
- **Место, память размеров между запусками**: модель отдаёт и принимает `PlaceState` как `main`, но файла сессии в ветке нет — восстановление проектов в следующем этапе.
- **Кнопка Stop в списке операций** нажимается мышью; порядок Tab до неё (тест `main` `ui10_the_list_is_used_with_the_keys`) не проверен.
- **Переключатель проектов `main`** (несколько окон, ветки, поиск по списку, бейджи) — следующий этап; в ветке — список недавних этого процесса.
- **Списки выбора плагинов над элементом строки состояния** (GIT-4) — R4.
- **Rune `--snap`** анкерованного слоя (список кнопки проекта) несколько раз выходил без слоя, хотя `--tree` того же запуска его содержит (`opacity` 1, прямоугольник под кнопкой); со `--settle` и `--at 1` — со слоем. Снимки отобраны глазами; причина не найдена — возможно, ошибка снимка Rune. В тестах и эталонах дерева это не участвует.
- Контраст показанной кнопки полосы с подложкой в светлой теме — 1,18 (правило `main` 1,2 сравнивало с полосой вкладок, с ней 1,21) — вопрос 2.

## 10. Вопросы владельцу

1. **Значки состояний плагина без Lucide.** «Спит», «выключен», «заморожен» в `main` рисовались значками Lucide из gpui-kit-assets; в ветке их нет. Сейчас — штекер эталона в цвете состояния (синий, серый, бирюзовый), занятость — петля рендерера. Варианты: (а) так и оставить (рекомендую до окна Plugins следующего этапа); (б) взять значки Rune (`rune-theme-opencode`, MIT, другой рисунок); (в) нарисовать свои, как типы файлов TSX/JSX/SCSS.
2. **Показанная кнопка полосы в светлой теме** отличается от подложки на 1,18 (меньше 1,2). Варианты: (а) правило как в `main` — к полосе вкладок (рекомендую: так тест и перенесён); (б) потемнить `row-selected-background` светлой темы; (в) сравнивать с подложкой с поправкой на оттенок материала.
3. **Путь проекта в окне.** В `main` подсказка кнопки проекта была полным путём, строки списка — «имя — путь (this window)». Здесь пути в окне нет: дерево доступности — текстовый эталон сценариев, путь делал бы его зависимым от папки checkout. Варианты: (а) так оставить (рекомендую на этап R); (б) вернуть путь и вырезать подсказки (`description`) из текстов эталонов; (в) показывать путь с `~` и класть образец сценариев в каталог с постоянным путём.
4. **Недавний проект открывается в этом же окне** (одно окно на процесс в этапе R). Варианты: (а) так (рекомендую до этапа нескольких окон); (б) новый процесс `webcyclone <путь>`.
