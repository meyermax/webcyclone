# Отчёт шага 7. Навигация и правки через сервер

Дата: 2026-11-26. Ветка `s2-lsp`. Требования: NAV-3, NAV-4, NAV-5, NAV-6, NAV-7, ED-6, PL-5, AR-1, AR-3, AR-4, UI-1, QA-4. Решения и причины: `docs/decisions/0033-lsp-navigation-and-edits.md`.

## Итог

Через сервер TypeScript 7 в редакторе работают:

- переходы к объявлению, реализации и типу — командой, Cmd+щелчком и из меню редактора; несколько мест — список у каретки; каждый переход записан в историю шага 9;
- Find Usages с окном Find, Show Usages списком;
- переименование с полем у каретки, правками во всех файлах, в том числе неоткрытых, и отменой;
- быстрые исправления по Alt+Enter, Optimize Imports;
- диагностика по запросу с подчёркиваниями, бледными «не используется» и зачёркнутыми «устарело», переходом по ошибкам и окном Problems;
- форматирование: Prettier доверенного проекта или сервер, командой и при сохранении (настройка, по умолчанию выключено);
- символы документа (File Structure и окно Structure шага 9) и проекта (Search Everywhere), в том числе до первого открытого файла и в монорепозитории.

Приёмочный сценарий этапа проходит в безоконном приложении против настоящего `tsc --lsp` 7.0.2 клавишами раскладки по умолчанию и кончается сборкой проекта `tsc` с кодом 0. Ни один шаг сценария не упёрся в шаги 4, 9 или 10: все три к концу шага уже были в `main`. Контракт и форк не менялись.

## Слияние с `main`

| Когда | Что пришло | Конфликты и как решены |
| --- | --- | --- |
| В начале шага | Шаг 6 (`f75f87c`) | Перемотка, конфликтов нет |
| Перед последним коммитом | Шаги 4, 9 и 10 с исправлениями (до `3f9bb76`) | Ниже |

Конфликты последнего слияния (11 файлов):

| Файл | Как решён |
| --- | --- |
| `crates/editor/src/language.rs` | `main` перенёс `language_of` в ядро (`0029`); оставлены модули и экспорт шага 7 без своей копии `language_of` |
| `crates/editor/src/tabs.rs` | Команды `main` (с аргументами, Close Other Tabs); Save и Save All по-прежнему передают окно в `language::save` |
| `crates/editor/locales/en.toml` | Обе части: `[tools]`, `[windows]` шага 7 и `[quit]` шага 10 |
| `crates/core/keymaps/default-*.toml` | Обе части; повторов сочетаний нет (проверено скриптом и тестом раскладки) |
| `crates/core/src/keymap/tests.rs` | Списки команд и сочетаний обоих; принятые занятости — один список: две шага 9 (Ctrl+Alt+←/→ на Linux) и три шага 7 |
| `docs/plans/stage-2/keymap-pending.toml` | Файл `main` без 14 записей шага 7: осталось 12 |
| `crates/app/tests/application/keymap.rs` | Один список `ACCEPTED_CLASHES` на пять занятостей; порог ожидающих — 12 |
| `crates/app/tests/application/startup.rs` | Заголовки действий ядра обоих |
| `crates/app/tests/application/find_action.rs`, `support.rs` | Сторона `main`; поле `tools` в `State` осталось |

Что изменилось у меня из-за пришедшего:

| Пришло | Что сделано |
| --- | --- |
| Шаг 4: команда `editor.find` с заголовком «Find» | Окно Find переименовано в `editor.find-results`, его команда — «Find Tool Window»: иначе тест «два действия с одним заголовком» (`scenario.rs`) и Find Action их не различают. В полосе окно подписано «Find» |
| Шаг 4: меню редактора с группами 10, 30, 40, 50, 60 | Пункты шага 7 поставлены среди них (0, 20, 40, 70), как в эталоне; тест `tools::pl5_…` правым щелчком |
| Шаг 9: история мест | Пустая точка `record_jump` убрана: `editor.open-file` с местом сам отмечает прыжок (`0032`). Тест: Back и Forward после перехода в другой файл и после короткого перехода в том же |
| Шаг 9: File Structure и окно Structure спрашивают `document-symbols` | Сценарий из его отчёта — тест на настоящем сервере `acceptance::nav6_nav7_…` |
| Шаг 9: тесты «без поставщика» | Теперь TypeScript даёт плагин `lsp`: три теста `structure.rs` снимают его; первый сначала проверяет его сообщение без сервера |
| Шаг 10: `editor.open-file` ставит каретку в начало места (`commands.wit`) | Ожидания тестов: каретка в начале имени |
| Шаг 10: дерево рисует `expanded`, `detail`, `matches`, `icon` | Тесты больше не раскрывают узлы клавиатурой и проверяют подробности строк; снимки окон пересняты |

