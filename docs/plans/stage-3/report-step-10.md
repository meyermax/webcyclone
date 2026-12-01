# Этап 3, шаг 10: npm

Дата: 2026-12-01. Станция «npm», ветка `s3-npm`. Требования: RUN-2, AR-1, AR-3, AR-4, AR-5, SEC-2, REL-1, UI-2, QA-3, QA-4. Причины решений — `docs/decisions/0060-npm.md`.

## Правка контракта (первым пунктом)

**Одна, узкая:** `icons.wit`, перечисление `action-icon` получило случай `terminal` (вопрос 24 `0050`). `generated.rs` — `sh scripts/update-plugin-api.sh`; журнал `CHANGELOG.md` (раздел 0.3.0: строка «восемь случаев», пункт «Добавлено»); справочник `GUIDE.md` (значки 0.3, кнопки окна, `busy`, `element`, запуск через оболочку, таблица «Кто что реализует»); проверки — `plugin_api_bindgen bindings` (типы = WIT) и `ui icons::tests::ui5_every_icon_of_the_contract_has_a_picture_in_both_themes` (у каждого значка контракта есть рисунок, контраст в обеих темах; список и сторож `match` дополнены). Кнопка окна Terminal — этот значок вместо буквы «T» (одна строка в `crates/builtin/terminal/src/lib.rs`). Рисунки свои: `crates/ui/assets/icons/tool-terminal.svg`, `package.svg` (значок `package` — окно npm и узлы пакетов — больше не из Lucide), описаны в `crates/ui/assets/icons/README.md`.

Вне WIT: в ядре — `ContextKeys::element`/`set_element`/`values`, `core::takes_element`, аргумент `element` в `CommandCatalog::run`/`run_here` (форма контракта та же: так `menus.wit` и описывал `element`).

## Что сделано

1. **Сторона ядра `tool-window.actions`** (`crates/ui/src/tool_windows/panel.rs`, `dock.rs`): кнопки окна в конце полосы заголовков его места, пока окно впереди; значок, подсказка и имя для читателя экрана — заголовок команды; нет команды — нет кнопки; недоступна по условию или нужен узел, а он не выбран, — неактивна; нажатие отдаёт фокус окну и запускает команду с контекстом окна и выделенным узлом, где бы фокус ни был.
2. **`element` по клавише, кнопке и из Find Action одинаково**: окно кладёт выделенный узел в свой контекст клавиш (`webcyclone:element` — условие такое имя написать не может), `context_keys` переносит его в `ContextKeys::element`, каталог команд ядра добавляет аргумент команде с текстовым параметром `element`, если его не дали. У каждого окна проекта — свой узел.
3. **`tree-node.busy`**: знак занятости вместо значка узла, читатель экрана слышит «In progress» (вместе со статусом git). Попутно: в строке дерева подпись больше не сжимается в ноль ради серого текста — сжимается серый текст (на снимке `@shop/web` и путь).
4. **Плагин `crates/builtin/npm`** (признак `builtin-npm` в `default`, строка в `builtin.rs` после `project-tree`, зависимость — только `webcyclone-plugin-api`, представлений нет): окно npm слева, дерево «пакет → скрипты»; обход проекта в фоне, события проекта без опроса; пределы — глубина 8, пакетов 5000, каталогов 50 000, ожидание первого обхода 3 с; сломанный `package.json`, пакет без скриптов, пустой проект; менеджер по lock-файлу; запуск во вкладке терминала с именем скрипта; «идёт» до конца запуска; Stop; повтор идущего = остановить и запустить в новой вкладке; SEC-2 и сборка без терминала — уведомления; источник Search Everywhere; команды `npm.toggle`, `npm.run`, `npm.stop`, `npm.refresh`; строки — `locales/en.toml`.
5. **Окружение запуска** (вопрос 8 `0050`, по рекомендации): поставщик терминала запускает каждую программу `terminals.run` через `$SHELL` входа и интерактивный (`-i -c`), программа и слова — отдельными словами после сценария, `exec`; нет программы — сообщение во вкладке и код 127. Одно место — `crates/builtin/terminal/src/shell.rs`, `run_command`; в `views/mod.rs` — вызов вместо прежней подстановки размера.
6. **Сценарный тест**: место `Place::Npm`, поле `State::scripts`, пара `ALIKE` (`ui.hide-active-tool-window` ≈ `npm.toggle` в окне npm), 41 группа `ways!` (после слияния с `main` — 48: рядом место `Place::Diff` шага 5); `keymap.rs` — четыре действия без сочетаний.
7. **Правка выхода** (`crates/app/src/projects.rs`, `quit_all`): Quit, пришедший после того, как первый Quit уже вышел, ничего не делает. Нашёл тест `projects::ed5_two_quits_in_a_row_…`: с новым плагином порядок задач сменился, и при зёрнах 0 и 1 второй Quit выходил второй раз (без плагина при зерне 0 тест проходил; падал ли он без плагина при других зёрнах — не проверено, вероятно, гонка была и раньше). После правки — зёрна 0–3 всех тестов `projects::` и `after_quit::` проходят.
8. Пример `crates/app/examples/npm` (кадр рендерера окна с идущим скриптом; `required-features` — npm и терминал), снимки, запись решения `0060`, справочник, журнал, три строки backlog.
9. Попутно в тестах: тестовый плагин `npm` в `application terminal.rs` переименован в `runner` (id занят встроенным); тест `interface::ui4_no_menu_has_an_item_that_is_not_an_action` разделён на три по местам (`…_1`, `_2`, `_3`) — с местами Npm и Diff он упёрся в предел nextest 180 с при загрузке 64 (отдельно 47–98 с; теперь 26–35 с каждый), как и предлагала строка backlog от 2026-11-27.

