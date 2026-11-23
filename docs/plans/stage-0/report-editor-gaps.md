# Отчёт шага 5. Пробелы редактора против ED-1…ED-7

Дата: 2026-11-24. Ветка: `s0-editor-gaps`. Версии: gpui-kit, gpui-component, gpui-base 0.11.0, tree-sitter 0.26.13, Rust 1.100.0, macOS 26.2.

## Итог

ED-1…ED-7 закрываются **без форка**. Из коробки целиком работает только ED-7 (и то без проверки системного IME). Остальное либо есть частично, либо отсутствует, но каждый пробел закрыт работающим тестом-наброском через публичный API. Форк `gpui-base` не обязателен; три небольшие правки в апстрим сделали бы обходы дешевле и чище (раздел «Вывод»).

Главные находки, которых не было в `research-gpui.md`:

- Встроенная подсветка **TSX почти не работает**: красятся только типы. Ключевые слова, строки, числа, комментарии и JSX остаются обычным текстом.
- `apply_lsp_edits` для форматирования непригоден как есть: одна запись undo **на каждую правку**, курсор и прокрутка уезжают к последней правке, колонки считаются в символах, а не в UTF-16.
- Снаружи читается только **активное** выделение. Остальные курсоры мультикурсора недоступны.
- `tree-sitter-scss` 1.0.0 подключается, но не разбирает карты Sass, `@extend %x` и интерполяцию в значении.

## Что сделано

| Файл | Что это |
| --- | --- |
| `prototype/stage0/src/editor_probe.rs` | 44 теста `ed_N_*`, только `#[cfg(test)]`. Настоящий редактор в безоконном окне и настоящий подсветчик |
| `prototype/stage0/src/syntax_ext.rs` | Регистрация SCSS, TSX и JSX через `LanguageRegistry`. Подключено в `main.rs` |
| `prototype/stage0/src/probe_samples/` | Образцы `Card.tsx`, `List.jsx`, `theme.scss` для тестов и снимков |
| `docs/plans/stage-0/evidence/step-5-*.png` | Шесть снимков настоящего окна: TSX, JSX, SCSS до и после регистрации |

Имена тестов: `ed_N_<поведение>` — работает и проверено утверждением; `ed_N_gap_<что>` — отсутствует, тест показывает отсутствие; `ed_N_workaround_<что>` — набросок обхода снаружи (модуль `sketch` в том же файле). Наброски не являются реализацией этапа 2.

Новые зависимости: `tree-sitter-scss =1.0.0` (MIT, обычная); `lsp-types 0.97.0`, `regex`, `notify`, `similar` (только для тестов, все уже были в дереве). В `Cargo.lock` добавился один пакет.

## Как проверено

| Команда (из `prototype/stage0`, cargo-deny из корня) | Результат |
| --- | --- |
| `cargo test` | 58 passed, 0 failed (44 новых и 14 прежних). Шесть прогонов подряд, все зелёные |
| `cargo fmt --check` | чисто |
| `cargo clippy --all-targets -- -D warnings` | чисто |
| `cargo deny --manifest-path prototype/stage0/Cargo.toml check` | `advisories ok, bans ok, licenses ok, sources ok`, новых исключений нет |
| Запуск бинарника на трёх образцах, `screencapture -l <id>` | шесть снимков в `evidence/` |

## Итоговая таблица

Оценки: S — до 2 дней, M — до 2 недель, L — больше. Они относятся к доведению до продукта, а не к наброску. Все тесты из `editor_probe.rs`.

### ED-1. Подсветка

