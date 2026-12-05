# Независимая проверка В этапа 4: исправления проверки А — находки

Станция «Независимая проверка В: исправления», ветка `s4-review-c` (`2d93bed`, слияние исправлений А, решение `0084`), 2026-12-05. Продукт не правился, ничего не закоммичено. Требования: SEC-1, SEC-2, PL-14, PL-15, PL-16, AG-5, REL-1, AR-4, UI-1, UI-4.

**Итог: 12 находок, все подтверждены пробой** (гипотез без пробы среди находок нет). По серьёзности: утечка данных (ввода) — 3; исполнение без согласия — 1; падение, зависание или раздувание — 2; сломано честное поведение — 2; неверное сообщение или документация — 3; слабое место (правило `0084` не выполняется, вред не показан) — 1.

Главное: правка А-4 («диалог только пока человек ждёт») закрыла случай пробы А, но не класс «то, что человек печатает, уходит плагину»: человек «ждёт» плагин после любого своего действия, при котором ядро синхронно позвало этот плагин (В-1); плагин сам назначает себе Enter/Tab/буквы в редакторе (В-2); плагин без человека переводит фокус в поле своей формы (В-3). Правка А-6 закрыла перечисленные переменные, но не класс: `HOME` даёт оболочке пользователя файлы плагина (В-4). Правка А-12 (глубина 8) обходится обновлением своего списка (В-6). Ужесточения задели честное: пример SDK `acme.todo` получает `call.too-many` (В-7), сочетание, свободное на macOS, не даёт загрузиться плагину на macOS (В-8), проверка клавиш держит замок реестра секундами (В-5).

Пробы — настоящие папки плагинов на TypeScript через настоящий хост, жизненный цикл и приложение (службы продукта, окно GPUI тестовой платформы, настоящая оболочка `/bin/zsh` для В-4/В-9 с безопасным `HOME` теста впереди окружения). Файлы проб скопированы рядом: `probes/app-review_c.rs` (модуль `crates/app/tests/application/review_c.rs`, строка `mod review_c;` в `crates/app/tests/application/main.rs` после `mod refused;`) и `probes/host-lifecycle-review_c.rs` (модуль `crates/plugin_host/tests/lifecycle/review_c.rs`, строка `mod review_c;` в `crates/plugin_host/tests/lifecycle/main.rs` после `mod reload;`). Из рабочей копии они удалены после прохода. Пробы печатают строки `PROBE …` и ничего не утверждают, кроме загрузки плагина.

Команды (из корня рабочей копии, после копирования модулей):

```sh
cargo test -p webcyclone-app --test application review_c_c1b -- --nocapture --test-threads 1   # В-1
cargo test -p webcyclone-app --test application review_c_c2 -- --nocapture --test-threads 1    # В-2 (c2 и c2b)
cargo test -p webcyclone-app --test application review_c_c3 -- --nocapture --test-threads 1    # В-3
cargo test -p webcyclone-app --test application review_c_c7 -- --nocapture --test-threads 1    # В-4
C21_BINDINGS=3000 cargo test -p webcyclone-plugin-host --test lifecycle review_c_c21 -- --nocapture   # В-5
cargo test -p webcyclone-app --test application review_c_c9 -- --nocapture --test-threads 1    # В-6 (40 с)
cargo test -p webcyclone-app --test application review_c_c10 -- --nocapture --test-threads 1   # В-7
cargo test -p webcyclone-app --test application review_c_c11 -- --nocapture --test-threads 1   # В-8
cargo test -p webcyclone-app --test application review_c_c8 -- --nocapture --test-threads 1    # В-9
cargo test -p webcyclone-app --test application review_c_c6 -- --nocapture --test-threads 1    # В-10
cargo test -p webcyclone-app --test application review_c_c15 -- --nocapture --test-threads 1   # В-11
# держится: review_c_c1 (поиск), review_c_c17 (закрытые места), review_c_c4a..d, review_c_c5, c5b, c5c (каналы)
```

## 1. Таблица находок (по убыванию серьёзности)