## Требование или пункт задания → чем проверено

Команды — из корня ветки, `cargo nextest run -p <пакет> --test <набор> <фильтр>`. Наборы приложения: `application` (`crates/app/tests/application`), `builtin` (`…/builtin`), `shell` (`…/shell`).

| Что | Чем проверено | Результат |
| --- | --- | --- |
| П.1, UI-2, AR-5. Кнопки окна по данным вклада: значок, подпись = заголовок команды, нет команды — нет кнопки, команда с `element` без выделения — неактивна, без `element` — активна; нажатие — команда с узлом, фокус в окне; фокус в редакторе — кнопка работает как в окне | `shell actions::ui2_the_buttons_in_the_title_of_a_window_run_their_commands_with_the_selected_node` (плагин-образец) | Проходит |
| П.1. `element` по клавише и из Find Action; другой узел после смены выделения | `shell actions::ui2_a_command_with_an_element_gets_the_selected_node_by_its_keys_and_from_find_action` | Проходит |
| П.1. Ядро: команда с текстовым `element` получает узел контекста, данный явно остаётся, без параметра или другого вида — без него; условие его не видит | `core commands::tests::ui2_a_command_with_the_parameter_element_gets_the_selected_node_of_the_context` | Проходит |
| П.1. «Идёт»: знак вместо значка, «In progress» читателю экрана, у других узлов — значок | `shell actions::ui2_a_busy_node_shows_that_it_is_and_says_so` | Проходит |
| П.1, UI-8. Два окна двух проектов: кнопка в одном и Find Action в другом запускают каждый свой выделенный скрипт | `application npm::ui2_ui8_each_of_two_windows_runs_the_script_selected_in_it` | Проходит |
| П.2, RUN-2. Пакеты корня, вложенные и рабочего пространства, корень первым; глубина 8 — да, 9 — нет; `node_modules` (и вложенный), `.git`, игнорируемое `.gitignore` — нет; вложенный `.gitignore` возвращает каталог | `builtin npm::run2_nested_packages_and_workspaces_are_found_but_not_the_ones_left_out` (3 зерна); модули `ignore::tests::*` | Проходят |
| П.2. Сломанный `package.json` — строка и столбец, остальные работают; без скриптов — без детей; без пакетов — объяснение | `builtin npm::run2_a_broken_package_and_one_without_scripts_and_none_at_all`; `application npm::run2_a_project_without_a_package_says_so`, `…lists_the_packages_and_their_scripts`; модули `json::tests::*`, `package::tests::*` | Проходят |
| П.2, AR-4. 5010 пакетов: обход в фоне, верхний уровень 5000 + заметка «Only the first 5000 packages are shown», свёрнуты (ядро не спрашивает детей), скрипты пакета, Reload | `builtin npm::ar4_run2_thousands_of_packages` | Проходит (весь тест ~6 с в debug, со сборкой 10 тыс. файлов в памяти) |
| П.2. Изменение, появление, исчезновение `package.json`, каталога с пакетами, `.gitignore`, `node_modules` — по событиям, без опроса; Reload Scripts — то, что изменилось без события | `builtin npm::run2_the_events_of_the_project_keep_the_packages` (5 зёрен); `application npm::run2_a_change_of_a_package_json_on_the_disk_changes_the_window` (настоящий диск, наблюдатель проекта) | Проходят |
| П.3. Менеджер по lock-файлу: `pnpm-lock.yaml`, `yarn.lock`, `bun.lockb`, `bun.lock`, `package-lock.json`, без lock-файла — `npm`; два в каталоге — порядок; ближайший вверх; lock-файл, появившийся позже; каталог запуска — пакета (с пробелом и кириллицей) | `builtin npm::run2_each_manager_runs_by_its_lock_file` (3 зерна); `manager::tests::*` | Проходят |
| П.3. Enter по скрипту — вкладка с его именем, `pnpm run dev` в `packages/web`; узел «идёт»; Stop кнопкой — конец, вкладка остаётся; Run кнопкой — скрипт корня; конец с кодом снимает «идёт»; повтор идущего — первый остановлен, новая вкладка | `application npm::run2_a_script_runs_in_a_tab_of_its_name_and_is_busy_until_it_ends`; `builtin npm::run2_a_script_is_busy_until_its_run_ends` (5 зёрен), `…only_a_script_runs` | Проходят |
| П.4. Настоящая `zsh` пользователя с домом во временном каталоге; подставной `pnpm` виден только через `.zshrc`; слова: `run`, `сборка 'x' "y"`; каталог `пакеты/веб сайт`; код 0 и 3 | `application npm_real::run2_a_real_script_runs_through_the_shell_of_the_user_with_its_words_as_they_are` | Проходит |
| П.4, REL-1. Stop и Ctrl+C во вкладке завершают настоящий скрипт (`sleep 30`), конец без кода | `application npm_real::run2_rel1_a_real_script_ends_by_stop_and_by_ctrl_c` | Проходит |
| П.4. Нет менеджера в `PATH` — «yarn is not found in the PATH of /bin/zsh…», код 127 | `application npm_real::run2_a_manager_that_is_not_there_says_so_in_the_tab` | Проходит |
| П.4. Форма команды: оболочка, `argv0` входа, `-i -c`, слова после сценария как есть, каталог, окружение, размер | `terminal shell::tests::run2_a_run_goes_through_the_login_shell_with_its_words_as_they_are`; `application terminal::run2_sec2_a_run_of_another_plugin_has_a_tab_of_its_own` (обновлён: запуск через оболочку) | Проходят |
| П.5, SEC-2. Недоверенный: скрипты видны, не запускаются ни из окна, ни из Search Everywhere; уведомление с причиной и кнопкой «Trust Project…» → вопрос ядра; доверие снято при идущем — повтор отказан и идущий не остановлен | `application npm::sec2_a_script_of_a_project_that_is_not_trusted_does_not_run`; `builtin npm::sec2_ar1_a_script_runs_only_in_a_trusted_project_with_a_terminal` | Проходят |
| П.5, AR-1. Без плагина терминала — уведомление «this build has no terminal» | `application npm::ar1_without_the_terminal_a_script_says_that_it_cannot_run`; там же в `builtin` | Проходят |
| П.6. Search Everywhere: по имени скрипта и пакета («web сбор»), лучшие первыми, выбор запускает | `application npm::run2_search_everywhere_finds_a_script_and_runs_it`; `builtin npm::run2_the_search_finds_the_scripts`; `search::tests::*` | Проходят |
| П.7. Каждое действие меняет состояние в каждом месте, где доступно; палитра, клавиши пользователя; место `Place::Npm` | `application scenario::*` (45 тестов) | Проходят |
| П.7. Сочетаний нет — в данных эталона нет | `application keymap::ui1_every_action_of_the_registry_has_a_shortcut_on_every_platform` (`WITHOUT_SHORTCUT`) | Проходит |
| П.8. Значки контракта в обеих темах, свои рисунки в ресурсах | `ui icons::tests::*` (4) | Проходят |
| AR-1, AR-3. Плагин зависит только от `webcyclone-plugin-api`; нет `unsafe`, запретов Clippy; строки в ресурсах | `app policy` (`architecture`, `disk`, `strings`); сборки без каждого плагина — `ci.sh` | Проходят |
| QA-4. Тексты дерева — из `locales/en.toml` плагина, каждый ключ использован | `npm texts::tests::qa4_the_texts_are_the_ones_of_the_resources`; `policy strings::qa4_every_used_string_has_an_english_text_and_every_text_is_used` | Проходят |

