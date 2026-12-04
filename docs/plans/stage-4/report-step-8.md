# Отчёт шага 8 этапа 4: плагины в редакторе

Дата: 2026-12-05. Станция «Плагины в редакторе», ветка `s4-editor`. Запись решения — `docs/decisions/0075-plugins-in-the-editor.md`. Требования: PL-6, PL-7, PL-8, AR-3, AR-4, AR-5, UI-5, REL-1, QA-4.

## 1. Правки контракта, ядра и общих файлов

**Контракт:** не менялся — ни WIT, ни `generated.rs`. В `GUIDE.md` — раздел PL-8 (слияние действий, сдвиг декораций, порядок источников, колонка значков), строка таблицы «Кто что реализует» (шаг 8 — готово), заметка о `TestHost`; строка «Действия всех поставщиков» в `CHANGELOG.md` 0.4.0. Устаревший doc-комментарий `languages.wit` о `code-actions` не исправлен: правка WIT меняет отметку входов модуля-движка в `crates/plugin_host` (шаг 3), который этот шаг не правит; точный текст — `0075`, раздел 5.

**Ядро (`crates/core`):** `Calls::code_actions` теперь возвращает `Vec<Answer<CodeAction>>` всех поставщиков, `ACTIONS_PATIENCE` (500 мс); новый `decorations.rs` — `DecorationsStore`, `SourceDecorations`, `moved_range`, в `CoreServices` поле `decorations`; `TestHost` даёт настоящее хранилище вместо `NotConnected`.

**`ui`:** `role_color(role, theme, roles)` — цвет роли текущей темы (обратное к `apply`).

**Редактор:** `decorations.rs` (`PluginDecorations`: коллекции gpui-kit, значки, фоновое построение), колонка `Column::Decorations` в `gutter::ORDER`, `connect_decorations`, событие `selection-changed` (`Document::tell_selection_later`, `Services::tell_selection`), выделение не меняет `generation`, Problems пишет источник (имя плагина, если у диагностики его нет), действия в списке Alt+Enter — от своих поставщиков, `rope::offsets` пачкой.

**Общие файлы:** `crates/app/src/application.rs` — строка `decorations: Arc::new(services.decorations.clone())` вместо `NotConnected`, строка `connect_decorations` и комментарий; `docs/backlog.md` — три строки в конце. `Cargo.toml`, `Cargo.lock`, `deny.toml`, `scripts/ci.sh`, `architecture.rs` не менялись; новых зависимостей нет.

**Тесты, которые пришлось поправить под новое поведение:** `lsp navigation::nav4_…` (ответ — список с поставщиком у действия), `application vcs::git1_git6_nav8_pl8_the_columns_are_in_their_order` (четыре колонки), `plugin_api stage4_tests::pl8_pl6_…` (декорации хранятся, ошибки `host.not-connected` больше нет).

## 2. Пункт задания → чем проверено

Команды: `cargo nextest run -p webcyclone-core --lib`, `-p webcyclone-editor --test documents -E 'test(/plugins::/)'`, `-p webcyclone-app --test lsp -E 'test(/plugins::/)'`, полный `sh scripts/ci.sh` (результат — раздел 7).