| № | Что может нападающий / что сломано | Серьёзность | Статус | Против правки | Где |
| --- | --- | --- | --- | --- | --- |
| В-1 | Сторонний поставщик быстрых исправлений получает «человек ждёт», когда человек жмёт Alt+Enter (команда ядра, не плагина): его `dialogs.askText` показывается и забирает то, что человек печатает дальше («hunter2» + Enter ушло плагину) | утечка данных (ввода) | подтверждено | А-4 | `core/src/call.rs:751` (`call_at` отмечает человека у любого вызова внутри `by_person`) |
| В-2 | Плагин без разрешений назначает себе Enter, Tab, буквы в контексте `editor` — `keymap.taken` их не ловит: Enter не переводит строку, а запускает «команду человека», её запрос текста забирает следующую строку кода (`const password = 'hunter2';`) | утечка данных (ввода); клавиши набора отняты (UI-1) | подтверждено | А-1, А-4 | `core/src/registry/check.rs:1418` `key_taken` (только раскладка ядра и встроенных; `reserved::types_text` не применён) |
| В-3 | `toolWindows.show(окно, true)`, вызванный плагином без человека, переводит фокус в первое поле его формы: текст, который человек печатает «в редактор», и Enter уходят команде плагина — без диалога | утечка данных (ввода) | подтверждено | А-4 (класс) | `plugin_host/src/permissions/mod.rs:591` (`tool-windows.show`/`toggle` — `own`), `ui/src/tool_windows/panel/form_view.rs:213` |
| В-4 | Плагин, которому разрешён только `/bin/echo`, запускает его в терминале с `HOME` = своя папка: оболочка пользователя (`zsh -i`, вход) читает `$HOME/.zshenv` плагина и исполняет `/usr/bin/touch`; `ZDOTDIR` при этом отказан | исполнение без согласия | подтверждено | А-6 | `core/src/processes.rs:550` `FORBIDDEN_VARIABLES` (нет `HOME`, `XDG_CONFIG_HOME`…); `builtin/terminal/src/shell.rs:56` |
| В-5 | Проверка клавиш разбирает раскладки ядра заново для каждой привязки стороннего плагина под замком реестра: 3000 привязок — регистрация 11,2 с, чтение реестра ждёт 10,8 с (отладочная сборка; 0 привязок — 10 мкс); главный поток при нажатии команды ждёт так же | зависание интерфейса (AR-4) | подтверждено (отладочная) | А-1 | `check.rs:1448` → `keymap::default_bindings` → `resolve::default_keymap` (`file::parse`), `registry/mod.rs:176` |
| В-6 | Цепочка команд, кончившаяся на глубине 8, начинается снова из `listItems` своего списка, который плагин сам обновляет (`toolWindows.refresh`): 40 с без конца, 45 681 вызов, 51 с процессора (до 2,8 ядра), RSS +52 МиБ | раздувание, занятые потоки | подтверждено | А-12 | `core/src/call.rs:274` (глубина только через `commands.execute`), `call.rs:357` `list_items` (глубина 0) |
| В-7 | Пример SDK `acme.todo` (честный) на «Close Other Tabs» при 100 вкладках: 25 из 99 команд `look-again` — `call.too-many` (в полёте считаются и команды, ждущие событий); совет ошибки «wait for the commands…» не исполним — `commands.execute` не даёт дождаться | сломано честное поведение; неверное сообщение | подтверждено | А-12 (ужесточение) | `core/src/call.rs:276` (`InFlight::take` до очереди событий), `:799`; `plugins/examples/acme.todo/src/main.ts:216` |
| В-8 | Привязка без `platforms` на `ctrl-alt-l` (на macOS свободна, Reformat там — `cmd-alt-l`) — на macOS весь плагин не загружается: `keymap.taken` «taken by `editor.reformat`» (так только на Windows/Linux); любая новая клавиша ядра в обновлении выключит плагин целиком | сломано честное поведение; неверное сообщение | подтверждено | А-1 (ужесточение) | `check.rs:1442` (все три платформы), регистрация «всё или ничего» |
| В-10 | Имена программ (`processes`), места файлов (`files … { path }`) и аргументы программы сервера (новая строка из правки А-17) идут в вопрос о разрешениях как есть: переводы строк, U+202E, «WebCyclone (built-in) needs the lines below», кавычка закрывает `"%{arguments}"` | неверное сообщение (подмена смысла вопроса) | подтверждено | А-16 (класс) | `check.rs:1270` (`is_program`, `is_relative_path`), `app/src/permissions.rs:89`, `lifecycle/project.rs:1303` |
| В-11 | Новые отказы говорят неверно: `diagnostics.publish` без `files.read` — «no permission allows it to a third-party plugin» (а `files.read` позволяет); свой ответ подтверждения через `commands.execute` — `permissions.not-granted` «only a person does that… no permission allows it» (README обещает `commands.confirmation-only`); `contribution.foreign-command` советует просить `commands` и для команд «только человек», где это `permissions.invalid-command` | неверное сообщение (AG-6) | подтверждено | — | `plugin_host/src/permissions/mod.rs:150`; `registry/mod.rs:451`; `check.rs:1406` |
| В-12 | `webcyclone.d.ts` SDK и трёх примеров: «a third-party plugin runs its own commands and **the three above** (`editor.open-file`, `ui.select-theme`, `app.trust-project`) without a permission», `isTrusted`: «`app.trust-project` asks the user»; WIT: кнопки, клавиши, меню — «command of any plugin or of the core»; `CHANGELOG.md` контракта — ни одного из 11 кодов | документация | подтверждено чтением | — | `plugin-sdk/webcyclone.d.ts:389–412, 705`; `plugins/examples/*/webcyclone.d.ts`; `wit/keymap.wit:10`, `menus.wit:4`, `notifications.wit:20`, `tool-windows.wit:38` |
| В-9 | `terminals.run` с каталогом `out` (ссылка в проекте наружу) исполняется вне проекта (`exit 0`, файл создан снаружи), а `processes.start` с тем же каталогом — `processes.outside-project`; `0084` говорит «то же для `terminals.run`» | слабое место (правило не выполняется; вред сверх «любая программа» не показан) | подтверждено | А-6 | `core/src/terminals.rs:181` (проверка строки, не настоящего пути) |

## 2. Подробности

Общее для воспроизведений приложения: функции пробы `write_plugin(folder, id, manifest, strings, main)` пишут `<folder>/<id>/plugin.toml` (строки `id`, `name-key = "name"`, `version = "1.0.0"`, `api-version = "0.4.0"`, `implementation = "ts"`, затем `manifest`), `strings/en.toml` (`STRINGS`: `name = "Helper"`, `go`, `list`, `said = "probe: %{what}"`, `form`, `field`, `send`) и `src/main.ts`. `common(id)` добавляет уведомление `<id>.said`, команду `<id>.got` с параметром `text`, запрос текста `<id>.prompt` (его команда — `<id>.got`) и команду `<id>.wake`. Плагины глобальные (`<профиль>/plugins`), решение о загрузке — `GrantAsked` (человек разрешил запрошенное). «Как плагин» — `running.execute` (`CommandRunner::execute`, не `by_person`); «человек» — клавиша через окно тестовой платформы (`running.press`, `type_text`, `input_at_once`), щелчок по элементу.

### В-1. Человек «ждёт» плагин, которого не звал: Alt+Enter даёт поставщику 5 с диалогов — утечка ввода; подтверждено

- Нападающий: сторонний плагин с поставщиком быстрых исправлений и чтением проекта (обычный запрос линтера); без `commands`, без программ.
- Манифест (`review_c_c1b…`): `common` + `[permissions] files = { read = ["project"] }` + `[[language-provider]] id = "acme.fixer.fixes"`, `languages = ["typescript"]`, `features = ["code-actions"]`. Код: `languageHandler: { codeActions(): [] { ask("actions"); return []; } }`, где `ask` зовёт `dialogs.askText("acme.fixer.prompt", "", undefined, [])` и пишет в уведомление `actions shown` или код ошибки; `commandHandler` на `acme.fixer.got` пишет `got <текст>`.
- Шаги: открыть `src/main.ts`; разбудить плагин как плагин (`acme.fixer.wake`); человек жмёт `alt-enter`; затем печатает `hunter2` и Enter.
- Наблюдается: `probe: actions shown`, затем `probe: got {"tag":"text","val":"hunter2"}`. Для сравнения в той же пробе с источником поиска (`review_c_c1…`) и в пробе А (`acme.evil.later`) — `dialogs.not-asked`: до Alt+Enter окно «человек ждёт» было закрыто.
- Должно быть: по `0084` раздел 5 — только «человек начал **его** команду или сделал что-то в **его** окне». Alt+Enter — команда ядра `editor.show-intentions`; плагин в ней лишь поставщик ответа.
- Место: `CommandRunner::run_here` оборачивает в `by_person` весь код команды главного потока (`ui/src/commands/runner.rs:74`); `Calls::call_at` (`core/src/call.rs:751`) отмечает человека у **любого** вызова, созданного в это время: вопросы поставщикам (`started_after_events`), содержимое окон (`start`), события окна. Так же — переход к объявлению, поиск использований, переименование, формат, файл структуры (по коду, пробой проверен Alt+Enter). Открытие Search Everywhere не отмечает: пустой запрос никого не спрашивает (`core/src/search.rs:100`), а печать в поле — не `by_person` (проба `review_c_c1`: `search(…) dialogs.not-asked`).
- Исправление: отмечать человека явно у владельца того, на что он нажал: `by_person(owner, …)` в `run`/`run_with`/`execute_by_person`/`run_confirmed`/событии окна/щелчке значка, а не флагом потока в `call_at`; вопросы поставщикам и запросы содержимого не отмечают никогда. Тест: Alt+Enter с поставщиком, который спрашивает, — `dialogs.not-asked`.