## Что сделано

| Пункт задания | Где | Коротко |
| --- | --- | --- |
| 1. Переходы (NAV-3) | `navigation.rs` плагина; `tools.rs` редактора | `definition`, `implementation`, `typeDefinition` → имя объявления; одно место — переход, несколько — список у каретки с выбором клавиатурой; Cmd+щелчок через поставщика определений gpui-kit и перехват `show_document`; файл вне проекта открывается по абсолютному пути (только чтения нет — вопрос 1); переход — `editor.open-file` с местом, история шага 9 его записывает |
| 1. Find Usages | `windows.rs`, `tools.rs` | Окно Find плагина ядра `editor`: итог, раскрытые файлы с числом мест, строки с выделенным совпадением и `строка:столбец`, строки неоткрытых файлов с диска, Enter и двойной щелчок открывают, новый поиск заменяет; Show Usages — список у каретки |
| 1. До первого открытого файла | `navigation.rs` (`load_projects`), раздел справочника | Пробы показали, что «открыть и закрыть» на 7.0.2 не работает; файлы пакетов открываются серверу на время вопроса; монорепозиторий из десяти пакетов — 200–250 мс |
| 2. Переименование (NAV-4) | `navigation.rs`, `tools.rs` | `prepare-rename` (диапазон, прежнее имя, отказ текстом ресурсов с причиной сервера) → поле у каретки → `rename` → `documents.apply`; устаревшая версия — сообщение, ничего не изменено; проверка имени и `useAliasesForRenames: false` |
| 2. Быстрые исправления | то же | Alt+Enter: действия с диагностикой под кареткой, предпочтительные первыми, правки для версий вопроса, команды — у сервера; Optimize Imports — `source.organizeImports` |
| 3. Диагностика (NAV-5) | `diagnostics.rs` плагина; `tools.rs`, `windows.rs` | Запрос после паузы 300 мс, активный первым, отмена правкой, `publish` с версией; подчёркивания, метки, сообщение под указателем и по команде, F2 / Shift+F2; окно Problems — ядра над `DiagnosticsStore` (`0021`) |
| 4. Форматирование (ED-6) | `prettier.rs`, `navigation.rs`; `tools.rs` | Prettier доверенного проекта (`node` из `PATH` или `lsp.node`), его ошибка — ответ; иначе сервер с отступом документа; один шаг отмены, каретка на месте; при сохранении — настройка, предел 2 с |
| 5. Символы | `navigation.rs` | `document-symbols` с глубиной и местом имени; источник `lsp.symbols` для Search Everywhere: частями, с отменой, порядок сервера |
| 6. Сочетания, тексты, меню | раскладки ядра, `locales/en.toml` редактора и плагина, вклады `menu-item` | 14 записей убраны из `keymap-pending.toml`; восемь пунктов меню редактора |
| 7. Приёмочный сценарий | `crates/app/tests/lsp/acceptance.rs` | Ниже |

## Строки в чужих файлах

