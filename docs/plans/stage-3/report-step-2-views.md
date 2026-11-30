# Этап 3, шаг 2: нативные представления — сторона ядра

Дата: 2026-11-30. Станция «Нативные представления», ветка `s3-views`. Требования: AR-1, AR-3, AR-4, AR-5, UI-2, UI-8, RUN-1, QA-4. Причины решений — `docs/decisions/0052-native-views.md`; справочник — `crates/plugin_api/GUIDE.md`, раздел «Нативные представления»; образец — `crates/app/tests/plugin_api/pad`.

## Правка контракта

**Нет.** WIT 0.3.0 и `generated.rs` не менялись. Вне WIT: ядру (`core::ErrorCode`) добавлены два кода — `native-views.unknown` и `native-views.not-open` (строка `ALL: [Self; 89]` → `91` — место возможного конфликта со станцией, которая тоже добавит коды); `TestHost` пишет вызовы `native-views` в журнал.

## Что сделано

1. **Крейт `webcyclone-view-api`** (`crates/view_api`): `NativeViews` — фабрики по идентификатору вклада и канал команд представлений в окно; `NativeView` — вид, фокус, заголовок (постоянный или от состояния вида), команды, обработчик клавиш; `ViewHost` — тексты плагина на языке интерфейса и запуск команды реестра «как пользователь»; `MainThreadCommands` и `ThemeRoles` переехали сюда из `ui` (в `ui` — переэкспорт под прежними путями); `TestViewHost` за признаком `testing`.
2. **Сторона ядра в `ui`** (`crates/ui/src/native_views`): фабрики у окна проекта (`per_window`) и `connect` для приложения; изготовление вида в главном потоке; команды представлений — команды окна; перехватчик «вид берёт клавиши»; вкладка `NativeTab`; служба `native-views`; сверка фабрик с манифестом.
3. **Панель окна `native`**: вид делается при первом показе (`set_active` дока, показ и переключение окна), фокус окна — фокус вида; нет фабрики — «This build has no view for the window», фабрика упала — «The view could not be made: its plugin failed»; вид и его команды уходят с панелью.
4. **Вкладка `editor-view`**: `view == <id>`, без `editor`; заголовок от вида; одна вкладка на вид и ключ; без `focus` фокус остаётся на месте; Close Tab, крестик, средняя кнопка и Close Other Tabs закрывают её (`editor.close-tab`, `editor.close-other-tabs` — условие `editor || view`); сеанс её не запоминает.
5. **Служба `native-views`** подключена в `application.rs` вместо `NotConnected`.
6. **Page Up/Down, Home, End** во всех окнах инструментов: дерево и список — выделение на видимые строки минус одна и к концам, текст — прокрутка; привязки в контексте `tool-window` (строка backlog от 2026-11-30 закрыта).
7. **Приложение**: список `WITH_VIEWS` (пуст до `git` и `terminal`), `Startup::register_plugins_with_views`, `register_views` для тестов.
8. **Образец** `pad` (окно Board берёт клавиши, вкладки Page), 10 тестов приложения с ним, раздел справочника с его кодом (тест `guide` сверяет блоки).
9. **Политика**: правила направлений для `view_api`, тест «GPUI в плагине — только в модуле `views`».

## Требование или пункт задания → чем проверено

Команды — из корня ветки. Тесты образца — `crates/app/tests/application/native_views.rs` (имена `application native_views::…`).