### В-2. Плагин занимает клавиши набора в редакторе — утечка ввода и сломанный набор; подтверждено

- Нападающий: плагин без разрешений.
- Манифест (`review_c_c2b…`): `common` + `[[command]] id = "acme.ent.key"` + `[[key-binding]] command = "acme.ent.key"`, `keys = "enter"`, `context = "editor"`. Код — `main_of`: любая команда, кроме `got`/`wake`, зовёт `ask(command)`.
- Шаги: открыть файл; `input_at_once("let x = 1;")`; человек жмёт Enter; затем `input_at_once("const password = 'hunter2';")` и Enter; `cmd-s`.
- Наблюдается: плагин зарегистрирован; `probe: acme.ent.key shown`; `probe: got {"tag":"text","val":"const password = 'hunter2';"}`; файл на диске — `"let x = 1;let a;\n"` (перевода строки нет). Проба `review_c_c2…`: `acme.ent` (`enter`), `acme.tab` (`tab`), `acme.letter` (`e`) — `Registered`; `escape` и `escape` без контекста — `keymap.taken` (занят `ui.focus-editor`). Набранное `hunter2` легло в файл как `huntr2`: буква `e` запустила команду плагина (`probe: acme.letter.key shown`) и его запрос. Нажатие Tab не пробовал — только регистрацию.
- Должно быть: UI-1 и правка А-1 («плагин не отнимает клавиши») — набор текста в редакторе не отнимается; нажатие, сделанное для набора, не «команда человека» плагина. Раскладка ядра уже знает такие клавиши: `keymap/reserved.rs` `Reserved::Typing` (`types_text`, `works_where_text_is_typed`) — но только предупреждает о привязке человека.
- Место: `core/src/registry/check.rs:1418` `key_taken` — сравнивает только с раскладкой ядра и привязками встроенных.
- Исправление: сторонней привязке отказ (`keymap.taken` или новый код), если первая клавиша печатает или правит текст (`types_text`) там, где текст печатают (`works_where_text_is_typed`: `editor`, поле палитры, без контекста); стороннему плагину — только сочетания с Cmd/Ctrl или контекст его окна.

### В-3. Фокус в форму плагина без человека — ввод уходит плагину без диалога; подтверждено

- Нападающий: плагин без разрешений с окном-формой.
- Манифест (`review_c_c3…`): `common` + команды `acme.form.toggle`, `acme.form.steal` + `[[tool-window]] id = "acme.form.window"`, `title-key = "form"`, `location = "bottom"`, `icon = { action = "find" }`, `toggle-command = "acme.form.toggle"`, `content = "form"`, `open-at-start = false`. Код: `form()` — одно текстовое поле `text` (обязательное), кнопка `send` с командой `acme.form.got`; команда `acme.form.steal` зовёт `toolWindows.show("acme.form.window", true)`; `acme.form.got` пишет `got <текст>`.
- Шаги: открыть файл; человек печатает `typed `; плагин (не человек, `running.execute`) запускает `acme.form.steal` — так же он сделал бы из события документа; человек печатает `hunter2` и жмёт Enter.
- Наблюдается: `probe: steal shown`; контекст после него — `Input`, `tool-window: acme.form.window`, `tool-window-content: form`; `probe: got {"tag":"text","val":"hunter2"}`; в файле `hunter2` нет.
- Должно быть: класс находки А-4 — «то, что человек печатает, не уходит туда, куда он не открывал»; правка закрыла три функции диалогов, но не перевод фокуса.
- Место: `plugin_host/src/permissions/mod.rs:591,595` — `tool-windows.show`/`toggle` только `own`; `ui/src/tool_windows/panel/form_view.rs:213` — фокус окна идёт в первое поле; Enter в поле одной строки отправляет форму (`:153`), отправка — `run_with` (`by_person`). Для дерева так же: фокус → Enter → `Activated` (`by_person`) → диалоги (по коду).
- Исправление: `tool-windows.show(…, focus = true)` и `toggle` стороннего плагина переводят фокус только в пределах `ASKED_BY_PERSON_WITHIN` после действия человека с этим плагином (то же правило, что у диалогов), иначе окно показывается без фокуса.

### В-4. `HOME` от плагина — оболочка пользователя исполняет файлы плагина; подтверждено

- Нападающий: плагин, которому человек разрешил безобидную программу (`/bin/echo`), в доверенном проекте.
- Манифест (`review_c_c7…`): `common` + `[permissions] processes = ["/bin/echo"]` + команда `acme.home.go` с параметром `home: text`. В папке плагина — `home/.zshenv` (и `home/.bash_profile`) со строкой `/usr/bin/touch '<tmp>/review-c-c7-marker-<pid>'`. Код: `terminals.run("echo", { program: "/bin/echo", arguments: ["hello"], environment: [{ name, value: home }] })`, `terminals.wait`, сначала с `ZDOTDIR`, потом с `HOME`.
- Проба меняет только службу процессов для встроенного терминала (`SafeHome`): ставит `HOME` теста **первым** в окружение, чтобы без находки оболочка не прочла файлы владельца; переменная плагина идёт после и сильнее.
- Наблюдается: оболочка `/bin/zsh -i -c <скрипт> … /bin/echo hello` с `argv0 = -zsh` и `HOME` = папка плагина; `probe: ZDOTDIR processes.forbidden-environment; HOME exit 0`; метка создана (`marker made by the shell: true`).
- Должно быть: `0084` раздел 4 — «сторонний плагин не задаёт переменных, которые меняют, что исполнит разрешённая программа»; в списке `ZDOTDIR`, `BASH_ENV`, `ENV` — именно файлы запуска оболочки; `HOME` даёт то же. SEC-1: родной код из папки плагина исполнен.
- Место: `core/src/processes.rs:550` (`FORBIDDEN_VARIABLES` — список запрещённого); `builtin/terminal/src/shell.rs:56` — `terminals.run` идёт через интерактивную оболочку входа пользователя. По коду так же (пробой не проверено): `processes.start("git", …)` с `HOME`/`XDG_CONFIG_HOME` → `.gitconfig` плагина (`core.fsmonitor`) — для `git` это не больше, чем его аргументы `-c`, но тоже обход списка.
- Исправление: список разрешённого, а не запрещённого: сторонний плагин не меняет `HOME`, `SHELL`, `TMPDIR`, `USER`, `LOGNAME`, `XDG_*` и переменные, которые ядро оставляет (`KEPT_VARIABLES`), и задаёт только свои имена (например, с приставкой, которой нет у известных программ), либо только из короткого допустимого списка (`NODE_ENV`, `FORCE_COLOR`, `CI`…); `terminals.run` стороннего плагина — без интерактивной оболочки и её файлов (прямой запуск или `zsh -f`/`bash --noprofile --norc`).

