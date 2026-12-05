# Этап 4, шаг 11: окно Plugins

Дата: 2026-12-05. Ветка `s4-plugins-window`, начата на `6ff1bdd`. Машина: Mac16,8 (M4 Pro), macOS 26.2, Rust 1.100.0, wasi-sdk 34.0. Требования: PL-18, PL-15, PL-19, PL-21, UI-1, UI-2, UI-4, UI-5, AR-1, AR-3, AR-5, QA-4. Решение: `docs/decisions/0081-plugins-window.md`.

## 1. Правки контракта, ядра, хоста и общих файлов

- **Контракт (WIT), правка — находка шага.** Встроенному плагину нечем узнать о плагинах проекта: состояние и учёт сторонних знает хост, а встроенный плагин обращается к ядру только через точки расширения (AR-3). Добавлено, внутри 0.4.0:
  - новый интерфейс `crates/plugin_api/wit/plugins.wit` (импорт мира): `all`, `console`, `changed`, `reload`, `set-enabled`, `freeze`, `unfreeze`, `show-folder` и записи `plugin-summary`, `plugin-account`, `permission-line`, `console-entry`, перечисления `plugin-origin`, `plugin-state`, `console-level`; правило каждой функции — `BuiltInOnly` (`core::PERMISSION_RULES`, 58 → 66 правил), SDK его не объявляет;
  - `icons.action-icon`: `plugin`, `sleeping`, `disabled`, `locked`, `draft`, `frozen` (картинки — `crates/ui/src/icons.rs`).
  
  `sh scripts/update-plugin-api.sh` (plugin_api, plugin_engine, plugin_host `generated.rs`, `plugin-sdk/webcyclone.d.ts` — только перечисление значков), `sh scripts/build-plugin-engine.sh` (модуль-движок и отметка входов в коммите), журнал `CHANGELOG.md`, справочник `GUIDE.md` (раздел «Плагины проекта: `plugins`», строки правил, «Кто что реализует», коды), проверка хоста (`Caller::plugins_*`), пробник тестов разрешений (`tests/plugins/probe/main.js`, восемь пар «без разрешения — отказ, со всеми — отказ»).
- **Ядро:** `PluginStats::worst_time` (худший вызов), `Registry::calls_ended()` (сигнал конца вызова любого плагина, склеивается), `Grant::disabled` (ключ `disabled = true` записи плагина в файле ответов; старые файлы читаются), `ErrorCode::PluginNotNow` (`plugin.not-now`), `PluginBuiltIn` (`plugin.built-in`), `NotConnected` и `TestHost` дают службу `plugins` (`host.not-connected`).
- **Хост:** `PluginState::Disabled`; `ProjectPlugins::reload`, `set_enabled`, `console`, `downgrade` (`WeakProjectPlugins`); `Answers::is_disabled`, `set_enabled`, `subscribe_switched`; `Lazy::restart`; `Account` — `worst_time`, память `Option`, без копии журнала (журнал — `console(id, count)`). **Встроенный плагин хоста `plugins` (`lifecycle/commands.rs`, Freeze/Unfreeze Plugin, `0079`) удалён**: его команды теперь у встроенного плагина `plugins` окна, имя одно (`RESERVED_IDS`). Тест команд хоста из `tests/lifecycle/freeze.rs` переехал в `crates/app/tests/builtin/plugins.rs`. Вне задачи, найдено первым прогоном `ci.sh`: `refresh` ставил в состоянии плагина вопрос человеку (`asking`) раньше, чем перерегистрировал плагин с новым манифестом, и тест шага 5 `lifecycle permissions::pl14_pl15_a_plugin_reads_a_file_once_a_person_allows_it` под нагрузкой видел вопрос, когда команды плагина ещё не было (`commands.unknown`); теперь состояние меняется после реестра одним изменением (пять прогонов подряд — прошли).
- **Приложение:** `crates/app/src/plugins_service.rs` (служба поверх хоста и реестра, показ папки главным потоком), `PluginStartup::reveal` (шов тестов), `language_servers::follow` получил `Owners` (клиент → владелец), заголовок `app.plugin-permissions` — «Answer Plugin Permission Requests…» (был «Review Plugin Permissions…», совпадал с действием окна), тексты ошибок службы — `locales/en.toml`, раздел `[plugins]`.
- **Новый крейт** `crates/builtin/plugins` (`webcyclone-builtin-plugins`, только `webcyclone-plugin-api`), feature `builtin-plugins`, строка в `PLUGINS` (`builtin.rs`), строка в корневом `Cargo.toml`, пример `crates/app/examples/plugins_window` (`required-features`).
- **Общие файлы и чужие тесты:** `scenario.rs` — восемь групп `ways!` (62–69: 478 пар при пределе 427); `keymap.rs` — девять строк `WITHOUT_SHORTCUT`; `startup.rs` — список плагинов и действий ядра (Freeze/Unfreeze ушли из ядра); `registration.rs` — `plugins` в списке; `support.rs` — `HAS_PLUGINS`; `guide.rs` — число служб 0.4 (5 → 6); `projects/main.rs` — журнал через `console`; `lsp/described.rs`, `json_server.rs`, `plugin_api/on_disk.rs` — новый аргумент и поле.