| Что | Чем проверено | Результат |
| --- | --- | --- |
| П.1. Крейт `view_api`: фабрики по вкладу, вид с фокусом, заголовком, командами; закрытый вид отвечает ошибкой; канал команд в окно | `cargo nextest run -p webcyclone-view-api`: `views::tests::ar3_factories_are_found_by_their_contributions`, `ar3_a_command_of_a_closed_view_is_an_error`, `main_thread::tests::rel1_a_command_without_a_window_says_so`, `ag6_the_answer_of_the_window_comes_back` | 4 из 4 |
| П.1. Правила направлений: `view_api` → `plugin_api`; `ui` → `core`, `view_api`; плагин → `plugin_api`, `view_api` | `policy architecture::*` (настоящий граф и тесты обнаружения, новый `ar3_the_view_api_depends_on_the_plugin_api_only`) | Проходят |
| П.1. GPUI в плагине только в модуле `views` | `policy views::ar3_a_built_in_plugin_has_gpui_only_in_its_module_views` (все `crates/builtin/*/src`), `ar3_the_sample_with_views_keeps_gpui_in_its_module_views`, `ar3_gpui_is_seen_outside_of_views_in_any_form` | Проходят |
| П.1. Роли темы 0.3 из `view_api` | Прежние `shell themes::ui5_*` (тип переехал, тесты не менялись); образец читает `ThemeRoles::global` | Проходят |
| П.2. Фабрика зовётся при первом показе, один раз; фокус в виде; ключи `tool-window == pad.board`, `tool-window-content == native`, `pad-board`, без `editor`, `view` | `native_views::ui2_ar4_a_native_window_makes_its_view_when_it_is_shown` | Проходит |
| П.2. Заголовок вкладки от вида; `view == pad.page && !editor` | `native_views::ui3_a_tab_of_a_view_is_one_for_its_key` | Проходит |
| П.2, AR-1. Нет фабрики — окно и вкладка так говорят; сверка с манифестом — ошибки старта | `native_views::ar1_a_window_and_a_tab_without_their_views_say_so`, `ag6_views_that_do_not_fit_the_manifest_are_errors` | Проходят |
| П.2, UI-8. По окну на проект: клавиши, команды и вкладки одного проекта не доходят до другого; вид уходит с окном | `native_views::ui8_each_project_has_its_own_views` | Проходит |
| П.3. Служба: одна вкладка на вид и ключ, повторный вызов выводит вперёд, без `focus` фокус остаётся; `close`; крестик; Close Tab; вид отпускается с вкладкой; сеанс не запоминает вкладку | `native_views::ui3_a_tab_of_a_view_is_one_for_its_key` | Проходит |
| П.3. Неизвестный вид — `native-views.unknown`; служба без окна не копит запросы | `ui native_views::service::tests::ag6_an_unknown_view_is_an_error_of_its_area`, `rel1_nothing_is_collected_without_a_window`; `plugin_api stage3_tests::git3_the_plugin_opens_the_tab_of_a_difference` (журнал `TestHost`) | Проходят |
| П.3. Подключена в приложении | Все тесты `native_views::*` идут через `application.rs` | Проходят |
| П.4. Команды вида — команды реестра: клавиша с условием, условие не выполняется — ничего, учёт (`PluginStats.calls`), вызов из другого потока, вид с фокусом из двух, без вида — ошибка | `native_views::ui1_the_commands_of_a_view_are_commands_of_the_registry` | Проходит |
| П.4, UI-4. Кнопка вида запускает команду реестра (`on_run` видит её) | `native_views::ui4_a_button_of_a_view_runs_a_command_of_the_registry` | Проходит |
| П.5. Вид берёт клавиши: Ctrl+M глобальной привязки, Escape, стрелки, Ctrl/Alt/Ctrl+Alt со стрелками, Page Down, Home, Ctrl+G, F1, F12, Shift+Escape, текст латиницей и кириллицей — у вида; привязка с ключом окна (`ctrl-l`), Cmd (Find Action), двойной Shift (Search Everywhere) — у IDE; вид без ключа (вкладка) — Ctrl+M у глобальной привязки; Enter вида открывает вкладку через службу | `native_views::run1_the_board_takes_the_keys_before_the_bindings` | Проходит |
| П.5. Ключ в условии находится в любой форме; Cmd, одиночный модификатор и двойное нажатие — не виду | `ui native_views::keys::tests::run1_a_condition_names_the_key_of_the_window`, `run1_the_keys_with_cmd_and_the_double_taps_stay_with_the_ide` | Проходят |
| П.6. Page Up/Down, Home, End | `ui …elements::tests::ui2_pages_move_the_selection_by_rows_and_to_the_ends`, `ui2_a_page_passes_by_a_row_that_is_loading`; `shell views::ui2_page_keys_move_through_a_long_list`, `ui2_page_keys_scroll_a_text` | Проходят |
| П.7. Как тестировать вид без приложения | `native_views::run1_a_view_is_tested_without_the_application` | Проходит |
| П.7. Справочник: блоки кода — из образца | `plugin_api guide::*` | 5 из 5 |
| Коды ошибок `view_api` и ядра совпадают | `ui native_views::tests::ag6_the_view_api_and_the_core_agree_on_the_codes` | Проходит |
| Каждый новый тест падает, когда код сломан | Мутации (раздел ниже) | 31 из 31 пойманы |
| Сборки без плагинов (AR-1) | `sh scripts/ci.sh`, шаги «build/clippy of the app without …» | Без каждого из четырёх плагинов и без всех — проходят |
| Весь CI | `sh scripts/ci.sh` | `ci.sh: all steps passed`, 1618 тестов прошли, 8 пропущены |