| Пункт задания / требование | Что сделано | Чем проверено (результат) |
| --- | --- | --- |
| 1. Слияние быстрых исправлений (PL-8): все поставщики с `code-actions` языка, сторонний — для всех языков; порядок `0033`; поставщик каждого действия для `resolve-code-action` | `Calls::code_actions` → `Vec<Answer<CodeAction>>`, вопросы всем сразу, устойчивая сортировка | core `call::tests::languages::pl8_the_actions_of_all_the_providers_are_one_list_in_the_order_of_0033` (встроенный и сторонний только с `code-actions`, шесть действий, правка спрошена у стороннего, `Optimize Imports` — у всех) — проходит |
| 1. Медленный или упавший поставщик не задерживает и не роняет остальных (AR-4, REL-1) | `ACTIONS_PATIENCE` после первого непустого ответа, ошибка — ответ только если никто не ответил | core `rel1_ar4_a_failed_or_stuck_provider_does_not_hold_the_actions_of_the_others` (ManualRuntime: до 499 мс ответа нет, на 500 мс — список без зависшего, его вопрос отменён, ошибка упавшего посчитана; все упали — ошибка; никто ничего — пустой список) — проходит |
| 1. Отмена устаревшего запроса | Брошенный запрос отменяет вопросы всех | core `ar4_a_request_for_actions_that_is_dropped_cancels_the_question_of_every_provider` — проходит |
| 1. Одна транзакция и одна отмена (PL-7) | Без изменений: `documents.apply` | app `lsp plugins::pl7_pl8_the_fix_of_a_third_party_plugin_comes_with_the_actions_of_the_server_and_one_undo_takes_it_back` (Alt+Enter: «> Remove console.log», «Extract to function»; Enter; одна отмена возвращает текст), существующий editor `apply::pl7_three_files_…` — проходят |
| 2. Диагностика стороннего плагина для любого файла, версия, снятие с поставщиком | Хранилище уже умело; источник в Problems — имя плагина | app `lsp plugins::pl7_pl8_…` (Problems: «2:1 Console checks(no-console)», после правки — пусто, после отмены — снова), `plugin_api stage4_tests::pl8_pl6_…`, существующие core `diagnostics::tests::*` (снятие поставщика) — проходят |
| 2. Тест «сторонний публикует, пользователь применяет исправление, одна отмена возвращает текст» | — | app `lsp plugins::pl7_pl8_…` — проходит |
| 3. Декорации: все виды, роли темы, предел, устаревшая версия, сдвиг правкой, снятие источника или плагина, порядок источников | `DecorationsStore`, `PluginDecorations`, `role_color` | core `decorations::tests::*` (6 тестов), editor `plugins::pl8_the_decorations_of_a_source_are_shown_moved_and_taken_back`, `pl8_the_decorations_of_several_sources_are_in_the_order_of_the_sources`, `pl8_ar4_the_decorations_are_made_in_the_background_for_the_text_of_now`, ui `ui5_pl8_a_role_has_the_color_that_the_theme_gives_it` (все 63 роли), app `lsp plugins::pl8_the_decorations_of_a_third_party_plugin_are_drawn_and_its_icon_runs_its_command` — проходят |
| 3. Значок на поле: колонка `gutter::ORDER`, подсказка, команда по щелчку; ширина поля | Колонка `Decorations`; ширина меняется при появлении первого источника, не первой декорации | editor `pl8_the_decorations_of_a_source_…` (полоса +14 px с регистрацией источника, без скачка при первой декорации, назад — со снятием), app `vcs::git1_git6_nav8_pl8_the_columns_are_in_their_order`, app `lsp plugins::pl8_…_icon_runs_its_command` (щелчок по нарисованному значку удаляет строку) — проходят |
| 3. Рисование без правки `third_party` | Только публичные коллекции gpui-kit и свой слой поля | `git diff --stat main -- third_party` — пусто; снимки раздела 5 |
| 4. Событие смены выделения (PL-6), склейка, набор не замедляется (AR-4) | `Document::tell_selection_later`, `Services::tell_selection`; склейка — ядро (шаг 2) | editor `plugins::pl6_a_listener_of_the_selection_hears_where_the_user_is` (документ, версия, выделение и каретка в UTF-16, без повтора, версия правки клавиши, слушатель без `selections` не слышит), существующий core `notices::*selection*` (склейка); замер раздела 4 — проходят |
| 5. `NotConnected` для `decorations` заменён | `application.rs`, `TestHost` | мутации M20, M21 (раздел 3) |
| 5. Тестовый плагин стороннего уровня: `console.log` — диагностика с исправлением «удалить», декорация; он же пример снимков | `crates/app/examples/plugin_decorations/console.rs` (подключён в тест `lsp` через `#[path]`) | app `lsp plugins::*`, снимки раздела 5 |
| 5. Снимки всех видов декораций, диагностики и списка исправлений в обеих темах без фокуса | 4 снимка | раздел 5 |
| 6. 10 000 декораций в файле на 100 тысяч строк: публикация и кадр, `--release` | — | раздел 4 |
| 7. Запись решения `0075` | `docs/decisions/0075-plugins-in-the-editor.md` | Чтение |
| QA-4 | Подсказка значка — текст ресурсов плагина; имя плагина в Problems — из ресурсов | core `decorations::tests::qa4_the_tooltip_of_an_icon_is_a_text_of_the_plugin` — проходит |
| AR-1, AR-3, AR-5 | Ядро не зависит от плагинов; сторонний плагин описывает декорации данными, рисует ядро | `ci.sh`: шаги AR-1 (сборка и clippy без каждого встроенного плагина), `policy` — проходят |

