# Этап 2а, шаг 2: окна проектов и команды

Дата: 2026-11-29. Ветка `s2a-tabs`, начата на `4438188` (шаг 1 влит). Требования: UI-8 (новое требование владельца), UI-1, AR-4, QA-4. Решения — `docs/decisions/0040-project-tabs.md`. Контракт (WIT) и `third_party/` не менялись; в ядре (`crates/core`) — только наборы по умолчанию (`keymaps/*.toml`) и их тест.

## Итог

**Системные вкладки macOS не сделаны: GPUI 0.3.14 сам прячет полосу вкладок системы.** Окна проектов группируются во вкладки (проба: `merge_all_windows`, вкладка выбирается активацией, заголовок окна — заголовок вкладки), но полоса не рисуется ни без меню, ни с меню «Window»: `add_titlebar_accessory_view_controller` в `gpui-pre-macos/src/window.rs` ставит ей `setHidden` и высоту 0 («since we render our own»). Без правки GPUI вкладку позади не увидеть и щелчком не достать, поэтому каждый проект — своё окно, как на Windows и Linux; что нужно для вкладок после правки, проверено пробой и записано в `0040`. Вопрос владельцу — ниже.

Остальное сделано: Open Project… (системный выбор каталога), Recent Projects (палитра, файл недавних в каталоге данных пользователя), Close Project, Next и Previous Project по кругу, тот же каталог второй раз — его окно впереди, окно без проекта (запуск без каталога, закрыт последний проект), выход Cmd+Q с одним вопросом, каталоги от системы (`open -a` проверен в настоящем окне; перетаскивание на значок в Dock и «Open With» идут в тот же обработчик, настоящим вводом не проверены), заголовки окон с различением тёзок, пакет без скрипта-запускателя с каталогами как документами.

| Пункт задания | Сделано | Где |
| --- | --- | --- |
| 1. Системные вкладки | **Нет** (GPUI прячет полосу). Проба в настоящем окне; отдельные окна; заголовок — имя каталога, у тёзок — с каталогом выше; порядок `projects()` — по вкладкам системы, где они есть | `crates/app/src/tabs.rs`, `projects::window_options`, `0040` |
| 2. Команды | `app.open-project`, `app.recent-projects`, `app.close-project`, `app.next-project`, `app.previous-project` — вклад плагина `app`, видны в Find Action; сочетания эталона и три исключения по `0026` | `crates/app/src/{plugin,projects,open,recent,recent_palette}.rs`, `crates/core/keymaps/*` |
| 3. Тот же каталог | Командой, из недавних, от системы, через ссылку — окно его проекта впереди, второго набора нет | `open::open_directory` |
| 4. Окно без проекта | Две кнопки с сочетаниями, тема пользователя, строки в ресурсах; свой малый реестр процесса; заменяется проектом; Find Action там нет (backlog) | `crates/app/src/welcome.rs` |
| 5. Закрытие | Close Project и кнопка окна — вопрос о документах проекта; последний — окно без проекта; закрытие окна без проекта — выход; Cmd+Q — один вопрос | `projects::{close_button, teardown, quit_all}` |
| 6. Каталоги от системы | `on_open_urls` → `open_from_system`; при запуске — до решения об окне без проекта; файл — сообщение; `install-macos.sh` без запускателя, `public.folder`, идентификатор и имя из окружения | `application::{run, launch_any}`, `open.rs`, `scripts/install-macos.sh` |
| 7. Windows и Linux | Тот же код, отдельные окна, `ctrl-alt-]` и `ctrl-alt-[` | не запускалось |

## Сочетания (сверены с данными OpenIDEA, коммит из `NOTICE`)