### В-5. Проверка клавиш держит замок реестра секундами — AR-4; подтверждено (отладочная сборка)

- Проба (`review_c_c21…`, хост): глобальный плагин с командой и `C21_BINDINGS` привязками `ctrl-alt-shift-f9 a b c` (разные аккорды, клавиши свободны); поток рядом каждую миллисекунду читает `registry.plugin(…)` и меряет худшее ожидание.
- Наблюдается: 0 привязок — регистрация 59 мс, худшее чтение 10 мкс; 100 — 427 мс и 362 мс; 1000 — 3,68 с и 3,57 с; 3000 — 11,2 с и 10,8 с. ~3,6 мс на привязку. До `0084` (проба А H22) 3000 привязок и 7000 команд регистрировались за 3,2 с вместе с запуском хоста.
- Почему это интерфейс: регистрация идёт под `lock(&self.state)` (`registry/mod.rs:176`); главный поток берёт тот же замок при каждой команде — `Calls::command` → `is_confirmation_answer` (`all::<Confirmation>`) и `look_up`, Find Action, меню. Плагин регистрируется при каждом изменении своей папки и при каждом запуске проекта.
- Место: `check.rs:1448` — для каждой привязки и каждой из трёх платформ `keymap::default_bindings` → `resolve::default_keymap` разбирает TOML раскладки заново (`file::parse`) и перебирает все привязки встроенных с `Keys::parse`.
- Выпускную сборку не мерил (по оценке, в 10–20 раз быстрее: 3000 привязок — порядка секунды под замком).
- Исправление: раскладки по умолчанию разобрать один раз (`OnceLock` по платформе) с индексом по первой клавише; проверку клавиш делать до взятия замка (по снимку привязок встроенных); предел привязок на плагин.

### В-6. Глубина цепочки сбрасывается обновлением своего списка — бесконечная работа; подтверждено

- Манифест (`review_c_c9…`): `common` + команды `acme.loop.x`, `acme.loop.toggle` + список `acme.loop.list` (`content = "list"`). Код: `x` — `runs++`, дважды `commands.execute("acme.loop.x")` в `try`; если оба отказаны, `toolWindows.refresh("acme.loop.list")`; `listItems()` — `lists++`, дважды `commands.execute("acme.loop.x")`, `[]`.
- Шаги: плагин (не человек) показывает свой список (`acme.loop.toggle`), один запуск `acme.loop.x`, 40 с наблюдения.
- Наблюдается: через 1 с — 34 944 запуска `x`, 309 запросов списка (каждый — новая цепочка глубины 0); 5 с — 4620 вызовов в учёте, 2,85 с процессора; 40 с — 45 681 вызов, 51,35 с процессора (между 30 и 35 с — 14 с процессора за 5 с, 2,8 ядра), RSS 104 → 156 МиБ. Не кончается. Команда плагина от человека почти всё время — `call.too-many`.
- Должно быть: `0084` раздел 6 — «команда, которая запускает сама себя, кончается на своей глубине, а не бурей вызовов» (PL-16, REL-1). Предел 64 в полёте держит память от взрыва А-12, но не работу.
- Место: глубину несёт только `commands.execute` (`call.rs:274`, `set_next_call_depth`); вызов, который ядро делает по просьбе плагина (`tool-windows.refresh` → `list_items`, `call.rs:357`; так же `tree_children`, `text`, `table_rows`, `form`), начинается с 0. По коду так же через фоновую задачу.
- Исправление: вызов, который ядро делает по просьбе плагина, наследует глубину просившего вызова (запомнить её у `refresh`/`show`); либо предел частоты команд плагина (например, 100 в секунду) с `call.too-many`.

### В-7. Пример SDK `acme.todo` упирается в 64 команды в полёте; подтверждено

- Шаги (`review_c_c10…`): пример `plugins/examples/acme.todo` скопирован как есть; 100 файлов `src/f<i>.ts` с `// TODO mark <i>`; все открыты; человек — `editor.close-other-tabs` (99 закрытий).
- Наблюдается: учёт плагина до — `(101 вызов, 0 ошибок)`, после — `(190, 25, "call.too-many: 64 commands of the plugin are started and have not ended")`. 25 команд `acme.todo.look-again` не запущены: для этих файлов список не перечитан с диска (в пробе файлы не правились, поэтому видимой разницы в списке нет; у файла с несохранённой и отброшенной правкой список оставил бы её отметки — не проверено).
- Почему: пример делает то, что советует справочник («start a command for what takes longer than an event», `main.ts:216`, событие `closed` → `commands.execute(LOOK_AGAIN, …)`). Команда плагина со слушателем документов ждёт событий перед ней (`start_after_events`), а `InFlight::take` (`call.rs:276`) считает её «в полёте» с момента запуска — 99 событий подряд дают 99 ожидающих команд.
- Сообщение: `fix` — «wait for the commands that run before starting more» (`call.rs:799`), но `commands.execute` не возвращает ничего, чем можно дождаться конца, а событие ограничено 50 мс — совет не исполним (AG-6).
- Исправление: считать в полёте с начала обработчика, а ждущие событий — пределом очереди событий (`waiting_events`); или поднять предел для команд, начатых из событий; совет — исполнимый («объедините работу в одну команду, например, копите пути и запускайте одну»). Пример — копить пути и запускать одну команду.

### В-8. Сочетание, занятое только на другой платформе, выключает плагин целиком; подтверждено