| Файл | Чей | Что |
| --- | --- | --- |
| `crates/app/src/application.rs` | шаг 3 | `let mut editor` и вызов `webcyclone_editor::connect_language(...)` с хранилищем диагностики и службой окон |
| `crates/editor/src/tabs.rs` | шаг 10 | Save и Save All передают окно; в `save_active` и `save_all` `document.save(cx)` заменён на `crate::language::save(document, window, cx)` |
| `crates/app/Cargo.toml` | — | Dev-зависимость `lsp-types` 0.97, той же версии, что в дереве |
| `crates/core/keymaps/*.toml`, `crates/core/src/keymap/tests.rs` | шаг 11 | Сочетания 14 команд; три занятости эталона в списке принятых (`0031`) |
| `crates/app/tests/application/{keymap,settings_window,startup,find_action,search,scenario,support}.rs` | шаги 1, 3, 8, 11 | Ожидания с новыми командами и страницей настроек плагина `lsp`; `State` видит инструменты языка; поиск символов без сервера говорит «Nothing found»; Previous Highlighted Error без проблем говорит то же, что Next |
| `crates/app/tests/application/structure.rs` | шаг 9 | Три теста снимают плагин `lsp` (по 3–4 строки), первый проверяет его сообщение |
| `crates/editor/tests/editing/menu.rs` | шаг 4 | Восемь пунктов шага 7 в ожидаемом меню, линий между группами — 8 |
| `crates/app/tests/lsp/{protocol,support,window}.rs` | шаг 6 | Возможности клиента шага 7; опрос запроса, пока тест играет сервер; помощники окна: активный документ, подробности строк |
| `docs/plans/stage-2/api-guide.md` | шаг 2 | Раздел «Символы и использования до первого открытого файла» по пробам |

## Требование → тест

| Требование | Подставной сервер (плагин) | Окно приложения, подставной поставщик | Настоящий `tsc --lsp` |
| --- | --- | --- | --- |
| NAV-3 переходы | `navigation::nav3_a_declaration_is_the_place_of_its_name_also_outside_of_the_project` | `tools::nav3_nav7_one_place_opens_and_more_places_are_a_list_at_the_caret`, `tools::nav3_cmd_click_asks_under_the_pointer_and_opens_the_place` | `acceptance::nav5_nav3_nav4_the_real_server_diagnoses_navigates_fixes_and_renames` |
| NAV-3 использования | `navigation::nav3_usages_are_asked_while_every_project_has_an_open_file` | `tools::nav3_find_usages_fills_the_window_find_and_a_usage_opens`, `windows::nav3_a_usage_is_its_line_with_the_match_marked_in_utf16` | то же; `acceptance::nav6_nav3_nav4_the_acceptance_scenario_of_the_stage` |
| NAV-4 переименование | `navigation::nav4_a_rename_is_checked_asked_and_made_for_the_versions_of_the_question`, `nav4_a_new_name_is_a_name_and_not_a_keyword` | `tools::nav4_rename_takes_the_new_name_at_the_caret_and_edits_every_file_at_once` | `acceptance::nav5_nav3_nav4_…` (три файла, один не открыт, отмена), приёмочный сценарий |
| NAV-4 действия, импорты | `navigation::nav4_the_code_actions_know_the_diagnostics_under_the_caret`, `nav4_the_kinds_of_the_server_are_the_ones_of_the_api` | `tools::nav4_alt_enter_lists_the_fixes_first_and_makes_the_chosen_action` | `acceptance::nav5_nav3_nav4_…` (исправление с импортом, Optimize Imports) |
| NAV-5 диагностика | `navigation::nav5_the_diagnostics_are_asked_after_a_pause_and_published_with_their_version`, `protocol::nav1_the_first_document_starts_the_server_which_gets_what_is_open` (теги) | `tools::nav5_the_problems_are_marked_walked_and_listed_in_their_window`, `windows::nav5_the_place_of_a_problem_is_in_its_id` | `acceptance::nav5_nav3_nav4_…` (позиции UTF-16 после эмодзи) |
| ED-6 форматирование | `navigation::ed6_the_server_formats_the_whole_document_with_its_indentation`, `ed6_prettier_of_a_trusted_project_formats_and_its_error_is_the_answer`, `prettier::ed6_*` | `tools::ed6_reformat_makes_the_edits_in_one_step_and_the_caret_stays`, `tools::ed6_save_formats_first_when_the_setting_says_so_within_its_limit` | `acceptance::ed6_the_real_server_formats_the_document`, `acceptance::ed6_prettier_of_the_project_formats` (Prettier 3.10.1, `node`) |
| NAV-6 символы | `navigation::nav6_the_symbols_of_a_document_are_flat_with_their_depth`, `nav6_the_symbols_of_the_project_are_found_before_a_file_is_open`, `nav6_the_letters_of_the_query_are_marked_in_utf16` | приёмочный сценарий (двойной Shift) | `acceptance::nav6_nav3_the_symbols_of_a_monorepo_before_a_file_is_open`, `acceptance::nav6_nav7_file_structure_and_structure_with_the_real_server` |
| NAV-7 история переходов | — | `tools::nav3_nav7_…` (Back и Forward между файлами и в одном) | `acceptance::nav6_nav7_…` (Back после File Structure) |
| PL-5 меню редактора | — | `tools::pl5_nav3_nav4_ed6_the_tools_are_in_the_menu_of_the_editor`, `menu::pl5_…` шага 4 | — |
| AR-4 | отмена вопроса брошенным `Request` и правкой (диагностика) | `tools::ar4_a_tool_that_waits_for_its_provider_holds_nothing`, `tools::ed6_save_formats_first_…` (предел, набор идёт) | — |
| UI-1 | — | `keymap::ui1_*` приложения и ядра: каждое действие с сочетанием на каждой платформе, принятые занятости, ожидающие записи | — |