## Скорость и AR-4

Отдельных замеров не делал (`--benchmark` и окно с фокусом запрещены правилами этапа; замеры набора — шаг 11). Что сделано, чтобы окно и ввод не ждали чтения пакетов, и чем это проверено:

- Панель окна спрашивает содержимое у плагина вызовом с пределом и рисует «Loading…» до ответа (ядро, этап 2). Плагин читает диск только в фоновой задаче `npm.scan` через службы ядра; обработчики событий (50 мс) только записывают, что изменилось; первое содержимое ждёт конца первого обхода не дольше 3 с (`background.sleep`), потом отдаёт что есть и обновляет окно сам.
- Поиск идёт по снимку в памяти, отдаёт поток каждые 2000 скриптов: новое нажатие бросает его на ближайшем `await`.
- 5010 пакетов (`builtin npm::ar4_run2_thousands_of_packages`): пакеты свёрнуты — ядро не спрашивает 5000 уровней скриптов; строки рисует `uniform_list` (видимые, а не все). Весь тест — около 6 с в debug-сборке на занятой машине, вместе со сборкой 10 тысяч файлов памяти и полным обходом.
- Терминал: запуск через оболочку пользователя — тот же процесс в псевдотерминале, что и раньше; поток вывода не изменился (замеры шага 9).