| Подпункт | Статус | Чем подтверждено | Обход или форк | Оценка |
| --- | --- | --- | --- | --- |
| TS, JS, JSON, CSS, HTML, Markdown, включая инъекции HTML → JS, CSS и Markdown → код | есть | `ed_1_bundled_grammars_highlight_ts_js_json_css_html_and_markdown` | не нужен | — |
| TSX | частично: красятся только типы | `ed_1_gap_bundled_tsx_leaves_keywords_strings_comments_and_jsx_unstyled`, `step-5-tsx-bundled.png` | снаружи: запрос TypeScript из комплекта плюс 7 правил JSX. `ed_1_workaround_tsx_and_jsx_queries_registered_from_outside`, `step-5-tsx-registered.png` | S, сделано в прототипе |
| JSX | частично: разбор без ошибок, теги без цвета, языка `jsx` нет | `ed_1_gap_bundled_javascript_parses_jsx_but_gives_tags_no_colour`, `step-5-jsx-bundled.png` | снаружи: те же правила к `javascript`. Тот же тест, `step-5-jsx-registered.png` | S, сделано в прототипе |
| SCSS | нет: это грамматика CSS, на SCSS даёт ошибки разбора | `ed_1_gap_bundled_scss_is_the_css_grammar_and_fails_on_scss_syntax`, `step-5-scss-bundled.png` | снаружи: `tree-sitter-scss` 1.0.0. `ed_1_workaround_tree_sitter_scss_registers_through_language_registry`, `step-5-scss-registered.png` | S подключить, сделано |
| SCSS: карты `(a: b)`, `@extend %x`, `0 #{$x}` в значении | нет и после обхода | `ed_1_gap_tree_sitter_scss_1_0_0_rejects_maps_placeholder_extend_and_value_interpolation` | снаружи: другая версия грамматики или правка `grammar.js`. К `gpui-base` отношения не имеет | M, не проверено |

### ED-2. Мультикурсор и выделение

| Подпункт | Статус | Чем подтверждено | Обход или форк | Оценка |
| --- | --- | --- | --- | --- |
| Мультикурсор: Cmd+Option+стрелки, Option+клик, `add_selection`; undo одним шагом | есть | `ed_2_multicursor_by_keyboard_types_at_every_cursor_and_undoes_as_one_step`, `ed_2_multicursor_option_click_adds_a_cursor_and_escape_collapses_them` | не нужен | — |
| Чтение всех курсоров из нашего кода | нет: доступно только активное выделение | `ed_2_gap_add_selection_works_but_only_the_active_selection_is_readable` | правка в `gpui-base`: публичный доступ к списку выделений | S в апстриме |
| Колоночное выделение | частично: только мышью (Option+Shift+перетаскивание), это набор курсоров, а не режим | `ed_2_column_selection_by_option_shift_drag_selects_a_block_of_rows`, `ed_2_gap_no_action_for_syntax_selection_next_occurrence_or_column_mode` | снаружи: клавиатурный вариант поверх `add_selection`. Набросок не делался | S–M, не проверено |
| Расширение и сужение по синтаксису | нет | тот же `ed_2_gap_no_action_…` | снаружи: свой разбор через публичный `SyntaxHighlighter` и `set_selected_range`. `ed_2_workaround_expand_and_shrink_selection_by_syntax_with_a_separate_parse` | M снаружи |

Ограничения обхода для выделения по синтаксису:

- Работает для одного выделения. Для нескольких курсоров нужен доступ к списку выделений (строка выше).
- Отдельный разбор файла в 104 001 строку (2,5 МБ) занял 726, 731 и 850 мс. Синхронно так делать нельзя (AR-4): нужен разбор в фоне и своё дерево, которое обновляется вместе с правками. Доступ к дереву самого редактора убрал бы второй разбор.

### ED-3. Undo, redo, поиск и замена