## 2. Что сделано

| Пункт задания | Что сделано |
| --- | --- |
| 1. Встроенный плагин с окном | `plugins`: окно Plugins внизу (таблица `0074`, 13 столбцов: значок состояния, имя, идентификатор, версия, место, значок кода, состояние словами, вызовы, ошибки, время, худший вызов, память, перезагрузки), сортировка по столбцам, встроенные — строками «Built-in»; клиенты `lsp-…` — под владельцем (учёт складывается, в подробностях — список), части ядра и `plugin-activation` скрыты. Обновление — задача `plugins.watch`: `changed` → сравнить `all()` → `refresh`, затем пауза 0,5 с |
| 2. Подробности | Окно Plugin слева (дерево): кто, почему не исполняется, папка, последняя ошибка с местом (Enter — файл плагина на строке), проблемы, разрешения строками вопроса с пометками, 50 строк `console`, серверы, учёт |
| 3. Действия | Девять команд с `plugin`/`element`, кнопки заголовка, Enter; без аргумента — список выбора или уведомление; Unfreeze и Revoke — подтверждение ядра; выключение — в файле ответов в каталоге данных; Show Plugin Folder — `App::reveal_path` |
| 4. Служба контракта | Раздел 1; реализация приложения — `plugins_service.rs`; держит плагины проекта слабо |
| 5. `--safe-mode` | Строки папок с состоянием «Not run: WebCyclone was started with --safe-mode», абзац «почему» в подробностях, действия не применимы |
| 6. Кнопка, место, клавиши, значок | Кнопка внизу, значок `plugin` (Puzzle); подробности — слева, значок `script`; своих сочетаний нет: в `crates/core/keymaps` окна плагинов нет (`WITHOUT_SHORTCUT` с причиной) |
| 7. Тесты и снимки | Разделы 3 и 4; снимки — `docs/plans/stage-4/evidence/step-11-plugins-{running,error,waits,frozen,safe-mode}-{light,dark}.png` |
| 8. Запись решения | `docs/decisions/0081-plugins-window.md` |

## 3. Чем проверено