## Мутации

Скрипт меняет строку продукта во временной копии, прогоняет названный тест (`cargo nextest run`), возвращает файл из копии с новым временем изменения; после всех `git status` тот же, следов мутаций нет (поиск по тексту). **31 из 32 поймана сообщением, одна (16) — пределом времени nextest; одна (4) равносильна и заменена (4b).** В первом прогоне не пойманы 4: тест менеджеров не имел каталога с `pnpm-lock.yaml` и `yarn.lock` вместе (8 — тест усилен: каталоги со всеми четырьмя, с yarn и bun, с bun и npm); мутация 24 не ломала разобранные тестом тексты (заменена на 24b); 16 (конец запуска не слышен) вешает задачу ожидания — тест падает по пределу nextest, добавлена 16b с сообщением.

| № | Поломка | Тест | Сообщение |
| --- | --- | --- | --- |
| 1 | Каталог команд не даёт `element` | `core commands::tests::ui2_a_command_with_the_parameter_element_…` | `left: ["run a.run", …] right: ["run a.run element", …]` |
| 2 | Узел окна остаётся ключом контекста | `shell actions::ui2_a_command_with_an_element_gets_the_selected_node_by_its_keys…` | `left: ["sample.run"] right: ["sample.run a"]` |
| 3 | Кнопка активна без выделения | `shell actions::ui2_the_buttons_in_the_title_…` | `("Run the Sample Node", false)` вместо `true` |
| 4 | Кнопка берёт контекст фокуса, а не окна | то же | Не поймана: равносильна — кнопка сначала отдаёт фокус окну |
| 4b | Кнопка не отдаёт фокус окну | то же | `the window has the focus` |
| 5 | Кнопка для команды, которой нет | то же | лишняя кнопка в списке |
| 6 | «Идёт» рисует значок | `shell actions::ui2_a_busy_node_shows_that_it_is_and_says_so` | `one mark, in place of the icon of build: 0` |
| 7 | «Идёт» не слышно | то же | `("build", None)` вместо `Some("In progress")` |
| 8 | yarn раньше pnpm в одном каталоге | `builtin npm::run2_each_manager_runs_by_its_lock_file` (после усиления) | список запусков с `yarn` вместо `pnpm` |
| 9 | Lock-файл только своего каталога | то же | `npm run build` у `yarn/packages/deep` |
| 10 | `node_modules` обходится | `builtin npm::run2_nested_packages_…` | `x [node_modules/x/package.json]` в списке |
| 11 | `.gitignore` не читается | то же | `x [dist/package.json]` в списке |
| 12 | На уровень глубже предела | то же | `…/h/i/package.json` в списке |
| 13 | Нет проверки доверия до остановки идущего | `builtin npm::sec2_ar1_…` | `neither a stop nor a run: left: [("stop", …)]` |
| 14 | Повтор не останавливает идущий | `builtin npm::run2_a_script_is_busy_…` | `left: ["t", "t"] right: ["stop", "t", "t"]` |
| 15 | Запуск не записан («идёт» нет) | то же | `"dev [vite]"` вместо `"dev [vite] busy"` |
| 16 | Конец запуска не слышен | то же | Тест повис, `TIMEOUT` nextest через 180 с (без сообщения) |
| 16b | Конец запуска не обновляет окно | `application npm::run2_a_script_runs_in_a_tab_…` | `assertion failed: !running.scripts()…ends_with("busy")` |
| 17 | Изменённый `package.json` не читается | `builtin npm::run2_the_events_…` | `left: ["a [1]"] right: ["a [1]", "b [2]"]` |
| 18 | Удалённый пакет остаётся | то же | `api [apps/api/package.json]` в списке |
| 19 | Поиск не смотрит имя пакета | `builtin npm::run2_the_search_finds_the_scripts` | `left: 0 right: 1` |
| 20 | Нет заметки о лишних пакетах | `builtin npm::ar4_run2_thousands_of_packages` | `the packages and the note: 5000` |
| 21 | Без интерактивной оболочки | `application npm_real::run2_a_real_script_…` | `ended Some(127)`, «pnpm is not found in the PATH of /bin/zsh» |
| 22 | Слова программы склеены и разбиты по пробелам | то же | нет `word=[сборка 'x' "y"]` |
| 23 | Нет проверки программы | `application npm_real::run2_a_manager_that_is_not_there_…` | `zsh:1: command not found: yarn` вместо нашего текста |
| 24 | Запятая перед `}` сразу после значения | `npm package::tests::…` | Не поймана: тексты теста с переводом строки после запятой; заменена |
| 24b | Запятая перед концом объекта — JSON | `npm json::tests::run2_what_is_not_json_…`, `package::tests::…` | `unwrap_err() on an Ok value: Object([("a", String("1"))])` |
| 25 | Пустой проект без объяснения | `application npm::run2_a_project_without_a_package_says_so` | `left: [] right: ["No package.json in the project …"]` |
| 26 | Окно не кладёт узел в контекст | `application npm::ui2_ui8_each_of_two_windows_…` | `left: [] right: ["beta*"]` |
| 27 | Enter по скрипту ничего не делает | `application npm::run2_a_script_runs_in_a_tab_…` | `left: [] right: ["dev*"]` |
| 28 | Уведомление без кнопки доверия | `builtin npm::sec2_ar1_…` | `left: 0 right: 1` |