## Как проверено

| Что | Команда | Результат |
| --- | --- | --- |
| Всё | `sh scripts/ci.sh` перед каждым коммитом | Последний прогон после слияния: 1262 теста прошли, 3 пропущены (проверки масштаба, как и раньше); clippy, `cargo deny`, тесты документации |
| Плагин против подставного сервера | `cargo test -p webcyclone-app --test lsp navigation` | 9 тестов |
| Окно приложения против подставного поставщика | `cargo test -p webcyclone-app --test lsp tools` | 10 тестов |
| Настоящий сервер, Prettier, приёмка | `cargo test -p webcyclone-app --test lsp acceptance` | 6 тестов, **не пропущены**: пакеты TypeScript 7.0.2 и Prettier 3.10.1 скачаны службой `downloads` по sha512 из https://registry.npmjs.org в `target/tmp/lsp-downloads`; `node` v26.13.1 был на машине |
| Модули | `cargo test -p webcyclone-builtin-lsp`, `-p webcyclone-editor --lib language` | Проверка имени, разметка запроса, виды действий, построчные правки Prettier, строки и места окон |
| Порядок задач | `navigation`, `tools`, `acceptance` с `SEED` = 101, 202, 303, 404, 1001; `structure` с 101 и 1001 | Все 25 и 13 проходят при каждом |
| Возврат ошибки в код | Скрипт вне репозитория и ручные возвраты | Ниже |

Приёмочный сценарий (`acceptance::nav6_nav3_nav4_the_acceptance_scenario_of_the_stage`): доверенный проект из трёх файлов с кириллицей и эмодзи, `src/c.ts` ни разу не открывается → `webcyclone <каталог>` → двойной Shift → «приветствовать» → Enter открывает объявление → Alt+F7 → в окне Find двойной щелчок по использованию в `b.ts` → Shift+F6 → «здороваться» → Enter → Cmd+S (Save All) → на диске новое имя в `a.ts`, `b.ts` и в неоткрытом `c.ts`, `c.ts` так и не открыт → `tsc -p <каталог>` возвращает 0.