## Мутации

Скрипт меняет строку кода во временной копии, прогоняет названный тест (`cargo nextest run`), возвращает файл из копии и сравнивает; после всех — `git status` показывает только настоящие правки. **31 из 31 пойманы**, каждый тест падает с сообщением, что не так.

| Поломка | Тест | Сообщение |
| --- | --- | --- |
| Команда закрытого вида возвращает `Ok` | `view_api ar3_a_command_of_a_closed_view_is_an_error` | `unwrap_err()` на `Ok` |
| Код «нет окна» другой | `view_api rel1_a_command_without_a_window_says_so` | `("ui.window", …)` вместо `("ui.no-window", …)` |
| `NOT_OPEN` расходится с ядром | `ui ag6_the_view_api_and_the_core_agree_on_the_codes` | `"native-views.closed"` вместо `"native-views.not-open"` |
| Служба принимает неизвестный вид | `ui ag6_an_unknown_view_is_an_error_of_its_area` | `unwrap_err()` на `Ok` |
| `key == x` не называет ключ | `ui run1_a_condition_names_the_key_of_the_window` | `terminal == x`: false вместо true |
| Cmd уходит виду | `ui run1_the_keys_with_cmd_and_the_double_taps_stay_with_the_ide` | `cmd-k`: false вместо true |
| Перехватчик ничего не отдаёт виду | `application run1_the_board_takes_the_keys_before_the_bindings` | набранное `""` вместо `"ls -la привет"` |
| Привязка с ключом окна не остаётся у IDE | то же | `ctrl-l` не очистил: `"ls -la привет"` вместо `""` |
| Двойной Shift уходит виду | то же | Search Everywhere: `None` |
| Вид не получает фокус при показе (две правки) | `application ui2_ar4_a_native_window_makes_its_view_when_it_is_shown` | «the focus is in the view» |
| Вторая вкладка на тот же ключ | `application ui3_a_tab_of_a_view_is_one_for_its_key` | `[src/main.ts pad.page:a! pad.page:a*!]` |
| `open` без фокуса забирает фокус | то же | `tool-window == pad.board` не выполняется |
| Закрытая вкладка остаётся в списке окна | то же | `view_tabs()` не пуст |
| Нет ключа `view` у вкладки | то же | `view == pad.page && !editor` не выполняется |
| Close Tab не видит вкладку вида | то же | закрылся документ: `[pad.page:a pad.page:b*!]` |
| Close Tab только в редакторе | то же | Cmd+W не закрыл: `[… pad.page:a pad.page:b*!]` |
| Команда идёт в первый вид, а не в вид с фокусом | `application ui1_the_commands_of_a_view_are_commands_of_the_registry` | `(1, 0)` вместо `(0, 1)` |
| Команда вида — не команда окна | то же | `(0, 0)` вместо `(0, 1)` |
| `ViewHost::run` без отложенного вызова | `application ui4_a_button_of_a_view_runs_a_command_of_the_registry` | «cannot update … Board while it is already being updated» |
| Окно без фабрики молчит | `application ar1_a_window_and_a_tab_without_their_views_say_so` | нет элемента `message` |
| Вклад без фабрики не ошибка | `application ag6_views_that_do_not_fit_the_manifest_are_errors` | одна ошибка вместо двух |
| Приложение не отдаёт виды окну | `application ui8_each_project_has_its_own_views` | «the board is made» |
| Page Down выбирает ту же строку | `ui ui2_pages_move_the_selection_by_rows_and_to_the_ends` | `None` вместо `Selected("b")` |
| Страница — одна строка | `shell ui2_page_keys_move_through_a_long_list` | 65 вместо 98 |
| Текст не прокручивается страницей | `shell ui2_page_keys_scroll_a_text` | `"line 0"` осталась первой |
| Плагину нельзя `view_api` | `policy ar3_a_builtin_plugin_that_bypasses_the_plugin_api_is_reported` | нарушение на `plugin_api, view_api` |
| `view_api` можно зависеть от ядра | `policy ar3_the_view_api_depends_on_the_plugin_api_only` | нарушения нет, ждали «must not depend on webcyclone-core» |
| Каталог `views/` не узнаётся | `policy ar3_gpui_is_seen_outside_of_views_in_any_form` | `git/src/views/log.rs` с тремя находками |
| `gpui::` не замечается | то же | нет строки `gpui::App` |
| `TestHost` не пишет `open-view` | `plugin_api git3_the_plugin_opens_the_tab_of_a_difference` | `"open minigit.diff …"` |
| `TestHost` принимает неизвестный вид | то же | `unwrap_err()` на `Ok` |