## Снимки

`docs/plans/stage-3/evidence/step-10-npm-light.png` и `step-10-npm-dark.png`: окно npm слева (впереди места, где Project и Structure), в заголовке — кнопки Run (зелёный треугольник), Stop (красный квадрат), Reload; дерево: `shop` с `build`/`test`, сломанный `api` со значком ошибки и путём (полный текст ошибки — в сером тексте, на снимке обрезан шириной окна), `@shop/ui` без скриптов, `@shop/web` и его `dev` со знаком «идёт» (выделен), `build`, `preview`; внизу — окно Terminal со своим значком на полосе и вкладкой «dev», в которой подставной `pnpm` (известен только `.zshrc`) печатает вывод сервера разработки. Это **кадры рендерера GPUI** (`Window::render_to_image`, программа `crates/app/examples/npm`), не снимки экрана: окно запущено без фокуса и кадров экрана не получает (как на шагах 4, 7, 9). Карточка «The TypeScript language server is not found» — проект снимка без сервера. Процессов после снимков не осталось (`ps`).

## Что нужно следующим шагам

- **Шаг 11**: сочетаний у `npm.toggle`, `npm.run`, `npm.stop`, `npm.refresh` нет — в данных эталона (`crates/core/keymaps`, `keymap-pending.toml`) их нет; если они найдутся в раскладке OpenIDEA — внести (строки `WITHOUT_SHORTCUT` в `crates/app/tests/application/keymap.rs` убрать). Настройка оболочки (`shell::program`) теперь действует и на запуски скриптов (`shell::run_command`).
- **Шаг 8** (список stash и др.): кнопки окна, «идёт» и `element` готовы, правила — `GUIDE.md`, «Окна инструментов». Команда с `element` должна быть с условием своего окна, иначе сценарный тест потребует, чтобы она меняла состояние везде.
- **Сценарный тест**: место `Place::Npm` делает скрипт `build` идущим (доверие снимается после запуска) — новые действия окон увидят его; групп `ways!` — 48 (333 пары места и действия).
- **Шаг 12**: ручная проверка ниже.