## 3. Новые тесты и что они говорят без правки

Мутации — `/private/tmp/…/scratchpad/mut/mutate.py` (вне репозитория): правка кода, прогон теста, восстановление копией с новым временем файла; после прогона `git diff --stat` тот же.

| Тест | Возврат ошибки | Что он говорит |
| --- | --- | --- |
| core `pl8_the_actions_of_all_the_providers_are_one_list_in_the_order_of_0033` | M1: без сортировки; M3: спрашивать только первого | `left: ["Extract to function (a.fixes)", …]` против порядка `0033`; без `Remove console.log (acme.checks.fixes)` |
| core `rel1_ar4_a_failed_or_stuck_provider_does_not_hold_the_actions_of_the_others` | M2: без терпения | паника `the list without the stuck one` |
| core `ar4_a_request_for_actions_that_is_dropped_cancels_the_question_of_every_provider` | M4: `Drop` вопроса не отменяет | `assertion failed: server.dropped.load(…)` |
| core `decorations::pl8_a_source_replaces_what_it_set_and_an_older_version_is_ignored` | M5: старая версия принимается | `left: ("acme.a.marks", Some(1), [9])`, `right: (…, Some(2), [1, 2])` |
| core `decorations::pl8_a_source_that_is_not_there_or_a_file_outside_of_the_project_is_an_error` | M10: неизвестный источник молча принят | паника на `unwrap_err` |
| core `decorations::pl8_removing_the_source_or_its_plugin_takes_back_what_it_set` | M6: снятие ничего не забывает | осталась публикация `acme.b.marks` |
| core `decorations::qa4_the_tooltip_of_an_icon_is_a_text_of_the_plugin` | M7: подсказка не проверяется | паника на `unwrap_err` |
| core `decorations::pl8_a_late_publication_is_moved_through_the_edits_since_its_version` | M8: не сдвигать | `left: [(Some(5), [1, 4])]`, `right: [(Some(7), [4, 7])]` |
| core `decorations::pl8_a_range_moves_with_the_edits_as_in_the_editor` | M9: вставка в начале расширяет | `left: (2:4, 2:10)`, `right: (2:5, 2:10)` |
| ui `ui5_pl8_a_role_has_the_color_that_the_theme_gives_it` | M19: `Warning` → цвет `info` | `assertion … failed: Warning` с двумя цветами |
| editor `plugins::pl6_a_listener_of_the_selection_hears_where_the_user_is` | M11: слать то же место снова | `the editor that got the focus`: место дважды. M12 (слать сразу, без `cx.defer`) **не ловится** — `0075`, раздел 4 |
| editor `plugins::pl8_the_decorations_of_a_source_are_shown_moved_and_taken_back` | M13: колонки нет; M16: правка не двигает значки | `the column comes with the source`: `0px` против `14px`; строка значка 1 против 2 |
| editor `plugins::pl8_the_decorations_of_several_sources_are_in_the_order_of_the_sources` | M15: источники в обратном порядке | `[("text Error", …), ("text Success", …)]` |
| editor `plugins::pl8_ar4_the_decorations_are_made_in_the_background_for_the_text_of_now` | M14: показывать сделанное для старой версии | `left: [("faded", 19..22)]`, `right: [("faded", 20..23)]` |
| app `lsp plugins::pl7_pl8_…_one_undo_takes_it_back` | M17: Problems без имени плагина | `left: Some("2:1")`, `right: Some("2:1 Console checks(no-console)")` |
| app `lsp plugins::pl8_…_its_icon_runs_its_command` | M18: команда значка без аргументов; M20: приложение без хранилища | текст не изменился; `left: []`, `right: ["underline wavy Warning", "ruler Warning"]` |
| app `plugin_api stage4_tests::pl8_pl6_…` (поправлен) | M21: `TestHost` без хранилища | `left: 0`, `right: 1` |
| app `application vcs::git1_git6_nav8_pl8_the_columns_are_in_their_order` (поправлен) | M22: колонки в другом порядке | `[Decorations, Annotations, …]` |
| существующий app `lsp marks::nav8_the_marks_follow_the_folds_and_the_scroll` | M23: выделение увеличивает поколение документов | `left: 0`, `right: 1` — движение каретки переспрашивало значки наследования |