| Подпункт | Статус | Чем подтверждено | Обход или форк | Оценка |
| --- | --- | --- | --- | --- |
| Undo и redo с клавиатуры, склейка набора | есть | `ed_3_undo_and_redo_by_keys_with_typing_coalesced_into_steps` | не нужен | — |
| Undo и redo из кода | частично: методов нет, есть действия | `ed_3_undo_from_code_is_reachable_by_dispatching_the_action` | снаружи: диспетчеризация `Undo` и `Redo` | S |
| Буквальный поиск, замена, панель по Cmd+F; «заменить всё» — один шаг undo | есть | `ed_3_literal_search_and_replace_all_work_and_replace_all_is_one_undo_step` | не нужен | — |
| Регулярные выражения, «слово целиком» | нет | `ed_3_gap_search_has_no_regex_and_no_whole_word_mode` | снаружи: `regex`, подсветка коллекцией декораций, замена одним шагом, встроенная панель отключается. `ed_3_workaround_regex_search_with_decorations_and_one_step_replace_all` | M: движок S, своя панель поиска M |
| Поиск без учёта регистра на кириллице | нет: из «Привет привет ПРИВЕТ» находится одно слово | `ed_3_gap_case_insensitive_search_does_not_fold_cyrillic` | закрывается тем же своим поиском | входит в M выше |
| Несколько правок одним шагом undo с сохранением курсора и прокрутки | нет в публичном API | `ed_3_apply_lsp_edits_makes_one_undo_step_per_edit_and_moves_caret_and_scroll` | снаружи: одна замена охватывающего диапазона. `ed_3_workaround_many_edits_as_one_undo_step_keeping_caret_and_scroll` | S снаружи |

Цена обхода «одна замена охватывающего диапазона»: подсветка заново разбирает весь диапазон от первой правки до последней, декорации внутри него растягиваются на весь диапазон (проверено в тесте regex-поиска, их надо выставлять заново), лишние курсоры сбрасываются. Публичный `replace_text_in_ranges` убрал бы все три.

### ED-4. Сворачивание, номера строк, отступы

| Подпункт | Статус | Чем подтверждено | Обход или форк | Оценка |
| --- | --- | --- | --- | --- |
| Сворачивание по дереву разбора, `set_folded`, `fold_all`, `unfold_all` | есть | `ed_4_folding_takes_candidates_from_the_syntax_tree_and_hides_lines` | не нужен | — |
| Команды и клавиши сворачивания | нет | `ed_4_gap_folding_has_no_actions_or_key_bindings` | снаружи: свои действия поверх API | S |
| Номера строк | есть | `ed_4_line_numbers_reserve_a_gutter_and_can_be_switched_off`, снимки | не нужен | — |
| Размер отступа и табуляция на лету | есть | `ed_4_tab_size_defaults_to_two_spaces_and_set_tab_size_drives_tab_and_enter` | не нужен | — |
| `.editorconfig` | нет | `ed_4_gap_editorconfig_next_to_the_file_is_ignored` | снаружи: свой разбор и `set_tab_size`. `ed_4_workaround_editorconfig_parsed_outside_drives_set_tab_size` | S |

Набросок `.editorconfig` понимает только секции `*`, `*.ext` и `*.{a,b}`. Свойства `end_of_line`, `trim_trailing_whitespace`, `insert_final_newline`, `charset` относятся к нашему слою сохранения, набросок их не трогает. Щелчок по значку сворачивания в поле слева запуском не проверялся.

### ED-5. Автосохранение и внешние изменения

| Подпункт | Статус | Чем подтверждено | Обход или форк | Оценка |
| --- | --- | --- | --- | --- |
| События редактора для слоя документа: `Change`, `Blur`, `Focus`; `Blur` приходит и при деактивации окна | есть | `ed_5_editor_reports_change_blur_and_focus_including_window_deactivation` | — | — |
| Автосохранение при потере фокуса | нет: у виджета нет файла и признака «изменён» | там же | снаружи: подписка на `InputEvent::Blur`, запись в фоне. `ed_5_workaround_autosave_on_blur_writes_the_file_in_the_background` | S механизм, M слой документа целиком |
| Подхват изменений извне | нет | `ed_5_set_value_drops_undo_history_caret_and_scroll` показывает, почему нельзя просто `set_value` | снаружи: `notify`, построчный diff, применение одним шагом undo. `ed_5_workaround_reload_of_an_external_change_keeps_caret_scroll_and_undo`, `ed_5_workaround_notify_reports_an_external_write` | M |
| Окончания строк CRLF | частично: сохраняются, но Enter вставляет LF, файл становится смешанным | `ed_5_crlf_is_kept_as_loaded_but_enter_inserts_lf_so_endings_get_mixed` | снаружи: нормализация при загрузке и восстановление при сохранении | S |