## Новые зависимости

Нет. Плагин зависит только от `webcyclone-plugin-api`; в `Cargo.lock` добавлен только наш пакет `webcyclone-builtin-npm`. `cargo deny` — см. «Проверка рабочего пространства».

## Вопросы владельцу

1. **Оболочка входа и интерактивная** (вопрос 8 `0050`, по рекомендации): скрипт идёт через `$SHELL -i -c …` с `argv0` `-zsh`, чтобы видеть `PATH` из `.zshrc` (`nvm`, `fnm`); только оболочка входа (`.zprofile`) `nvm` из `.zshrc` не увидела бы. Цена: что `.zshrc` печатает или спрашивает, видно во вкладке скрипта; `cd` в `.zshrc` меняет каталог запуска. Оставить так или запускать только оболочкой входа?
2. **Повтор идущего скрипта**: идущий останавливается, новый — в новой вкладке, прежняя вкладка остаётся с концом. Эталон перезапускает в той же вкладке — в контракте `terminals` такого нет. Так оставить до точки «перезапустить в той же вкладке»?
3. **Тексты внутри дерева** («No package.json in the project», ошибки `package.json`) плагин берёт из своего английского ресурса: у `tree-node` нет текста ресурсов, и плагин не знает языка интерфейса. Добавить `message` в метки узла (как у `pick-label`) на этапе 4, когда появятся другие языки? (Строка backlog.)
4. **Место окна npm** — слева, за деревом проекта (плагин зарегистрирован после `project-tree`, иначе дерево пряталось бы за ним при старте). Эталон держит npm там же?
5. **«Идёт» у пакета**: занятым показан и узел пакета, пока идёт любой его скрипт (видно и в свёрнутом пакете). Контракт говорит об узле скрипта — так оставить?

## Что проверить руками в установленном приложении

Синтетического ввода через ОС у станции нет, поэтому это — за владельцем, после пересборки `/Applications/WebCyclone.app`:

1. Проект с `package.json` и рабочими пространствами: кнопка npm на левой полосе (значок коробки) или Find Action «npm» — окно со списком пакетов и скриптов, у скриптов серым — команда; `node_modules` и `dist` из `.gitignore` не видны.
2. Двойной щелчок или Enter по скрипту — внизу вкладка терминала с именем скрипта; приложение открыто из Dock: скрипт видит `node` из `nvm`/`fnm`/`volta` (например, скрипт `"v": "node -v"`); каталог — каталог пакета; в конце — «Process finished with exit code N».
3. Пока скрипт идёт — знак вместо значка у скрипта и пакета; кнопка Stop и Ctrl+C во вкладке завершают его, знак уходит; Run на идущем — новая вкладка, прежний остановлен.
4. Кнопки Run и Stop неактивны без выделения; подсказка кнопок — их названия; Reload Scripts.
5. Недоверенный проект: Enter по скрипту — уведомление с причиной и кнопкой «Trust Project…», после доверия — запускается.
6. Двойной Shift, набрать имя скрипта (или «имя-пакета имя-скрипта») — строка со скриптом, Enter запускает.
7. Правка `package.json` в редакторе и сохранение, новый пакет из терминала (`mkdir`, `npm init -y`) — окно обновляется само; сломанная запятая — узел с текстом ошибки, строкой и столбцом.
8. Менеджер без установки (например, `yarn.lock` без `yarn`) — во вкладке «yarn is not found in the PATH of …», код 127.
9. Кнопка окна Terminal на нижней полосе — значок терминала вместо «T»; обе темы.
10. VoiceOver: у идущего скрипта после имени — «In progress»; у кнопок заголовка — их названия.
11. Ваш `.zshrc`: печатает ли он что-то, спрашивает ли (oh-my-zsh), — то же появится во вкладке скрипта.