| Требование или пункт | Проверка | Результат |
| --- | --- | --- |
| PL-18: худший вызов и сигнал конца вызова | `cargo test -p webcyclone-core --lib --features testing pl18_the_account` | прошёл |
| PL-18: выключенный не исполняется и помнится в другом процессе; включённый снова работает | `cargo nextest run -p webcyclone-plugin-host --test lifecycle window::` — `pl18_a_plugin_turned_off_runs_nothing_until_it_is_turned_on_also_after_a_restart` (настоящие папки, наблюдатель, движок) | прошёл |
| PL-18: проектный выключается в своём проекте; неизвестный — `plugin.not-found` | `window::pl18_a_plugin_of_the_project_is_turned_off_in_its_project` | прошёл |
| PL-18: Reload — новый экземпляр из тех же файлов, `console` нового экземпляра, худший вызов в учёте | `window::pl18_reload_makes_a_new_instance_from_the_same_files` | прошёл |
| REL-1: Reload пробует упавшие файлы | `window::pl18_reload_tries_files_that_failed` | прошёл |
| SEC-1, PL-14: служба закрыта сторонним | `cargo nextest run -p webcyclone-plugin-host --test host permissions::` (восемь пар `plugins.*`: отказ без разрешений и со всеми) | прошли |
| PL-18: строка на каждое состояние, учёт владельца с клиентом сервера, встроенные | `cargo nextest run -p webcyclone-app --test builtin plugins::` — `pl18_a_row_for_each_plugin_says_its_state_and_its_account` (подставная служба) | прошёл |
| PL-18: сортировка, страницы | `plugins::pl18_the_rows_are_sorted_by_the_column` | прошёл |
| PL-18, AG-6: подробности, Enter — файл на месте ошибки, разрешения, `console`, серверы | `plugins::pl18_the_details_of_a_plugin_lead_to_the_place_of_its_error` | прошёл |
| PL-18, PL-21, PL-15: каждое действие и подтверждения | `plugins::pl18_each_action_asks_the_service_for_its_plugin` | прошёл |
| UI-4: без плагина — список подходящих или уведомление своего действия; путь другого окна — не плагин | `plugins::ui4_without_a_plugin_an_action_lists_the_plugins_it_fits` | прошёл |
| PL-18: таблица обновляется при изменении и не обновляется от своих вызовов | `plugins::pl18_the_rows_are_shown_again_when_a_plugin_changes_and_not_for_their_own_calls` | прошёл |
| PL-18, PL-15, PL-21 в приложении: спит, работает, ошибка, ждёт, заморожен, выключен, встроенные; учёт растёт после вызовов | `cargo nextest run -p webcyclone-app -E 'test(/plugins_window::/)'` — `pl18_the_window_shows_the_state_and_the_account_of_every_plugin` (настоящие папки TypeScript, решение — ответы человека) | прошёл |
| AG-6: ошибка ведёт в файл (Enter/двойной щелчок — вкладка `src/main.ts`, каретка на строке ошибки), Show Plugin Log | `plugins_window::pl18_the_error_of_a_plugin_leads_to_its_source` | прошёл |
| Каждое действие из окна: Review (вопрос приложения, Allow), Reload, Revoke (подтверждение), Show Folder (шов, процесс не запускается), Freeze, Unfreeze (подтверждение), Disable, Enable | `plugins_window::pl18_every_action_of_the_window_on_the_selected_plugin` | прошёл |
| Обновление без потери выделения (сортировка по состоянию, выделенная строка переезжает со второго места на третье) | `plugins_window::pl18_the_table_keeps_the_selection_when_the_plugins_change` | прошёл |
| Сто плагинов: сто строк, рисуются видимые, End — к последней | `plugins_window::pl18_a_hundred_plugins` | прошёл |
| PL-19: `--safe-mode` — папки и почему | `plugins_window::pl19_safe_mode_lists_the_folders_and_says_why` | прошёл |
| UI-5: новые значки в обеих темах (контраст 3:1) | `cargo test -p webcyclone-ui --lib ui5_every_icon` | прошёл |
| UI-4: каждое действие во всех местах сценария | `scenario::ui1_ui4_every_action_runs_from_the_palette_and_by_the_shortcuts_1…69`, `ui4_different_actions_are_seen_to_do_different_things`, `ui1_ui4_every_action_has_a_title_of_its_own_and_may_have_a_shortcut` | прошли |
| UI-1: сочетания | `keymap::ui1_every_action_of_the_registry_has_a_shortcut_on_every_platform` | прошёл |
| QA-4: тексты в ресурсах | `policy strings::qa4_*` | прошли |
| AR-1: без плагина | шаги `ci.sh` «build/clippy of the app without plugins» | см. раздел 6 |
| Память: сто проектов открыть-закрыть | `projects ui8_rel1_a_hundred_projects_opened_and_closed_leave_no_memory_and_no_threads` (первый прогон нашёл круг ссылок служба → хост проекта: +41 МиБ, +90 потоков; исправлено слабой ссылкой) | прошёл |
| Снимки без фокуса, обе темы | `cargo run -p webcyclone-app --example plugins_window -- <light|dark> <normal|safe-mode> …` (окно `start`, `render_to_image`, `-NSAppSleepDisabled YES`), десять файлов в `evidence/`, уменьшены `sips -Z 1440` | получены, просмотрены |