| Команда | Эталон | macOS | Windows и Linux |
| --- | --- | --- | --- |
| Open Project… | `file.openProject`: ⌘⌥⇧O; на Windows нет | `alt-cmd-shift-o` | **исключение**: в эталоне нет |
| Recent Projects | нет | **исключение** | **исключение** |
| Close Project | нет | **исключение** | **исключение** |
| Next Project | `window.next`: ⌘⌥Grave / Ctrl+Alt+] | `` alt-cmd-` `` | `ctrl-alt-]` |
| Previous Project | `window.previous`: ⌘⌥⇧Grave / Ctrl+Alt+[ | `alt-cmd-~` (Shift с Grave macOS сообщает как ~) | `ctrl-alt-[` |

План называл Cmd+O: в эталоне Cmd+O — Go to Class (`navigate.gotoClass`, он в `keymap-pending.toml`), поэтому взято сочетание `file.openProject`. Исключения записаны в `WITHOUT_SHORTCUT` теста `keymap.rs` с причинами.

## Что менялось вне `crates/app/src`

| Файл | Что | Зачем |
| --- | --- | --- |
| `crates/ui/src/main_window.rs`, `lib.rs` | `open_main_window` принимает `WindowOptions`; `main_window_options`; `open_palette`, `close_palette`, `palette` — публичные | Шов (а); палитра Recent Projects над окном проекта |
| `crates/ui/src/messages.rs` | `show_messages` для окна, которое не главное; `MessageRequests: Clone` | Сообщения окна без проекта |
| `crates/editor/src/tabs.rs`, `lib.rs` | `QUIT_QUESTION_TITLE_ID` у заголовка вопроса | Сценарий различает «перед выходом» и «перед закрытием проекта» |
| `crates/builtin/themes/src/lib.rs` | `themes()` — только темы, без команды | Тема пользователя в окне без проекта |
| `crates/core/keymaps/default-*.toml`, `crates/core/src/keymap/tests.rs` | Сочетания новых команд; список согласованных привязок в тесте ядра | UI-1 |
| Тесты других крейтов и примеры | Вызовы `open_main_window` с параметрами окна | Подпись функции |

## Проверка

Тесты — в безоконном приложении (`crates/app/tests/application/project_windows.rs`, 12 новых), модульные (`recent.rs` 3, `tabs.rs` 2, `open.rs` 1, `cli.rs` 2 — один из них переименованный прежний), сценарий приёмки этапа 1 с новыми действиями. Выбор каталога системы подменяет тестовая платформа (`simulate_path_prompt_response`), каталоги от системы — вызов обработчика `open_from_system`, запуск — `launch_any`, как его зовёт `run`.

| Что | Тест | Результат |
| --- | --- | --- |
| Open Project…: система спрошена об одном каталоге, отмена ничего не меняет (`State` до и после равны), каталог открылся проектом впереди, недавние — он первым | `ui8_open_project_asks_for_one_directory_and_opens_it_in_front` | Прошёл |
| Тот же каталог: Open Project…, Recent Projects, от системы, через символьную ссылку — окно проекта впереди, проектов и окон по-прежнему два | `ui8_the_same_directory_brings_its_project_to_the_front_by_every_way` | Прошёл |
| Недавние: порядок, «open», пропавший каталог «not on the disk» и не открывается (Enter идёт к первому, что можно открыть), закрытый открывается, открытый выходит вперёд, поиск по части пути и имени, «No project matches», Escape | `ui8_recent_projects_marks_what_is_open_and_what_is_gone` | Прошёл |
| Без каталога данных — список этого запуска, ничего не пишется | `ui8_without_a_directory_of_data_the_recent_projects_are_of_this_run` | Прошёл |
| Испорченный файл недавних: запуск не мешает, палитра говорит почему, следующий проект пишет файл заново | `ui8_a_broken_list_of_recent_projects_stops_nothing`; модульные `ui8_a_broken_file_is_written_anew`, `ui8_the_list_puts_the_last_project_first_once`, `ui8_writers_at_once_lose_no_project` (8 писателей с отдельными дескрипторами, по 5 проектов: 40 из 40) | Прошли |
| Next и Previous Project по кругу при одном, двух, трёх проектах — сочетаниями | `ui8_next_and_previous_project_go_round` | Прошёл |
| Close Project с несохранённым: Cancel оставляет, Do Not Save закрывает без записи, Save All пишет и закрывает; вопрос только о документах проекта, с заголовком «…before closing the project?»; другой проект с его изменением остаётся | `ui8_close_project_asks_about_its_documents` | Прошёл |
| Закрыт последний — окно без проекта, приложение живо; из него Recent Projects (щелчок и Enter) и Open Project… открывают проект на его месте (окно одно) | `ui8_the_last_project_closed_leaves_the_window_without_a_project`; поменявшиеся ожидания: `documents::ed5_the_close_button_of_the_window_asks_the_same`, `window::app_quits_when_the_last_window_closes_and_not_earlier` | Прошли |
| Окно без проекта при запуске: не текущий каталог, тема пользователя (тёмная), Open Project… по ⌥⇧⌘O и щелчком, отмена — окно остаётся, Cmd+Q выходит, закрытие окна — выход | `ui8_the_window_without_a_project_at_the_start` | Прошёл |
| Заголовки окон: имя каталога; тёзки — с каталогом выше; после закрытия тёзки — снова имя | `ui8_namesakes_are_told_apart_by_the_directory_above`; модульный `ui8_a_window_is_called_by_its_directory_and_namesakes_by_their_parents` | Прошли |
| Каталоги от системы в работающем приложении: каталог — проект впереди; файл — не открыт, сообщение «it is a file: WebCyclone opens a directory as a project» в окне впереди; не `file://` — не открыт | `ui8_the_system_sends_directories_to_the_running_application`; модульный разбор URL (`%`-коды, кириллица, `localhost`, косая в конце) | Прошли |
| Запуск системой: с каталогом — проект, окна без проекта не было ни разу (ни одно окно не закрывалось); каталог командной строки и от системы — оба; файл — окно без проекта с сообщением | `ui8_the_system_starts_the_application_with_a_directory` | Прошёл |
| Порядок вкладок системы, где окна сгруппированы | модульный `ui8_the_projects_follow_the_order_of_the_tabs` | Прошёл |
| Командная строка: без каталога — нет проекта; `-psn_*` пропускается | `ui8_cli_opens_the_given_directory_or_none`, `ui8_cli_ignores_the_serial_number_of_the_process_of_macos` | Прошли |
| Сценарий этапа 1 с пятью новыми действиями: `State` знает окно проекта, окно без проекта, вопрос системы о каталоге, строки Recent Projects (каталог теста — `<project>`), заголовок вопроса; Next и Previous — в `MAY_CHANGE_NOTHING` (в месте один проект, он и следующий); 165 пар — две группы `ways!` (`_23`, `_24`); ключей пользователя — ещё 35 (`ctrl-alt-cmd-f*`) | `scenario::*` (28 тестов) | Прошли |
| У каждой команды сочетание или исключение | `keymap::ui1_every_action_of_the_registry_has_a_shortcut_on_every_platform`, `ui1_every_binding_of_the_default_keymaps_runs_an_action_of_the_registry` | Прошли: конфликтов и занятых системой сочетаний нет на macOS, Windows, Linux |
| Несколько `SEED` | `SEED=1, 7, 42, 1000`: новые тесты, `projects`, `documents`, `startup`, `keymap`, `window` (54 теста); `SEED=3, 11`: `scenario`, `interface` (32) | Все прошли |
| Все тесты и проверки | `sh scripts/ci.sh` | На слитом с `main` дереве: все шаги прошли, 1429 тестов прошли, 3 пропущены (как до шага), clippy, форматирование, политика зависимостей, лицензии, сборки и clippy без каждого встроенного плагина и без всех (AR-1). Прогоны до слияния падали по одному тесту, не связанному с шагом и известному как нестабильный под нагрузкой (средняя 46–85): `lsp acceptance::nav3_…` дважды (сервер ответил раньше, чем тест увидел «TypeScript: starting»), `app-benchmark launch::qa1_typing_with_the_server…` (мало процессора у `perl`), `core processes::rel1_a_process_killed_in_its_first_milliseconds…` (13,8 с, ловушка 10г); каждый отдельно прошёл, следующий полный прогон — зелёный. Сам шаг дважды ловил CI: форматирование и clippy сборки без плагина тем (`type_complexity`) — исправлено |

### Проверка возвратом ошибки

Скрипт вне репозитория: правка на месте, нужные тесты, файл обратно из копии с обновлением времени; после прогона исходники сверены с сохранённой копией изменений — совпали.

| Ошибка в коде | Упал тест |
| --- | --- |
| Open Project… разрешает файлы | `ui8_open_project…`: «one directory» |
| Тот же каталог не выводится вперёд | `ui8_the_same_directory…`: «Open Project…» |
| Новый проект в конец списка недавних в памяти | **Не упал** в первом прогоне: после записи память заменяется списком файла. Добавлен `ui8_without_a_directory_of_data…` (без файла) — упал |
| Новый проект в конец списка в файле | `ui8_the_list_puts_the_last_project_first_once`, `ui8_open_project…` («the last one first») |
| Без каталога данных список заменяется последним проектом (нашлось при усилении теста, исправлено) | `ui8_without_a_directory_of_data…` |
| Пропавший каталог не помечается | `ui8_recent_projects_marks…` |
| Previous Project идёт вперёд | `ui8_next_and_previous_project_go_round` |
| Закрыт последний — окна без проекта нет | `ui8_the_last_project_closed…`, `ed5_the_close_button…`, `app_quits_when_the_last_window_closes…` |
| Кнопка закрытия окна — выход | `ed5_the_close_button…` |
| Тёзки не различаются | `ui8_namesakes…`, `ui8_a_window_is_called…` |
| Заголовки не обновляются после закрытия | `ui8_namesakes…` |
| Файл открывается как проект | `ui8_the_system_sends_directories…` |
| Окно без проекта при запуске системой с каталогом | **Не упал** в первом прогоне: окно тут же закрывалось открывшимся проектом. Тест теперь записывает закрытые окна — упал: «not even for a moment» |
| В окне без проекта нет тем | `ui8_the_window_without_a_project_at_the_start`: «the theme of the user» |
| Ошибка чтения файла недавних не запоминается | `ui8_a_broken_list…`: «the palette says why it is empty» |
| Запись без блокировки | `ui8_writers_at_once_lose_no_project` (потеряны проекты) |
| `-psn_` не пропускается | `ui8_cli_ignores…` |
| URL без раскодирования `%` | `ui8_the_system_sends_file_urls_of_directories` |
| Порядок вкладок не учитывается | `ui8_the_projects_follow_the_order_of_the_tabs` |
| В реестре окна без проекта нет Open Project… | `ui8_the_window_without_a_project_at_the_start`, `ui1_every_binding_of_the_default_keymaps…` |
| Без каталога — текущий каталог | `ui8_cli_opens_the_given_directory_or_none` |
| Окно без проекта не закрывается, когда проект открылся | `ui8_the_last_project_closed…` |

Итого 22 ошибки, все пойманы (две — после усиления тестов).

## Настоящее окно

Экран включён: снимки — окна на экране по номеру окна процесса (`screencapture -l`), не кадры рендерера. Синтетического ввода через ОС нет: клавиши подаются изнутри процесса (`crates/app/examples/window_pictures`), перетаскивание каталога на значок в Dock — вызовом того же обработчика, что зовёт система (`open_from_system`, тесты); настоящим перетаскиванием **не проверено**. «Open With» в Finder **не проверено** (нужен щелчок мышью).

| Что | Как | Результат |
| --- | --- | --- |
| Проба вкладок | Временный пример на GPUI без приложения (`evidence/step-2a-tabs-probe.rs.txt`, журнал `…-log.txt`) | Второе окно с тем же идентификатором — отдельное окно; `merge_all_windows` — четыре окна в одной группе (`tabbed_windows`: `alpha, gamma, beta — renamed, epsilon`), на экране одно окно, полосы вкладок нет (`evidence/step-2a-probe-four-tabs-without-a-bar.png`); с меню «Window» — так же; `activate_window` вкладки позади выводит её на экран; обход с подменой идентификатора оставляет вынесенное окно отдельно |
| Пакет проверки | `WEBCYCLONE_BUNDLE_ID=dev.webcyclone.check WEBCYCLONE_BUNDLE_NAME=WebCycloneCheck sh scripts/install-macos.sh <scratchpad>/apps` | Собран: `CFBundleExecutable = webcyclone-bin`, `CFBundleDocumentTypes` с `public.folder` (`Alternate`), подпись ad hoc. `/Applications/WebCyclone.app` не трогался |
| Запуск системой с каталогом | `open -n -a <полный путь>/WebCycloneCheck.app --env WEBCYCLONE_CONFIG_DIR=<свой> <alpha>` | Процесс без аргументов (каталог пришёл через `openURLs`), одно окно «alpha». Опрос окон по PID каждые ~0,1 с во время запуска с `gamma`: 3 опроса без окон, затем только «gamma» — окна без проекта не было |
| Второй и третий каталог работающему приложению | `open -a <полный путь> <beta>`, затем `<gamma>` | PID тот же (2508); окна «beta», затем «gamma», новое впереди |
| Тот же каталог | `open -a <полный путь> <alpha>` | Окон по-прежнему три, «alpha» вышло вперёд |
| Файл вместо каталога | `open -a <полный путь> <beta>/src/main.ts` | Ничего не открылось, в окне впереди сообщение «…main.ts: it is a file: WebCyclone opens a directory as a project…» (`evidence/step-2a-real-open-a-file-dark.png`) |
| Запуск без каталога | `open -n -a <полный путь> --env WEBCYCLONE_CONFIG_DIR=<свой>` | Окно без проекта в тёмной теме пользователя (`evidence/step-2a-real-open-without-a-directory-dark.png`); затем `open -a … <beta>` — окно без проекта заменено окном «beta», PID тот же |
| Бинарник из терминала | `WEBCYCLONE_CONFIG_DIR=<свой> …/Contents/MacOS/webcyclone-bin <beta>`; `--version`, `--help`, `--bogus` | Окно «beta», отдельный процесс, как раньше; ключи — как раньше |
| Снимки | `PICTURES=<scratchpad> sh scripts/window-pictures.sh projects` (новый сценарий `crates/app/examples/window_pictures/projects`) | Обе темы: два и три проекта (каждое окно отдельно; тёзки «web — project» и «web — tools»), Recent Projects над окном проекта (три строки «open») и над окном без проекта, окно без проекта. В `evidence/`: `step-2a-three-projects-{1,2}`, `step-2a-recent-projects`, `step-2a-without-a-project`, `step-2a-recent-without-a-project` — `-light`, `-dark` |

Свои процессы завершались по PID; после проверки `pgrep -f <путь пакета проверки>` пуст.

## Что не сделано и не проверено

| Что | Почему |
| --- | --- |
| **Проекты — вкладками одного окна macOS** | GPUI 0.3.14 прячет системную полосу вкладок; без правки GPUI не сделать (`0040`, вопрос 1). Каждый проект — своё окно |
| Системное меню | Не заведено: полосы вкладок оно не возвращает (проба). Закрытие окна без проекта — выход (вопрос 2) |
| Find Action в окне без проекта | Палитра привязана к главному окну; строка в backlog. Сочетания Quit и Open Project… там работают |
| Перетаскивание каталога на значок в Dock, «Open With» в Finder настоящим вводом | Нет синтетического ввода через ОС; тот же обработчик проверен вызовом и `open -a` |
| Вынос вкладки в окно и возврат средствами системы | Вкладок нет; поведение групп проверено только пробой |
| Windows и Linux | Не запускается и не проверяется (решение 12); сборка под ними не проверена |
| Снимки «две и три вкладки» | Вкладок нет: сняты два и три окна (каждое отдельно) |

## Слияние с main

`git merge main` после коммита шага: `main` ушёл на `ea2e32d` (влит `s2a-gutter`, значки наследования). Конфликт один — `crates/app/tests/application/startup.rs`, список действий ядра: оставлены и команды проектов, и Go to Super Method. Без конфликтов слились наборы по умолчанию (`crates/core/keymaps/*`), их тест в ядре, `crates/editor/src/lib.rs`, `docs/backlog.md`. После слияния: тесты приложения и ядра — 1048 прошли; `sh scripts/ci.sh` — все шаги, 1429 тестов. Новое действие Go to Super Method уложилось в группы сценария (`ways!`, 24 × 7).

## Вопросы владельцу

1. **Вкладки.** GPUI 0.3.14 прячет системную полосу вкладок macOS. Варианты: (а) правка `gpui-pre-macos` в `third_party` (не прятать полосу; `selectNextTab:`/`selectPreviousTab:` с `super`) — небольшая, по правилам `0020`; после неё вкладки включаются в `projects::window_options` и одной функцией слияния, порядок уже следует вкладкам; (б) оставить проекты отдельными окнами; (в) своя полоса из `tabbed_windows()`, как у Zed, — задание это запрещало. Предлагаю (а).
2. **Меню и закрытие окна без проекта.** Сейчас меню нет, закрытие окна без проекта завершает приложение. С меню (приложение: выход; файл: Open Project…, Recent Projects, Close Project; окно) приложение могло бы оставаться без окон и возвращать окно по щелчку в Dock. Нужно ли меню?
3. **Open Project… — ⌥⇧⌘O**, как в данных эталона; Cmd+O там — Go to Class. Оставить так?
4. Бинарник в пакете по-прежнему `webcyclone-bin` (команда из терминала прежняя). Переименовать в `webcyclone`?