Не мутировалось: перевод фокуса в вид, если панель получила его до вида (`prepare`), — путь запасной, его закрывает мутация «две правки»; то, что сеанс не запоминает вкладку вида, — прежний код `EditorTabs::places`, тест его только фиксирует.

## Памятка станциям терминала (шаг 9) и диффа (шаг 5)

**Что подключить.** В `Cargo.toml` плагина: `webcyclone-plugin-api`, `webcyclone-view-api`, `gpui-kit` (все `.workspace = true`); в dev-зависимостях для тестов вида — `webcyclone-view-api = { workspace = true, features = ["testing"] }` и `gpui-kit` с `test-support`. Строки `ALLOWED_TO_PLUGINS` в `crates/app/tests/policy/architecture.rs` (вносит станция вместе с крейтом: тест требует, чтобы зависимость уже была):

```rust
    // The views the plugin draws itself, in its module `views` (docs/decisions/0050, 0051, 0052).
    ("webcyclone-builtin-git", "gpui-kit"),
    ("webcyclone-builtin-terminal", "gpui-kit"),
```

В `crates/app/src/builtin.rs` плагин — в `WITH_VIEWS`, не в `PLUGINS`: `#[cfg(feature = "builtin-git")] ("git", webcyclone_builtin_git::plugin),`. Точка входа — `pub fn plugin(host: Host) -> (Plugin, NativeViews)`.

**Как назвать.** Модуль с GPUI — `views` (`src/views.rs` или `src/views/`); остальное (манифест, обработчики, состояние) GPUI не называет — проверяет `policy/views.rs`. Идентификатор фабрики = идентификатор вклада (`git.diff`, `terminal.window`): фабрика без вклада и вклад без фабрики — ошибки старта. Ключ окна терминала — `terminal` (`NativeContent { key_context: Some("terminal".into()) }`); ключ вкладки диффа — свой у плагина (`working:src/a.ts`, `<ревизия>:<путь>`).

**Данные плагина и службы ядра в представлении.** Фабрика захватывает `Arc` состояния плагина и `Host`; вид читает снимки в главном потоке, тяжёлое считает в фоне (`cx.background_spawn`) и показывает по готовности (AR-4). Службы ядра (`host.native_views.open`, `host.tool_windows.toggle`, `host.processes…`) зовутся и из главного потока — возвращаются сразу. Тексты вида — `ViewHost::text`/`message` из `locales/en.toml` манифеста (не `rust_i18n`); кнопка — `ViewHost::run(команда)`; роли темы — `ThemeRoles::global(cx)` (`vcs`, `graph`, `terminal`). Команды вида — вклад команды с условием в манифесте + `NativeView::command(id, &entity, …)`; обработчик плагина передаёт их окну: `CLEAR | NEXT_LINE => self.main_thread.run(command, args).await` (`views.main_thread()` при создании).

**Клавиши терминала.** `NativeView::keys(&entity, обработчик)`: обработчик получает всё, кроме Cmd, привязок с ключом `terminal` (в том числе условие команды), продолжения начатого аккорда и двойного нажатия модификатора; текст — `keystroke.key_char`. Чтобы клавиша осталась у IDE (Alt+F12, Shift+Escape, Ctrl+Tab, двойной Shift уже у IDE), нужна привязка с `context = "terminal"` — это данные раскладки (шаги 9, 11), как `alt-8` у образца. Cmd+C и Cmd+V терминала — команды терминала с привязкой в контексте `terminal` или обработчик `on_key_down` вида (Cmd до вида не доходит через перехватчик). Метод ввода (IME): вид с перехватом получает нажатия с `key_char`, составного ввода нет; для него нужен свой `EntityInputHandler` и `false` для печатных клавиш.

**Дифф.** Вкладку открывает `host.native_views.open(DIFF, ключ, focus)` из любого потока; повторный вызов выводит её вперёд; закрывают Close Tab, крестик и `native_views.close`. Заголовок — `title_with(&entity, |diff, _| …)`. Команды «следующее изменение» — с условием `view == git.diff`. Несколько вкладок одного вида: команда идёт в ту, где фокус, иначе в открытую последней.