Сценарий шага 9 (`acceptance::nav6_nav7_file_structure_and_structure_with_the_real_server`): класс с методами, вложенной функцией и строкой с эмодзи перед именем → Cmd+F12 → девять строк с глубиной, выделен символ с кареткой → набор части имени оставляет его и родителей → Enter ставит каретку в начало имени после эмодзи → Cmd+[ возвращает → Cmd+7 → те же символы в окне, отмечен символ с кареткой → дописанный метод появляется после паузы и ответа → каретка в другом методе меняет отметку → двойной щелчок по `main` в окне ведёт к имени.

### Мутации

Скрипт `mutate-7.py` (вне репозитория) по одной возвращал 54 ошибки в код плагина (`navigation`, `diagnostics`, `prettier`, `sync`, `conversation`) и редактора (`tools`, `windows`, `assist`), гонял тесты шага 7 и восстанавливал файл из копии (после прогона все восемь файлов совпали с копиями).

- Пойманы с первого раза: 49.
- Выжили 4, тесты усилены, после этого пойманы:
  - «вверх и вниз в списке перепутаны» — список из трёх мест, Up с первой строки уходит на последнюю;
  - «действие старого ответа выполняется» — новый ответ теперь сам с действием;
  - «настройка форматирования при сохранении не спрашивается» — сохранение без настройки не форматирует;
  - «окно Find не показывается» — тест раньше раскрывал узлы клавиатурой и тем скрывал пропажу. После слияния тест читает дерево шага 10 как есть, и мутация поймана.
- Одна не собиралась, переписана; поймана.

Новые проверки после слияния — ручным возвратом ошибки, файл восстановлен из копии:

| Ошибка | Поймана |
| --- | --- |
| `editor.open-file` не отмечает прыжок | `tools::nav3_nav7_…`: «back in the document» |
| Show Context Actions в группе 20 | `tools::pl5_…` |
| Символ — весь диапазон, а не имя | `acceptance::nav6_nav7_…`: каретка у `export`, а не у имени |
| У файла в окне Find нет числа мест | `tools::nav3_find_usages_…` |

## Пробы на настоящем сервере 7.0.2

| Что | Результат |
| --- | --- |
| Возможности | `diagnosticProvider` (только по запросу, `interFileDependencies`), определение, реализация, тип, ссылки, `prepareProvider`, действия `quickfix`, `source.organizeImports`, `source.fixAll` без `resolveProvider`, форматирование, символы документа и проекта |
| Диагностика | Не присылается сама; по запросу — с тегами 1 и 2, только если клиент объявил `tagSupport` |
| Переходы | `LocationLink` с `targetSelectionRange`; тип строкового псевдонима — `null` |
| Использования | С объявлением, в неоткрытых файлах того же проекта |
| Переименование | С псевдонимами (`as`) по умолчанию, без них при `useAliasesForRenames: false`; принимает `1 x`; строка и ключевое слово — ошибка `-32803` |
| Действия | Исправление и Organize Imports приходят сразу с правками |
| Символы проекта | Пусто до первого открытого файла; «открыть и закрыть» каждого из десяти пакетов — найден один; открыть все, спросить, закрыть — найдены все десять |
| Документ | Иерархия `DocumentSymbol` с `children`; локальные `const` и вложенные функции методов — тоже символы |

## Снимки

Десять снимков в `docs/plans/stage-2/evidence/step-7-*.png`, в светлой и тёмной теме, сняты после слияния:

- подчёркивания с бледным неиспользуемым импортом и зачёркнутым устаревшим вызовом;
- список быстрых исправлений у каретки;
- поле нового имени;
- окно Find: использования в трёх файлах, число мест, выделенное имя, `строка:столбец`;
- окно Problems: значки важности, место, источник и код.

Экран был включён: это снимки настоящего окна (`screencapture -l` по номеру окна своего процесса, найденному по PID). Временный пример на `webcyclone_app::start` (вне коммита) открывал доверенный проект с настоящим сервером.

Снимки нашли ошибку: в настоящем приложении у диагностики не было тегов, потому что клиент не объявлял `tagSupport` (подставной сервер их присылал и так). Исправлено, тест протокола проверяет объявление.

## Не сделано и не проверено

- Файл вне проекта открывается для правки: режима «только чтение» у документа нет (вопрос 1, backlog).
- Подчёркивания gpui-kit пропадают при правке и возвращаются после паузы и ответа (backlog); метки «не используется» и «устарело» следуют за текстом.
- Метки «не используется» и «устарело» проверены на снимках, тестом — нет: украшения редактора gpui-kit наружу не читаются. Выделение совпадения в строке окна Find тоже видно только на снимке: тест проверяет данные узла (`matches`).
- Cmd+щелчок проверен вызовом поставщика и перехвата, как их зовёт gpui-kit; движение указателя с Cmd — не проверено.
- Форматирование выделения не делалось (задание); Prettier проверен только на macOS.
- Linux и Windows: не проверено.

## Контракт и форк

Контракта и правок форка хватило: WIT и `third_party` не менялись. Окна Find и Problems — вклад плагина ядра, их поля узлов рисует дерево шага 10.

## Вопросы владельцу

1. **Файлы вне проекта.** Переход в `lib.d.ts` открывает его для правки: режима «только чтение» в редакторе нет. Оставить так до режима документа (backlog) или не открывать такие файлы вовсе?
2. **Форматирование при сохранении** по умолчанию выключено, как в эталоне. Подтвердить.
3. **Alt+Enter на macOS** проверка раскладки считает набором (Option с клавишей правки), как Ctrl+Alt+L и Ctrl+Alt+F7 на Linux — системными. Оставлены, как в эталоне (`0031`). Подтвердить для macOS.
4. **Одно окно Find** (`editor.find-results`, команда «Find Tool Window») для использований, а позже и для Find in Files; запись `search.toggle-find` убрана из ожидающих. Подтвердить.