## Что не сделано и не проверено

- **В настоящем окне руками — не проверено**: щелчки, клавиши через ОС, VoiceOver, настоящий `nvm`/`fnm` пользователя, настоящие `pnpm`/`yarn`/`bun`/`npm` (сети нет — подставной менеджер). Проверено функциями вида на тестовой платформе GPUI, настоящей `zsh` с домом во временном каталоге и кадрами рендерера; список для владельца — выше.
- **`fish`, `bash` и другие оболочки** как `$SHELL` — не проверены: на машине `zsh`; сценарий `fish` написан по документации, тест есть только на форму команды.
- **Linux и Windows** не собирались (как на шаге 9).
- **Замер кадра и набора** с окном на тысячи пакетов — не делал (правила этапа, шаг 11); ограничение работы кадра — `uniform_list` и свёрнутые пакеты, проверено тестом 5010 пакетов на число узлов.
- Поля `workspaces` и `pnpm-workspace.yaml` не читаются: пакеты рабочих пространств находит обход; пакет глубже 8 каталогов или в каталоге из `.gitignore` не найдётся.
- Подсказки у узла (команда скрипта) в контракте нет — команда показана серым текстом после имени.

## Проверка рабочего пространства

Загрузка машины — 30–64 (соседние станции).

1. По отдельности: модули плагина (13), `core` (с тестом `element`), `ui` (значки), `shell actions` (3), `builtin npm` (9), `application npm` (8), `npm_real` (3), `scenario` (45), `policy`, `plugin_api` — проходят.
2. Первый полный прогон тестов приложения: падали тесты, которые предполагали дерево проекта впереди левого места (окно npm регистрировалось раньше дерева — порядок в `builtin.rs` исправлен), списки плагинов в тестах регистрации и старта, `WITHOUT_SHORTCUT`, тестовый плагин `npm` в `terminal.rs`, сценарий (нет места для `npm.run`, мало групп) и `projects::ed5_two_quits_…` (гонка выхода, исправлена в `quit_all`: при зёрнах 0–8 проходит). Тесты `lsp acceptance::*` один раз не скачали TypeScript («curl: (56) Failure writing output to destination» — в кэш `target/tmp/lsp-downloads` писали параллельные тесты этой рабочей копии); в следующих прогонах `ci.sh` они прошли.
3. Мутации — раздел «Мутации»; `git status` после них тот же.
4. `sh scripts/ci.sh` №1 — упал Clippy (два замечания в новых тестах), №2 — `cargo fmt`; №3: `ci.sh: all steps passed` — 1850 тестов прошли, 9 пропущены; `cargo deny` — `advisories ok, bans ok, licenses ok, sources ok`; лицензии третьих сторон совпадают; сборки и Clippy без каждого встроенного плагина (в том числе без `npm`) и без всех — проходят. После него — коммит работы `2435858`.
5. `git merge main` (влиты «Дифф» шага 5 и разбор простоев терминала): конфликты в `keymap.rs` (`WITHOUT_SHORTCUT`), `scenario.rs` (`ALIKE`), `support.rs` (места `Diff` и `Npm`) — взяты обе стороны; пар места и действия стало 333 — групп `ways!` 48.
6. `sh scripts/ci.sh` №4 на слитом дереве: превысил предел 180 с один тест — `interface::ui4_no_menu_has_an_item_that_is_not_an_action` (отдельно проходит за 47–98 с: два новых места); тест разделён на три по местам. №5: `ci.sh: all steps passed` — 1909 тестов прошли, 9 пропущены; `cargo deny` чист; лицензии совпадают; сборки и Clippy без каждого плагина и без всех — проходят. После него — коммит слияния `b4397e5`.

Отчёт дописан после прогона №5 (во время прогона его черновик лежал на диске); после последних правок текста — `cargo nextest run -p webcyclone-app --test policy`: 43 из 43.

Своих процессов после работы не осталось (`ps`: ни примера, ни оболочек, ни `sleep` подставного менеджера, ни `nextest` этой станции).