## 4. Числа

Замеры изнутри процесса, `--release`, окно без фокуса (`start`, кадры рисуются вызовом `Window::draw`), `-NSAppSleepDisabled YES`, по два прогона; нагрузка машины 18–74 (рядом станции).

| Что | Без | С | Команда |
| --- | --- | --- | --- |
| Набор 300 клавиш, файл 5000 строк, слушатель с `selections` (PL-6, AR-4): клавиша p50 / p95 / p99 / худшая, мс | 1,55 / 1,68 / 1,82 / 4,59; 1,54 / 1,67 / 1,73 / 5,62 | 1,54 / 1,68 / 1,73 / 2,42; 1,53 / 1,66 / 1,72 / 3,28 | `plugin_decorations typing plain|listening` |
| То же, кадр после клавиши, мс | 1,29 / 1,53 / 1,65 / 1,74; 1,28 / 1,53 / 1,67 / 3,26 | 1,27 / 1,51 / 1,66 / 1,79; 1,26 / 1,52 / 1,71 / 2,73 | то же |
| Событий выделения услышано | 0 | 300 из 300 клавиш | то же |
| 10 000 декораций, 100 000 строк: `decorations.set` | — | 0,03–0,04 мс | `plugin_decorations decorations 10000` |
| От `set` до показа (опрос раз в 1 мс) | — | 9,3–9,4 мс: в фоне 8,2–8,4, главный поток 0,03–0,05 (запрос) + 0,71–0,73 (коллекции) | то же |
| Первый кадр после показа | — | 1,7–1,8 мс | то же |
| Прокрутка 200 кадров по 37 px, кадр p50 / p95 / p99 / худший, мс | 1,54 / 1,79 / 2,27 / 3,08; 1,35 / 1,72 / 1,98 / 3,04 | 1,52 / 1,72 / 1,81 / 2,56; 1,60 / 1,93 / 2,05 / 2,65 | то же |
| Набор 100 клавиш в середине, клавиша p50 / p95 / p99 / худшая, мс | 1,74 / 1,98 / 2,29 / 3,06; 1,68 / 2,04 / 2,13 / 7,35 | 1,88 / 2,11 / 2,21 / 2,68; 1,81 / 2,16 / 2,37 / 2,70 | то же |
| То же, кадр, мс | 1,45 / 1,70 / 1,81 / 1,82; 1,38 / 1,72 / 2,17 / 2,63 | 1,54 / 1,83 / 2,12 / 2,41; 1,42 / 1,70 / 1,94 / 2,11 | то же |

Первый вариант строил декорации на главном потоке: показ 10 000 — 9,0–9,6 мс главного потока на каждую публикацию (8,2 мс — перевод позиций в байты). Перенос в фон — раздел 3 `0075`.

## 5. Снимки