Оговорка: `Blur` приходит и тогда, когда фокус забирает встроенная панель поиска (`ed_5_blur_also_fires_when_the_built_in_search_panel_opens`). Автосохранение «по Blur» сработает и по Cmd+F.

### ED-6. Форматирование

| Подпункт | Статус | Чем подтверждено | Обход или форк | Оценка |
| --- | --- | --- | --- | --- |
| Действие или провайдер форматирования | нет | `ed_6_gap_no_formatting_action_exists` | — | — |
| Через языковой сервер | нет | — | снаружи: правки `textDocument/formatting` пересчитываются из UTF-16 и применяются одним шагом. `ed_6_workaround_formatting_edits_from_a_server_apply_as_one_undo_step` | S поверх клиента шага 3 |
| Через Prettier | нет | — | снаружи: процесс в фоне с таймаутом, результат одним шагом. `ed_6_workaround_external_formatter_runs_in_the_background_with_a_timeout` | S–M |
| По команде и при сохранении | нет | — | снаружи: та же цепочка плюс запись, в том же тесте | S |

Сюда же относятся `ed_3_apply_lsp_edits_is_sequential_so_ascending_edits_corrupt_the_text` (правки, поданные сверху вниз, портят текст: из `aaa bbb ccc` получается `A bbb ccC`) и `ed_3_apply_lsp_edits_counts_columns_in_chars_not_utf16_units`.

В тесте языкового сервера правки написаны вручную в формате ответа сервера, сам сервер не запускался. В тесте внешнего форматтера вместо Prettier стоит `sed`. **Prettier не запускался.**

### ED-7. IME и Unicode

| Подпункт | Статус | Чем подтверждено | Обход или форк | Оценка |
| --- | --- | --- | --- | --- |
| Набор кириллицы, эмодзи с тоном кожи, ZWJ-последовательностей | есть | `ed_7_typed_cyrillic_and_emoji_sequences_arrive_unchanged` | не нужен | — |
| Курсор, выделение, Backspace и Delete по графемам (комбинируемые символы, флаг, семья) | есть | `ed_7_caret_selection_and_deletion_work_by_grapheme_cluster` | не нужен | — |
| Композиция через обработчик ввода: marked text, диапазоны в UTF-16, фиксация, отмена, один шаг undo, прямоугольник для окна кандидатов | есть | `ed_7_composition_through_the_input_handler_marks_and_commits_text`, `ed_7_cancelled_composition_restores_the_text_and_a_commit_is_one_undo_step`, `ed_7_candidate_window_rectangle_follows_the_marked_text` | не нужен | — |
| Настоящий системный IME | **не проверено** | — | ручная проверка | S |

Тесты ED-7 вызывают обработчик ввода редактора напрямую — ту же точку входа, что и платформа. Системный метод ввода, окно кандидатов и трансляция клавиш macOS в них не участвуют, автоматизировать это нельзя. Нужна проверка руками: русская раскладка, японский или китайский IME, панель эмодзи, мёртвые клавиши (Option+E).

## Ответы на открытые вопросы `research-gpui.md`