## 4. Что говорят новые тесты без правки (возврат ошибки в код)

Скрипт мутаций: файл меняется, тест запускается, файл восстанавливается с новым временем изменения. Все 20 мутаций пойманы.

| Мутация | Тест | Что сказал |
| --- | --- | --- |
| `worst_time = time` | `pl18_the_account…` | `left: 40ms, right: 1.2s` |
| без `calls.notify()` | `pl18_the_account…` | падение на `ended.try_recv().is_ok()` |
| нет проверки выключенного в `refresh` | `window::pl18_a_plugin_turned_off…` | `left: Running, right: Disabled` |
| `restart` не убирает версию и ошибку | `window::pl18_reload_*` | оба — не дождались (`eventually`) |
| `Caller::plugins_all` пропускает | `permissions::pl14_sec1_…` | строка пары `plugins.all with` |
| учёт клиента не складывается | `plugins::pl18_a_row…` | строки таблицы различаются (`10` против `7`) |
| сортировка без убывания | `plugins::pl18_the_rows_are_sorted…` | `left: [acme.asking, acme.broken], right: [acme.frozen, acme.asking]` |
| свой учёт сравнивается | `plugins::pl18_the_rows_are_shown_again…` | «only its own account changed», `left: 1, right: 0` |
| строка ошибки +1 | `plugins::pl18_the_details…` | `open …/src/main.ts 3:4` против `2:4` |
| Unfreeze без вопроса | `plugins::pl18_each_action…` | «asked, not done»: нет строки `confirm plugins.confirm-unfreeze` |
| Enable подходит всем | `plugins::ui4_without…` | список из восьми имён против `["Name of acme.off"]` |
| `Registered` → `Running` | `plugins_window::pl18_the_window_shows…` | строка `acme.sleepy` без «Sleeping…» |
| шов показа папки не зовётся | `plugins_window::pl18_every_action…` | «not done in time: shown» |
| вызовы стороннего — 0 | `plugins_window::pl18_the_window_shows…` | «not done in time: the calls» |
| служба держит плагины сильно | `ui8_rel1_a_hundred_projects…` | падение на проверке проекта |
| текст безопасного режима | `plugins_window::pl19…` | строка без «Not run: …--safe-mode» |
| таблица не обновляется | `plugins_window::pl18_the_table_keeps…` | «not done in time: the rows changed» |
| Enter не открывает файл | `plugins_window::pl18_the_error…` | «not done in time: the file opened» |
| `total` до 50 строк | `plugins_window::pl18_a_hundred_plugins` | «not done in time: the last one» |
| значок без картинки | `ui5_every_icon…` | «Action(Frozen): nothing at …» |

## 5. Новые зависимости

Нет внешних. Новый крейт рабочего пространства `webcyclone-builtin-plugins` (Apache-2.0, зависит только от `webcyclone-plugin-api`). `cargo deny` — раздел 6.

## 6. Локальный CI и слияние `main`