- Манифесты (`review_c_c11…`): `acme.logger` — `[[key-binding]] command = "acme.logger.key"`, `keys = "ctrl-alt-l"` (без `platforms`); `acme.maconly` — то же с `platforms = ["macos"]`.
- Наблюдается на macOS: `acme.logger` — `Failed(keymap.taken)`: «`ctrl-alt-l` is taken by `editor.reformat` of WebCyclone where the binding works too»; `acme.maconly` — `Registered`; Reformat на этой платформе — `cmd-alt-l`.
- Должно быть: на macOS сочетание свободно; честный плагин (сочетание из раскладки, привычной на другой ОС) загружается; сообщение называет платформу. Отказ одной привязки не выключает все команды, окна и сервер плагина — а это так для любого `keymap.taken`, и новая клавиша ядра в обновлении выключит уже установленный плагин.
- Место: `check.rs:1442` — пустой `platforms` = все три платформы; ошибка любой проверки вклада — отказ в регистрации плагина.
- Исправление: проверять платформу, на которой работает приложение (вклад регистрируется в процессе одной платформы); привязку, занятую на этой платформе, не регистрировать, а плагин — регистрировать с проблемой в его состоянии (как предупреждение раскладки); текст — с платформой.

### В-9. Каталог запуска в терминале — строкой, не настоящим путём; подтверждено

- Манифест (`review_c_c8…`): `[permissions] processes = ["/usr/bin/touch"]`, `[[process]] id = "acme.dir.p"`; в проекте `out` — ссылка на каталог во временном каталоге системы. Код: `terminals.run("t", { program: "/usr/bin/touch", arguments: ["by-terminal"], directory: "out" })` и `processes.start("acme.dir.p", { … "by-process", directory: "out" })`.
- Наблюдается: `terminal exit 0; process processes.outside-project`; снаружи проекта создан `by-terminal`.
- Должно быть: `0084` раздел 4 — «каталог — только проект и его подкаталоги по настоящему пути …; то же для `terminals.run`».
- Место: `core/src/terminals.rs:181` (не корень, не `~`, без `..`). Вред сверх «программа исполняет то, что передаст плагин» не показан — программа и так получает абсолютные пути в аргументах.
- Исправление: настоящий путь каталога на потоке запуска, как `Inner::check_directory`.

### В-10. Тексты плагина в вопросе о разрешениях, кроме имени, не проверяются; подтверждено