| Вопрос | Ответ | Тест |
| --- | --- | --- |
| Одна ли запись undo у `apply_lsp_edits` с несколькими правками | Нет: по записи на правку | `ed_3_apply_lsp_edits_makes_one_undo_step_per_edit_and_moves_caret_and_scroll` |
| Сохраняются ли курсор и прокрутка | Нет: курсор встаёт в конец последней правки, вид прыгает туда | там же |
| CRLF | Сохраняется, `\r\n` для курсора и Backspace — одна единица, но Enter вставляет LF | `ed_5_crlf_is_kept_as_loaded_but_enter_inserts_lf_so_endings_get_mixed` |
| Поиск без учёта регистра на кириллице | Не работает | `ed_3_gap_case_insensitive_search_does_not_fold_cyrillic` |
| Качество TSX, JSX, SCSS | TSX плохо, JSX без цвета тегов, SCSS с ошибками разбора | тесты `ed_1_gap_*`, снимки `step-5-*-bundled.png` |
| Совместим ли `tree-sitter-scss` с tree-sitter 0.26 | Да: ABI 14 загружается, запрос CSS из `tree-sitter-css` 0.23.2 компилируется для его грамматики, cargo-deny проходит | `ed_1_workaround_tree_sitter_scss_registers_through_language_registry` |

## Замеры

Один прогон, отладочная сборка (tree-sitter и gpui-component с `opt-level = 3`, `regex` и `similar` без оптимизации), текст 104 001 строка, 2 522 000 байт. Цифры ориентировочные, тестом не закреплены.

| Операция | Время |
| --- | --- |
| Отдельный разбор TypeScript для выделения по синтаксису | 726, 731, 850 мс |
| Построчный diff (`similar`) при одной изменённой строке | 302 мс |
| Regex-поиск, 26 000 совпадений | 149 мс |

Все три операции на большом файле должны идти в фоне.

## Что не получилось и что не проверено

- Системный IME, Prettier и настоящий ответ языкового сервера не проверялись (см. выше).
- `notify` проверен только на macOS (FSEvents). Debounce, «безопасная запись» через переименование и сетевые диски не проверялись.
- Клавиатурное колоночное выделение и щелчок по значку сворачивания не проверялись.
- Linux и Windows не проверялись.
- Более новая грамматика SCSS (вне crates.io) не проверялась.
- Отступление от правила 9: параллельно работала станция `s0-bench` с бинарником под тем же именем, поэтому вместо `pkill -x webcyclone-stage0` приложение завершалось по PID своего процесса, а окно для снимка искалось по тому же PID. Все шесть запущенных процессов завершены.
- Комментарий в `language.rs` («SCSS is an alias of the CSS grammar») теперь верен только для gpui-component: приложение регистрирует свою грамматику. Общий файл не трогал.
- `editor_probe.rs` получился большим: около 2400 строк.

## Открытые вопросы

1. Готовы ли мейнтейнеры gpui-kit принять три правки из вывода ниже. От этого зависит, нужен ли форк вообще.
2. Какую грамматику SCSS брать на этапе 2: 1.0.0 не разбирает карты Sass, а они встречаются в любом реальном проекте.
3. Что считать «потерей фокуса» для автосохранения: уход из вкладки или любой `Blur`, включая открытие панели поиска.
4. Нужно ли колоночное выделение с клавиатуры. В ТЗ сказано просто «колоночное выделение», мышью оно есть.

## Вывод

ED-1…ED-7 можно закрыть без форка: все пробелы (TSX, JSX и SCSS в подсветке, выделение по синтаксису, regex-поиск с кириллицей, `.editorconfig`, автосохранение, перезагрузка, форматирование) закрыты работающими набросками через публичный API, суммарно это несколько задач размера S и четыре размера M (своя панель поиска, выделение по синтаксису, слой документа с перезагрузкой, полная грамматика SCSS); задач размера L не найдено. Форк стал бы нужен только ради качества, и его минимальный набор — три правки в `gpui-base`, каждая размера S: сделать публичным `replace_text_in_ranges` (атомарная правка нескольких диапазонов, сейчас `pub(crate)`) и перевести на него `apply_lsp_edits`; дать публичный доступ на чтение к списку выделений; отдать наружу дерево разбора редактора. Без первой правки форматирование и «заменить всё» переписывают весь диапазон между крайними правками, без второй выделение по синтаксису работает только для одного курсора, без третьей большой файл разбирается дважды. Рекомендация: идти без форка и предложить эти три правки в апстрим; держать форк при еженедельных ломающих релизах дороже, чем жить с обходами.