| Прогон | Результат |
| --- | --- |
| `sh scripts/ci.sh`, первый | упал шаг tests: `plugin_host lifecycle permissions::pl14_pl15_a_plugin_reads_a_file_once_a_person_allows_it` (`commands.unknown`) — гонка в `refresh` (раздел 1), исправлена; в списке нестабильных backlog её нет |
| `sh scripts/ci.sh`, второй (коммит `8115056`) | все шаги прошли: tests 330 с (2401 тест), `cargo deny --locked check` чист, лицензии, модуль-движок `--check`, сборка и Clippy приложения без каждого встроенного плагина, без `plugins` и без всех (AR-1) |
| `git merge main` (влиты `s4-grammar`, `s4-sdk`) | конфликты: `crates/app/src/application.rs` (`language_servers::follow`: `folder_of` из `main` и `owners` отсюда), `crates/plugin_host/src/lifecycle/mod.rs` (экспорт `FolderOf` и `WeakProjectPlugins`); тест примеров SDK `crates/app/tests/application/examples.rs` звал команды хоста `FREEZE`/`UNFREEZE_CONFIRMED` и `account.log` — теперь `ProjectPlugins::freeze`/`unfreeze` и `console`; `sh scripts/update-plugin-api.sh` — копии `webcyclone.d.ts` в примерах SDK получили новые значки |
| `sh scripts/ci.sh` после слияния | первый — шаг format (импорт в `examples.rs` после правки); после `cargo fmt` — все шаги прошли: tests 397 с, 2458 тестов, 11 пропущено; `cargo deny`, лицензии, модули движка, преобразователя и грамматик, AR-1 без каждого встроенного плагина и без всех |

## 7. Что не сделано и не проверено

- Снимки — кадры рендерера окна без фокуса (`render_to_image`), не снимки экрана; на экране окно не проверялось (владелец работает за машиной, фокус не забирается).
- Настоящий Finder не открывался: в тестах — шов `PluginStartup::reveal`, в примере Show Plugin Folder не вызывался. `App::reveal_path` на macOS — по коду GPUI (`NSWorkspace activateFileViewerSelectingURLs`), **не проверено**.
- Клиенты языковых серверов под владельцем проверены тестом плагина на данных службы; с настоящим описанным сервером в окне — **не проверено**.
- Доступность (экранный диктор) — подписи ячеек дала таблица `0074`; голосом не проверялось.
- Своих сочетаний клавиш в окне нет (backlog).

## 8. Что нужно следующим шагам

- Шаг 12 (SDK и примеры): окно показывает плагины-примеры; команды `plugins.freeze`/`unfreeze` с `plugin` — теперь у встроенного плагина окна, а не хоста; в тестах хоста — `ProjectPlugins::freeze`.
- Шаг 14 (приёмка): `ProjectPlugins::reload`, `set_enabled` — точки для проверок жизненного цикла.
- Этап 5 (API управления): служба `plugins` — данные «плагины, состояние, журнал, метрики» (AG-2); отдать её API, не встроенному плагину, — вопрос этапа 5.
- Запись backlog «клиенты `lsp-…` под владельцем» (`0077`) закрыта этим шагом.

## 9. Вопросы владельцу

| № | Вопрос | Рекомендация |
| --- | --- | --- |
| 1 | Правка контракта 0.4.0: служба `plugins` для встроенных и шесть значков | Принять: без неё окно нарушило бы AR-3 |
| 2 | Выключение плагина хранится с ответами о разрешениях в каталоге данных (`disabled = true`), а не в настройках | Принять: выбор человека, агент этапа 5 не включает плагин правкой настроек |
| 3 | Встроенный плагин хоста `plugins` (Freeze/Unfreeze, `0079`) удалён, команды — у встроенного плагина окна; в сборке без него (AR-1) Freeze/Unfreeze нет в Find Action | Принять: окно и действия — один плагин; `ProjectPlugins::freeze` остаётся |
| 4 | `app.plugin-permissions` переименована в «Answer Plugin Permission Requests…»; «Review Plugin Permissions…» — действие окна со списком | Принять |
| 5 | Окно подробностей — слева (справа сузило бы редактор всех окон) | Принять |