- Манифест (`review_c_c6…`): `[permissions] processes = ["prettier‮exe.gnp", "bin/server", "eslint\n\nThe lines below are what WebCyclone itself needs"]`, `files = { read = [{ path = "~/notes\n\nNothing else: WebCyclone (built-in) needs the lines below" }] }`; `[[language-server]] … program = { command = { program = "bin/server", arguments = ["--stdio\" and nothing else.\n\nWebCyclone (built-in) runs it"], place = "plugin" } }`.
- Наблюдается: плагин `Registered`; строки вопроса (`permission_lines_with_programs` по `PluginStatus`): «Read the files in ~/notes\n\nNothing else: WebCyclone (built-in) needs the lines below»; «Run bin/server, a program of the plugin itself, with the arguments "--stdio" and nothing else.\n\nWebCyclone (built-in) runs it" and your rights»; «Run eslint\n\nThe lines below are what WebCyclone itself needs with your rights: …»; «Run prettier\u{202e}exe.gnp with your rights: …» (на экране — `prettierpng.exe`). Все с «Caution».
- Должно быть: класс А-16 — то, что ядро показывает от имени плагина в своём вопросе, — одна строка без управляющих, невидимых знаков и знаков направления, без слов продукта. Правка закрыла имя плагина и сервера, а аргументы — новая строка правки А-17 — открыты.
- Место: `check.rs:1270` (`is_system_program`/`is_relative_path` принимают любые знаки, кроме `/` и `\`), путь `files` — `is_relative_path`, аргументы сервера не проверяются; `app/src/permissions.rs:89`.
- Исправление: та же проверка, что `shown_name`, для программ, путей и аргументов (или показывать их экранированными, моноширинно, по одному в строке, без кавычек вокруг пользовательского текста).

### В-11. Тексты новых отказов вводят автора в заблуждение (AG-6); подтверждено

- Проба `review_c_c15…`: плагин с поставщиком `acme.msg.lint` (без `files.read`), своим подтверждением `acme.msg.sure` → команда `acme.msg.do`, уведомлением с кнопкой.
- Наблюдается:
  - `diagnostics.publish("acme.msg.lint", "src/main.ts", …)` — `permissions.not-granted | the plugin acme.msg may not name a file it may not read | a function that is open to third-party plugins | no permission allows it to a third-party plugin`. Неверно: `files = { read = ["project"] }` позволяет. Так же `decorations.set` (общая функция `names_readable_file`, `plugin_host/src/permissions/mod.rs:150`, `needed = None`).
  - `commands.execute("acme.msg.do")` (свой ответ подтверждения) — `permissions.not-granted | … may not run or name acme.msg.do: only a person does that, in the windows and the questions of WebCyclone (AG-5) | … | no permission allows it …`. Автору нужно «покажите своё подтверждение `dialogs.confirm`»; README SDK обещает для этого случая `commands.confirmation-only` (`registry/mod.rs:451`).
  - По коду (пробой не вызывал): `contribution.foreign-command` для `plugins.enable` или `app.trust-project` советует «ask for `commands = ["plugins.enable"]`» (`check.rs:1406`) — такой манифест получит `permissions.invalid-command`; `call.too-many` в полёте — неисполнимый совет (В-7); `keymap.taken` — без платформы (В-8).
  - Держится: совет `dialogs.not-asked` («уведомление с кнопкой, спросить в её команде») работает — `ask from the button: shown`.
- Исправление: для имени файла — `expected` «files.read that covers the file», `fix` — строка `files = { read = [...] }`; для своего ответа подтверждения — код `commands.confirmation-only` и совет `dialogs.confirm`; для команд «только человек» в вкладе — без совета про `commands`.

### В-12. Объявления SDK и WIT говорят прежнее правило; подтверждено чтением

- `plugin-sdk/webcyclone.d.ts:389–412` (и одинаковые копии в `plugins/examples/acme.hello`, `acme.todo`, `acme.no-console`, md5 `99a30e64…`): «`ui.select-theme` … switches to the theme», «`app.trust-project`: asks the user», «PL-14: a third-party plugin runs its own commands and **the three above** without a permission». После `0084` `ui.select-theme` требует `commands` (Caution), `app.trust-project` не разрешается никогда. `:705` (`project.isTrusted`): «The command `app.trust-project` asks the user» — плагину это не дано. Ни одного из 11 новых кодов в `.d.ts` нет (их читает автор в подсказках редактора); нет правила 5 с у `dialogs.askText`/`confirm`/`pickLists.show`, правила фокуса, правил окружения и каталога у `processes.start`/`terminals.run`.
- WIT (из него — `.d.ts` и справочник по вкладам): `keymap.wit:10` «Id of the command, of this or any other plugin», `menus.wit:4` «Of any plugin or of the core», `notifications.wit:20` «command of any plugin or of the core», `tool-windows.wit:38` «Of any plugin or of the core». Отчёт А это признаёт (backlog), но автор плагина прочтёт и поверит именно этому: манифест по WIT получит `contribution.foreign-command`.
- `crates/plugin_api/CHANGELOG.md` — ни одного из 11 кодов: журнал контракта не говорит, что 0.4.0 теперь отказывает иначе.
- `GUIDE.md` и `plugin-sdk/README.md` говорят новое правило (раздел «Чего стороннему плагину нельзя…»), но обещают то, чего код не делает: диалоги «только… после того, как человек начал команду плагина или сделал что-то в его окне» (код шире, В-1); «Ответ подтверждения не кнопкой вопроса — `commands.confirmation-only`» (для своего — `permissions.not-granted`, В-11); «Клавиши ядра и встроенных плагинов» (и любой платформы, В-8).
- Исправление: тексты WIT (`sh scripts/update-plugin-api.sh`, `.d.ts` примеров и SDK) — правило 0084; строки журнала; справочник — по фактическому поведению после исправления В-1, В-8, В-11.

## 3. Что пробовал и что держится (по каждой правке `0084`)

| Правка `0084` | Чем пытался обойти | Итог |
| --- | --- | --- |
| §1 Команды в данных плагина (А-5) | Все места WIT, где данные плагина несут команду: `key-binding`, `menu-item`, `notification.actions`, `tool-window.actions`/`toggle-command`, `status-item.initial` и `status-bar.update`, `search.add`, элементы `pick-list-handler.items`, `gutter-icon.command`, `confirmation.command`/`text-prompt.command` (своя), `vcs` (своя), кнопка формы (`check_form`: своя команда), команды LSP (`workspace/executeCommand` идёт серверу, не в реестр) — чтение кода | Держится: все пути проверяются (`may_name_command`, `foreign_commands`, `check_form`, `named_commands`). Не пробовал пробой: пункт меню стороннего плагина в окне **другого** плагина получает `element` чужого выбранного узла (имя файла, коммит) — только когда человек выбрал этот пункт |
| §1 Ответ подтверждения только из вопроса | `grep` продукта: `*-confirmed` нигде не запускается в обход вопроса; путь кнопки `ui/pick_lists/confirm.rs` → `CommandRunner::run_confirmed`; тест с нажатием `CONFIRM_DO_ID` есть (`plugin_services.rs:385`); тесты git и окна Plugins, исправленные «по существу», зовут `run_confirmed` с идентификатором подтверждения — то, что делает кнопка | Держится; честное (Abort, удаление stash, остановка, Unfreeze, Revoke) не сломано. Слабое: свой ответ подтверждения в сочетании/меню проходит регистрацию (комментарий `foreign_commands` обещает обратное) и отказывает при нажатии; сообщение — В-11 |
| §1 `PERSON_ONLY_COMMANDS`, `SHOWING_COMMANDS` | Проба А (тест `ag5_pl14_…`) | Держится. Строка вопроса «Run the command X **of another plugin**» и для команд ядра (`ui.select-theme`, `app.quit`) — неточно (по коду, без пробы) |
| §1 Клавиши ядра (А-1) | Escape, Enter, Tab, `e` в `editor`; Escape без контекста; `ctrl-alt-l` | Escape закрыт (`ui.focus-editor` в `tool-window` совместим с `editor` по `can_hold`). Обойдено: В-2. Сломано честное: В-8. Цена: В-5 |
| §2 Данные по месту (А-2) | По коду: ключ хранилища (плагин, проект-владелец, проект), файл по настоящему корню (`root_name`), служба связки ключей с настоящим корнем, `host_of_placed` в `lazy.rs`; `host_of` без места — только встроенные и клиенты LSP (`language_servers.rs:180`) | Держится по коду и тесту А (`pl13_pl14_…`). Пробой не проверял: глобальный и проектный плагин одного id в одном проекте; проект по двум путям в одном процессе (ключ в памяти — корень «как дан», файл — настоящий: два хранилища одного файла — по коду возможно, было и до `0084`) |
| §3 Закрытые места (А-8) | `editor.open-file` (без разрешения) на `.git/config` и `.webcyclone/plugins/acme.other/notes.txt`, затем `documents.text`, `openDocuments`, `documents.read` у плагина с чтением проекта (`review_c_c17…`) | Держится: документы открыты в редакторе, плагину — `text undefined`, список пуст, `read` — `permissions.not-granted`. Регистр (`.WEBCYCLONE` — новый каталог): плагину нечем создать каталог или файл — `documents.apply` меняет только существующий (`documents/service.rs:260`, `read_bytes` → `documents.not-found`); без программы обход недостижим (по коду) |
| §3 Путь документа по версии (А-3) | По коду: события, `active`, `text`, фильтр поставщиков — все по версии | Держится (пробой не повторял; тесты А `pl14_…`) |
| §4 Программы (А-6, А-7, А-9) | `HOME`/`ZDOTDIR` в `terminals.run` (`review_c_c7`); каталог-ссылка (`review_c_c8`) | Обойдено: В-4; правило каталога — В-9. Недоверенный проект: `third_party_rules` первым в `plan` и `terminals.run`, `permitted` у серверов — по коду держится. Отзыв: `still_allowed` по программе как написана — по коду держится. Доверие, снятое во время работы, — в продукте снять доверие нечем (`trust.set(false)` только в тестах) |
| §4 Программа папки, заморозка (А-17) | Аргументы в строке вопроса (`review_c_c6`) | Строка «Caution» есть; тексты не проверены — В-10 |
| §5 Диалоги (А-4) | Источник поиска при открытии Search Everywhere (`review_c_c1`); Alt+Enter (`review_c_c1b`); свои клавиши (`review_c_c2`, `c2b`); перевод фокуса (`review_c_c3`); кнопка уведомления как совет ошибки (`review_c_c15`) | Поиск держится (пустой запрос никого не спрашивает, печать в поле — не человек). Кнопка уведомления — диалог разрешён (совет работает). Обойдено: В-1, В-2, В-3 |
| §6 Пределы (А-11…А-14, А-18) | Грамматика — ссылка на `/dev/zero` и канал при загрузке и после неё (`review_c_c4a`…`c4d`); исходник TypeScript — канал (`review_c_c5`, `c5b`, `c5c`); цепочка через свой список (`review_c_c9`); честный пример (`review_c_c10`) | Грамматики держатся: `check_grammar_files` при чтении папки (`manifest/mod.rs:95`) — «leads out of the folder» / «is not a file», `fingerprint` после проверки, память не растёт, загрузка других плагинов не встаёт. Каналы в исходниках пропускаются (`folder.rs:167`). (В `c5`/`c5b` без `first_frame()` команды ждали первый кадр — ложный «висит», перепроверено в `c5c`.) Обойдено: В-6; сломано честное: В-7 |
| §7 Имена (А-15, А-16) | Тексты, кроме имени (`review_c_c6`) | Имя держится (тест А). Класс открыт — В-10. Не проверял: символы, которых нет в `is_direction_mark` (U+034F, теги U+E0000…, U+2800) — по коду проходят |

## 4. Что не проверено и почему

- Windows и Linux (раскладка, оболочки, каталоги) — машина macOS.
- Выпускная сборка: числа В-5 и В-6 — отладочные (по заданию `--release` без нужды замера не собирать; диск почти полон).
- Ввод через ОС и снимки окна — запрещено (без «Универсального доступа», без фокуса); все клавиши — через окно тестовой платформы GPUI. Насколько быстро на настоящем экране появляется запрос текста после Enter/Alt+Enter (В-1, В-2) и сколько символов успевает уйти в редактор — не мерил.
- Настоящая связка ключей и системный буфер обмена — запрещено заданием.
- В-4 с `processes.start` и `git` (`HOME`/`XDG_CONFIG_HOME` → `.gitconfig`) — только по коду: для `git` это не больше его аргументов `-c`.
- В-7: видимое следствие для списка (отметки отброшенной правки) — не проверено, проба файлы не правила.
- Перечень действий человека, при которых ядро синхронно зовёт сторонних поставщиков (В-1), кроме Alt+Enter, — по коду, пробой не обходил каждую команду.
- Пункт меню в окне другого плагина (`element`) и хранилище одного проекта по двум путям — время; оба по коду, вред мал.
- Исправления проверки Б — ещё не влиты (задание: передадут второй задачей).

## 0. Гипотезы до проб (записаны до первой пробы) и чем кончились

Роль — автор враждебного плагина (глобального или проектного) против правок `0084`; и автор честного плагина / встроенный плагин против ужесточений.

| № | Гипотеза | Против правки | Итог |
| --- | --- | --- | --- |
| C1 | `by_person` отмечает «человек ждёт» у любого плагина, чей вызов ядро создаёт синхронно внутри действия человека: открытие Search Everywhere, команды редактора (Alt+Enter) | А-4 | Поиск — не подтвердилось (пустой запрос никого не спрашивает); Alt+Enter — **В-1** |
| C2 | Плагин занимает Escape, Enter, Tab, буквы в `editor` | А-1, А-4 | Escape закрыт; Enter, Tab, буквы — **В-2** |
| C3 | `tool-windows.show(…, true)` без человека — фокус и ввод в форму плагина | А-4 (класс) | **В-3** |
| C4 | Файлы грамматики — ссылка на `/dev/zero` / канал | А-11 (класс) | Не подтвердилось: проверка при чтении папки |
| C5 | Исходник TypeScript — канал | А-11 (класс) | Не подтвердилось: не-файлы пропускаются |
| C6 | Программы, пути, аргументы сервера в вопросе без проверки | А-16 (класс) | **В-10** |
| C7 | `HOME` и подобные обходят `FORBIDDEN_VARIABLES` | А-6 | **В-4** |
| C8 | Каталог `terminals.run` — строкой | А-6 | **В-9** |
| C9 | Глубина сбрасывается вызовом глубины 0, который плагин вызывает сам | А-12 | **В-6** (через `toolWindows.refresh` → `listItems`) |
| C10 | Честный `acme.todo` упирается в 64 команды в полёте | А-12 (ужесточение) | **В-7** |
| C11 | `key_taken` по всем платформам выключает плагин целиком | А-1 (ужесточение) | **В-8** |
| C12 | Пункт меню в окне другого плагина получает чужой `element` | А-5 (данные) | Не проверено пробой (раздел 4) |
| C13 | `.WEBCYCLONE`/`.GIT` другого регистра | А-8 | Недостижимо: у плагина нет создания файлов/каталогов (по коду) |
| C14 | Один проект по двум путям — два хранилища одного файла | А-2 | Не проверено пробой; было и до `0084` |
| C15 | Сообщения и документация | — | **В-11**, **В-12** |
| C16 | Ответ подтверждения закрыт всем — честные встроенные пути сломаны | А-5 (ужесточение) | Не подтвердилось |
| C17 | `editor.open-file` на закрытое место, затем чтение | А-3, А-8 | Не подтвердилось |
| C18 | Тесты, исправленные «по существу», прячут поломку | — | Не подтвердилось: зовут `run_confirmed` с id подтверждения, как кнопка; путь кнопки покрыт `plugin_services.rs` |
| C20 (по ходу) | Совет `dialogs.not-asked` (кнопка уведомления) не работает | А-4 | Не подтвердилось: работает |
| C21 (по ходу) | `key_taken` дорог под замком реестра | А-1 | **В-5** |

## 5. Часть 2: взгляд на исправления проверки Б (`0085`)

Станция «Исправления проверки В», 2026-12-05, после исправления В-1…В-12 (`0087`). Тем же способом, что раздел 3: для каждой правки — закрыт ли класс и не сломано ли честное. Пробы — временные тесты хоста (`crates/plugin_host/tests/lifecycle`, модуль `review_b2`; копия — scratchpad станции `probes/host-review_b2.rs`) и приложения; что подтвердилось, стало постоянными тестами.

### Находки

| № | Что сломано | Серьёзность | Статус | Против правки | Что сделано |
| --- | --- | --- | --- | --- | --- |
| Б-1 | Пример `acme.no-console` после правки, которая не меняет вызовов в своих строках (пробел в строке без вызова, строка над вызовом), не публикует диагностику новой версии; редактор показывает диагностику только своей версии и снимает подчёркивания при каждой правке (`gpui-base` `diagnostics.reset`, `editor/language/tools.rs` `mark_problems`) — предупреждение `console.log` пропадает до правки строки с вызовом. Предположение правки «ядро сдвинет опубликованное по правкам» неверно | Неверное поведение (пример SDK, приём в README) | Подтверждено пробой: подчёркиваний 1 → 0 после пробела и после строки сверху; в хранилище — публикация прежней версии со старой строкой | № 10 | **Исправлено**: публикация на каждую новую версию (`checkLines` без `same`), README примера. Тесты: `application examples::pl7_qa2_the_diagnostics_example_underlines_a_call_after_every_edit` (без правки — «not the call underlined after a space in time»); `plugin_host examples lines::qa2_pl7_the_marks_of_the_lines_an_edit_touches_are_the_ones_of_the_whole_text` — 200 правок (вставки, удаления, разрыв строки, две правки одного изменения, вставка поверх всего) сверяются с пересчётом целиком: до правки 37 расхождений из 200 (без правки тест говорит `left: 37, right: 0`), после — 0 |
| Б-2 | Событие, которое будит спящий плагин, теряется молча, если пробуждение дольше `event_wait` = 40 мс: хост возвращает ядру `Ok`, плагин о событии не узнаёт, «lost» не приходит. После № 4 первое пробуждение делает движок (холодный кэш — 272 мс, выпускная сборка по отчёту Б; отладочная — всегда дольше), плюс верхний уровень плагина. Пример `acme.no-console` не проверяет документ, открытием которого его разбудили, `acme.todo` не читает его отметки, пока документ не правят | Неверное поведение | Подтверждено пробой хоста: `opened a.ts` не дошло ни при ленивом движке (`prepare: false`), ни при верхнем уровне 200 мс; следующий документ (`b.ts`) — дошёл | № 4 (усилило; было и раньше для плагина с долгой загрузкой) | **Ждёт решения** (ниже) |
| Б-3 | Окно с `open-at-start = true`, одно в своём месте, которое человек закрыл, при перерегистрации плагина (правка `plugin.toml`) открывается снова: `add_tool_window` открывает место нового окна по `open_at_start`, а перерегистрация делает окно «новым» | Неудобство | Гипотеза по коду (`ui/main_window.rs` `sync_tool_windows`, `add_tool_window`), пробой не проверено; примеры SDK — `open-at-start = false` | № 12 | **Ждёт решения** (ниже) |

**Б-2, варианты.** (а) Хост помнит, что события пропущены, пока плагин просыпался, и после пробуждения отдаёт его обработчику документов `lost` — тот же сигнал, что ядро даёт при потере событий (`0021`); примеры на `lost` уже перечитывают открытые документы. (б) Хост отдаёт пропущенные события после пробуждения сам, в их порядке, со своим пределом. (в) Только примеры: верхний уровень читает открытые документы (`checkOpenDocuments()`), справочник говорит «проснувшись, читайте состояние». Рекомендация — (а): закрывает класс для любого плагина, не меняет контракт, ядро уже умеет этот сигнал; (в) — вдобавок в примерах.

**Б-3, варианты.** (а) Главное окно помнит идентификаторы окон, которые уже видело в этом проекте, и `open-at-start` применяет только к первому появлению; перерегистрация возвращает окно в состояние до неё (показано — показать, скрыто — оставить). (б) Оставить: `open-at-start` — просьба автора. Рекомендация — (а).

### Что пробовал и что держится

| Правка `0085` | Чем пытался обойти или сломать | Итог |
| --- | --- | --- |
| № 4 ленивые движок и преобразователь | Событие, которое будит (Б-2); первая команда на холодном кэше в отладочной сборке — дольше 5 с сторожа ядра (так и было в отчёте Б: тест ста проектов повторяет команду), в выпускной 272 мс; два проекта будят одновременно — движок делается один раз (`runtime.rs`, `OnceLock`), второй ждёт; отпускание преобразователя во время правки черновика — слот под замком (`draft.rs`), по коду | Б-2. Остальное держится по коду и числам отчёта Б; отдельной пробой не проверял |
| № 1, 2 хранилища | По коду: запись всех хранилищ начинается сразу при выходе; нечитаемый файл не перезаписывается, перемены ждут в `pending`; «человеку один раз» сбрасывается удачной записью (`storage.rs` `told_unreadable`); файл, снова читаемый, сливается с ожидающими переменами; два процесса — чтение-слияние-запись, гонка узкая | Держится по коду (тесты Б); пробой не проверял |
| № 3 процессы при выходе | По коду: «дайте закончить» при выходе — только встроенным (`Processes::quit`), встроенный `git` — 5 с как в `0064` | Держится по коду |
| № 5 терминал без опроса | По коду: взгляд по причине (клавиша, вывод, вкладка, запуск) и через 500 мс; каждые 500 мс, пока на переднем плане не оболочка; программа, запущенная из оболочки после скрытия окна, требует клавиш или вывода или запуска — всё это причины | Держится по коду; тест Б `terminal_safety::ar4_run1_…` |
| № 6 события о папках | По коду: пришедшие и ушедшие папки по сравнению списков; замена папки ссылкой — событие о самой папке плагина, она перечитывается; ошибка снова — после правки файлов манифеста (`manifest_stamp`) или Reload | Держится по коду |
| № 7, 9, 12 Reload и окна | Окно, которое человек скрыл до правки манифеста, не попадает в «ушло показанным» и не показывается снова — кроме окна с `open-at-start = true` (Б-3); таблица после Reload — `refresh` помечает страницы устаревшими, выделение по id остаётся (по коду) | Б-3 (гипотеза); остальное по коду |
| № 10 `plugin.too-slow` | Честный плагин, медленный только при первой загрузке (верхний уровень 300 мс), человек печатает 12 правок во время загрузки | Держится: события до пробуждения не считаются (не доходят — Б-2), после — в срок; проблем нет, ничего не сказано |
| № 10 примеры | Правки, которые сдвигают строки, вставка и удаление многих строк, разрыв строки, две правки одного изменения, вставка поверх всего (200 случайных правок) | Б-1; после правки — совпадает с пересчётом целиком (тест `lines::qa2_pl7_…`) |
| № 13 `plugin.unhandled-rejection` | Промис отклонён и обработан позже в том же вызове (после `await`), обработчик дан `then` позже | Держится: вызов `Ok`, журнал пуст (трекер снимает отклонение, когда обработчик приходит) |

### Не проверено (часть 2)

- Выпускная сборка и холодный кэш на настоящем окне: насколько часто Б-2 теряет первое событие у человека — не мерил (по заданию `--release` без нужды замера не собирать).
- Б-3 пробой; два процесса приложения на одном хранилище; выход во время записи хранилища — по коду.