`docs/plans/stage-4/evidence/plugin-decorations-{light,dark}.png` — все виды декораций плагина `console` (волнистое и прямое подчёркивание, зачёркивание с фоном, цвет текста, приглушение, значки на поле, отметки на полосе прокрутки), диагностика и окно Problems с источником «Console checks»; `plugin-fixes-{light,dark}.png` — список Alt+Enter: исправление стороннего плагина и рефакторинг встроенного поставщика примера. Кадры рендерера (`render_to_image`), окно не забирало фокус: `cargo run --release -p webcyclone-app --example plugin_decorations -- pictures <light|dark> <config> <project> docs/plans/stage-4/evidence`.

## 6. Что нужно следующим шагам

- Шаг 12 (примеры SDK): третий пример «диагностика с быстрым исправлением» стоит на `diagnostics.publish` от поставщика только с `code-actions` и пустыми `languages`, `decorations.set` и слиянии действий; образец поведения — `crates/app/examples/plugin_decorations/console.rs`.
- Шаг 5 (разрешения): `decorations.set` — `Own` (свой источник), события выделения — только о файлах, которые плагин может читать (PL-14), — фильтр в `Calls::document_event` не сделан.
- Шаг 9 (языки): декорации и выделение работают для любого языка, язык плагина в редакторе — его.
- Шаг 11 (окно Plugins): ошибки `decorations.set` (`contribution.unknown`, `strings.missing-text`) уже в учёте плагина.

## 7. Новые зависимости и CI

Новых зависимостей нет: `Cargo.toml` и `Cargo.lock` не менялись. `cargo deny check` (до слияния) — `advisories ok, bans ok, licenses ok, sources ok`.

`sh scripts/ci.sh`: до коммита работы — «all steps passed», 2163 теста прошли, 10 пропущены (два прогона, 14 мин 30 с и 14 мин 52 с, нагрузка машины 20–70); первый прогон до того упал на шаге формата нового теста — поправлено `cargo fmt`. После `git merge main` (влита станция движка, конфликтов нет) — «all steps passed», 2192 теста прошли, 10 пропущены, 18 мин 11 с; шаг модуля-движка — «plugin-engine.wasm is built from its sources», `checks::pl17_qa3_the_engine_module_is_built_from_the_current_sources` прошёл (WIT не менялся). Повторов упавших тестов не было.

## 8. Что не сделано и не проверено

- **Doc-комментарий `languages.wit`** о том, что поставщиков спрашивают «пока один не скажет», для `code-actions` устарел и не исправлен: отметка входов модуля-движка (`crates/plugin_host/engine/plugin-engine.inputs`) хранит SHA-256 каждого WIT, правка потребовала бы пересборки модуля в `crates/plugin_host`, который шагу трогать нельзя. Точный текст — `0075`, раздел 5; строка в backlog.
- **Мутация M12** (слать событие выделения сразу, без `cx.defer`) тестом не ловится: в GPUI 0.3.14 событие правки приходит документу раньше уведомления наблюдателя. Отложенная отправка — страховка для путей ввода, порядок которых не проверен: метод ввода (не проверено), правки из кода.
- **Фильтр событий выделения по разрешению на чтение файла** (PL-14) — шаг 5; сейчас слушатель с `selections` слышит о любом активном документе.
- **Не проверено:** подсказка значка при наведении в настоящем окне (тест берёт текст из `PluginDecorations::icons`, щелчок проверен по нарисованным границам значка); вид при переносе строк; снимки — кадры рендерера, не окна на экране (окно не забирало фокус); перевод позиций в документе, где редактор держит `\r` (`rope::offsets` с `has_carriage_returns`): файл с `\r\n` редактор хранит с `\n`, и этот путь тестом не пройден.
- **Числа под нагрузкой** 18–74 (рядом станции): худшие значения шумят.
- Текст после конца строки и между строк — не делались (`0069`, вопрос 9).

## 9. Вопросы владельцу

Три вопроса — в `0075`, раздел 8: `ACTIONS_PATIENCE` 500 мс; колонка значков у всех файлов, пока есть плагин-источник; один значок на строку.