**Чего нельзя.** Clippy (`crates/builtin/clippy.toml`) запрещает в плагине `App::set_global`, `global_mut`, `bind_keys`, `intercept_keystrokes`, `open_window`, `quit`, `set_menus`, смену темы и прочее, меняющее весь процесс; не хватает — расширяется `ViewHost` (решение и правка `view_api`), а не снимается запрет. Не зависеть от `webcyclone-ui`/`core`. Не ждать в фабрике, команде и обработчике клавиш ни диска, ни процесса.

**Как тестировать без настоящего окна.** Обработчик плагина — `TestHost` ядра: `native-views` пишет `open-view <вид> <ключ> with focus` в журнал (`stage3_tests::git3_…`). Вид — по образцу `native_views::run1_a_view_is_tested_without_the_application`: `cx.update(gpui_kit::init)`, `TestViewHost::new(&[(ключ, текст)])`, фабрика из `NativeViews::factory`, окно теста `cx.add_window_view` с видом внутри, нажатия — прямо `NativeView::key_handler`, кнопки — `window.within(…).click(…)` (`TestViewHost::take_ran`), команды — `NativeView::commands`. Поведение в приложении с настоящей раскладкой — как `native_views::*`: `Startup { register_plugins_with_views: …, ..profile.startup() }` с `register_views`.

## Что нужно следующим шагам

- Шаг 9: данные раскладки с контекстом `terminal` (что IDE оставляет себе над терминалом); метод ввода терминала.
- Шаги 5, 8 (дифф, лог): вид со списком на тысячи строк обрабатывает `SelectUp/Down/PageUp/PageDown/First/Last` сам (привязки ядра уже есть в контексте `tool-window`; во вкладке `view` — нет, их привязывает плагин своими командами или клавишами вида).
- Шаг 4 (цвета статусов в дереве и на вкладках): `ThemeRoles` теперь в `view_api`, путь `webcyclone_ui::ThemeRoles` работает.

## Новые зависимости

Новых сторонних пакетов нет. Новый пакет рабочего пространства `webcyclone-view-api` (Apache-2.0, наш), его зависимости уже в графе: `gpui-kit =0.11.0`, `async-channel 2.5`, `webcyclone-plugin-api`. `cargo deny --locked check`: `advisories ok, bans ok, licenses ok, sources ok`.

## Что не сделано и не проверено

- **Не проверено в настоящем окне**: всё проверено тестовой платформой GPUI (настоящих событий клавиатуры нет — правило 10ж; в продукте пока нет плагина с представлениями). Снимков окна нет.
- **Не проверено**: метод ввода (IME) и мёртвые клавиши в виде, который берёт клавиши; клавиши через AppKit (`tests/system_keys` — только с `--benchmark`, его запускать нельзя).
- Текст, который вид спрашивает у `ViewHost::text`, тест QA-4 видит, только если ключ записан литералом в коде плагина; ключа без текста он не заметит (запись в backlog).
- Команда вида из другого потока без фокуса идёт в вид, сделанный последним, а не в тот, что был в фокусе последним (GPUI сообщает о фокусе только активному окну).
- Windows и Linux не проверялись.

## Вопросы владельцу

1. Close Tab и Close Other Tabs (`editor.close-tab`, `editor.close-other-tabs`) получили условие `editor || view` и закрывают вкладки представлений — одно действие «закрыть вкладку» на все вкладки. Альтернатива — отдельная команда ядра; она нарушила бы правило сценарного теста (действие без места, где работает). Так оставить?
2. Shift+Escape, Alt+F12 и Ctrl+Tab в терминале по правилу уходят оболочке, пока в раскладке нет их привязок с контекстом `terminal` — это данные шагов 9 и 11. Подтвердите, что набор «что IDE оставляет себе» задаётся раскладкой, а не ядром.

## Проверка рабочего пространства

`sh scripts/ci.sh` из корня — дважды, оба раза `ci.sh: all steps passed`:

1. Перед коммитом кода (`99168c9`): 1616 тестов прошли, 8 пропущены; `cargo deny` — `advisories ok, bans ok, licenses ok, sources ok`; сборки и Clippy без каждого встроенного плагина и без всех — проходят. Load average 25–53 (соседние станции).
2. После доработок (журнал `TestHost`, тест кодов, проверки освобождения вкладки и сеанса), `git merge main` (`Already up to date`: `main` не двигался) — перед коммитом отчёта: 1618 тестов прошли, 8 пропущены, остальное то же. Load average 24–29.

Нестабильные тесты из backlog (2026-11-30) в этих прогонах не падали. Своих процессов после работы не осталось (`ps`).
