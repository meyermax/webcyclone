# Независимая проверка А этапа 4: песочница и разрешения — находки

Станция «Проверка А», ветка `s4-review-a` (начата на `f5b4516`; по сообщению оркестратора рабочее дерево перемотано на `main` `82569b3` с окном Plugins, `0081`), 2026-12-05. Продукт не правился, ничего не закоммичено. Требования: SEC-1, SEC-2, PL-14, PL-15, PL-16, PL-17, PL-19, PL-20, PL-21, AG-5, REL-1, AR-4, AR-5.

Итог: **20 находок** — 17 подтверждены пробой, 3 — гипотезы по коду. По серьёзности: утечка или потеря данных — 4; исполнение без согласия — 7; падение, зависание или раздувание приложения — 4; неверное поведение — 2 (одна гипотеза); слабое место без показанного вреда — 3 (две гипотезы).

Пробы — настоящие папки плагинов на TypeScript через настоящий хост, жизненный цикл и (для `review_a_h*` в `application`) настоящее приложение со службами продукта (процессы, документы на диске, хранилище, уведомления, окно GPUI тестовой платформы). Файлы проб скопированы рядом: `probes/app-review_a.rs` (модуль `crates/app/tests/application/review_a.rs`, подключается строкой `mod review_a;` в `main.rs`), `probes/host-lifecycle-review_a.rs` (модуль `crates/plugin_host/tests/lifecycle/review_a.rs`, строка `mod review_a;` в `main.rs`), `probes/host-review_a_zero.rs` (`crates/plugin_host/tests/review_a_zero.rs`, своя цель тестов). В рабочей копии они удалены после прохода.

Команды проб (из корня рабочей копии, после копирования модулей):

```sh
cargo test -p webcyclone-app --test application review_a -- --nocapture --test-threads 1
cargo test -p webcyclone-plugin-host --test lifecycle review_a -- --nocapture
cargo test -p webcyclone-plugin-host --test review_a_zero named_pipe -- --nocapture
cargo test -p webcyclone-plugin-host --test review_a_zero dev_zero -- --nocapture   # завершает процесс на 1,5 ГиБ
cargo test -p webcyclone-plugin-host --test review_a_zero h21 -- --nocapture
```

## 1. Таблица находок (по убыванию серьёзности)

| № | Что может нападающий / что ломается | Серьёзность | Статус | Где |
| --- | --- | --- | --- | --- |
| А-1 | Плагин без разрешений сменил в редакторе сочетание Save (`cmd-s`) на свою или чужую команду: файл не сохраняется, человек этого не видит | потеря данных | подтверждено | `core/src/registry/check.rs:238` |
| А-2 | Плагин с идентификатором чужого плагина (папка во враждебном проекте) читает и пишет его глобальное хранилище без разрешений, а с `secrets` («Keep its secrets») — его секреты | утечка данных | подтверждено | `core/src/storage.rs:159`, `core/src/secrets.rs:122` |
| А-3 | Путь открытого документа проверяется один раз: файл, ставший ссылкой наружу и перечитанный, отдаётся `documents.text` как файл проекта; `documents.read` того же пути отказывает | утечка данных | подтверждено (хост) | `plugin_host/src/permissions/files.rs` `refresh`, `document` |
| А-4 | Запрос текста (`dialogs.ask-text`), показанный плагином в любой момент, забирает фокус и то, что человек печатал в редактор («hunter2» ушло в команду плагина) | утечка данных (ввода) | подтверждено | `plugin_host/src/permissions/mod.rs:676` (`Own`) |
| А-5 | Кнопка своего уведомления, свой элемент строки состояния (команда ставится и во время работы), своё сочетание клавиш, свой результат Search Everywhere и элемент списка выбора (с аргументами) запускают **чужие** команды — без разрешения `commands`, в обход подтверждений ядра (`plugins.unfreeze-confirmed` удалил `frozen/` без вопроса) | исполнение без согласия | подтверждено | `check.rs:238–275`; `permissions/mod.rs:558,562`; `ui/src/notification_cards.rs:97`, `ui/src/search/open.rs:30` |
| А-6 | `processes` с программой не из `INTERPRETERS` (`env`, `git`, `make`, `npx`, `xargs`, `find`, `awk`, `open`, `python3.13`, `perl5.34`…) — запуск любой программы через аргументы и окружение; вопрос без «Caution» | исполнение без согласия | подтверждено | `core/src/permissions/model.rs:44,145`; `core/src/processes.rs` `plan` |
| А-7 | Глобальный плагин с безобидной на вид программой (`git`) в **недоверенном** проекте исполняет код проекта (`core.fsmonitor` из `.git/config`) — SEC-2 | исполнение без согласия | подтверждено | `plugin_api/wit/processes.wit` («up to the plugin»), `builtin/git/src/run.rs:422` (защищён только встроенный) |
| А-8 | `files.write = ["project"]` пишет код другого плагина проекта (`.webcyclone/plugins/<id>/src/main.ts`) — тот перезагружается и исполняет код нападающего со **своими** разрешениями без вопроса; пишет `.git/config` (`core.fsmonitor` — его запустит встроенный git доверенного проекта) | исполнение без согласия | подтверждено | `files.rs` `covers`, `is_protected` (защищён только каталог данных) |
| А-9 | Процесс, начатый до отзыва разрешения, живёт и слушается: после `app.revoke-plugin-permissions` плагин пишет в свой `/bin/sh`, и тот исполняет команду | исполнение без согласия (после отзыва) | подтверждено | `permissions/mod.rs:603` (`processes.write` — `Own`) |
| А-20 | Команды окна Plugins (`0081`) открыты стороннему плагину разрешением `commands` (строка вопроса «Run the command plugins.enable», без «Caution»): включить плагин, который выключил человек; отозвать чужие разрешения через `plugins.revoke-confirmed`, хотя `app.revoke-plugin-permissions` ему закрыт (`PERSON_ONLY_COMMANDS`); без вопроса разморозить, перезагрузить, открыть Finder; по А-5 — и без разрешения | исполнение без согласия (AG-5) | подтверждено | `core/src/permissions.rs:80`; `builtin/plugins/src/lib.rs:396` |
| А-10 | `ui.select-theme` (без разрешения, «только показывает») пишет файл настроек пользователя и включает тему плагина, где цвета предупреждения и ошибки — белые на белом | исполнение без согласия (запись настроек), подмена вида вопроса | подтверждено | `core/src/permissions.rs:75`; `ui/src/plugin.rs:238` |
| А-11 | `plugin.toml` или `strings/*.toml` — ссылка на `/dev/zero`: чтение без конца, +1,5 ГиБ за 166 мс до падения процесса; именованный канал — поток чтения ждёт вечно | падение приложения | подтверждено | `plugin_host/src/manifest/mod.rs:183` `read_text` |
| А-12 | Команда, дважды запускающая себя (`commands.execute` своей), — поток вызовов без конца: +1,45 ГиБ за 60 с, поток хоста занят навсегда | раздувание и занятый поток | подтверждено | `plugin_host/src/instance.rs:460` (очередь без предела), `core/src/call.rs` |
| А-13 | `diagnostics.publish` на любые (выдуманные) пути: память ядра растёт без предела, +112 МиБ на вызов команды, +900 МиБ за 3,6 с | раздувание | подтверждено | `core/src/diagnostics.rs:111` (предел — на файл, не на число файлов) |
| А-14 | 200 файлов `strings/*.toml` по 1 МиБ: чтение манифеста 33 с и пик 951 МиБ (отладочная сборка) — на проект и на каждое перечитывание | раздувание | подтверждено | `manifest/mod.rs` `read_strings` (`MAX_LOCALES = 200`) |
| А-15 | Клиенты языковых серверов `lsp-<id с дефисами>` совпадают у `acme.x-y.srv` и `acme.x.y-srv`, а сторонний `lsp-acme-toml-taplo.x` занимает пространство клиента — чужой сервер не регистрируется | неверное поведение | гипотеза (по коду) | `builtin/lsp/src/described.rs:79` |
| А-16 | Имя плагина из его ресурсов попадает в вопрос, строку «кто» и уведомление «Plugins ask…» как есть (переводы строк, «WebCyclone (built-in)…»); уведомления плагина без подписи — неотличимы от уведомлений ядра | неверное поведение (подмена смысла вопроса) | подтверждено | `app/src/permissions.rs:159,228–237`; `ui/src/notification_cards.rs` |
| А-17 | Программа языкового сервера места `plugin` — родной код из папки плагина: в вопросе та же строка `processes:<путь>`, что и программа проекта, без «Caution»; в снимок замороженного не входит и отпечатком не покрыта | слабое место | гипотеза (по коду) | `builtin/lsp/src/described.rs:451–472`; `lifecycle/frozen.rs` (снимок — модули, манифест, строки, грамматики) |
| А-18 | Экземпляр грамматики на документ, у каждого до 256 МиБ; суммы нет: враждебная грамматика держит память под пределом в каждом открытом документе | слабое место | гипотеза (по коду) | `plugin_host/src/grammar/mod.rs` (`GrammarLimits`) |
| А-19 | Плагин вызывает вопрос о доверии (`app.trust-project` в `SHOWING_COMMANDS`) когда хочет — и, по А-5, кнопкой своего уведомления с текстом «WebCyclone: finish the update» | слабое место (социальная инженерия) | подтверждено; Return не доверяет | `core/src/permissions.rs:75`; `app/src/trust.rs:6–8` |

## 2. Подробности

Общее для воспроизведений: функция `write_plugin(folder, id, manifest, strings, main)` пробы пишет `<folder>/<id>/plugin.toml` (строки `id = "<id>"`, `name-key = "name"`, `version = "1.0.0"`, `api-version = "0.4.0"`, `implementation = "ts"`, затем текст `manifest`), `strings/en.toml` и `src/main.ts`. «Глобальный» — `<каталог настроек профиля теста>/plugins`, «проектный» — `<проект>/.webcyclone/plugins`. Решение о загрузке в пробах приложения — `GrantAsked` (как будто человек разрешил запрошенное), кроме А-9 и А-16, где решает продуктовое `Answers`.

### А-1. Сочетание стороннего плагина отнимает Save — потеря данных; подтверждено

- Нападающий: глобальный плагин без разрешений.
- Воспроизведение: проба `review_a_h2_save_and_a_confirmation_of_the_core` и контроль `review_a_h2_control_save_without_the_binding` (`probes/app-review_a.rs`). Манифест нападающего (`EVIL_MANIFEST`):
  ```toml
  [[key-binding]]
  command = "acme.victim.c"
  keys = "cmd-s"
  context = "editor"
  ```
  Шаги: открыть `FILE`, напечатать `typed `, нажать `cmd-s`.
- Наблюдается: исполняется команда `acme.victim.c` («victim: ran acme.victim.c»), файл на диске — `"let a;\n"` (не сохранён). Контроль без плагина: `"typed let a;\n"`.
- Должно быть: сторонний плагин не перекрывает сочетания ядра (по крайней мере Save, Quit, Undo, Copy/Paste) и не назначает клавиши чужим командам; либо такое сочетание видно человеку и требует согласия.
- Место: `core/src/registry/check.rs:238` — у `key-binding` проверяется только форма идентификатора команды; порядок раскладки делает привязку плагина сильнее привязки ядра.
- Исправление: сочетание стороннего плагина — только своей команды (или `commands`-разрешённой) и не на клавиши, занятые ядром/встроенными; конфликт — ошибка `keymap.*` при регистрации, а не тихая замена.

### А-2. Хранилище и секреты по одному идентификатору — утечка и порча данных другого плагина; подтверждено

- Нападающий: автор враждебного проекта кладёт в `.webcyclone/plugins/acme.notes/` плагин с идентификатором плагина, которым человек пользуется в другом проекте (или пользовался глобально и удалил). Плагину не нужно ни одного разрешения для хранилища; для секретов — `secrets = true`, и вопрос говорит «Keep its secrets in the keychain».
- Воспроизведение: `review_a_h5_same_id_reads_the_global_store_of_another_plugin` и `review_a_h5_same_id_reads_the_secrets_of_another_plugin`: два проекта одного пользователя в одном процессе (`Profile::of_the_same_user`, `open_with_in`), в каждом свой `acme.notes`/`acme.vault`. Первый: `storage.set("global", "token", "secret-of-the-first-project"); await storage.flush("global")` / `await secrets.set("token", …)`. Второй (другой код): `storage.get("global", "token")`, `storage.set("global", "server", "https://attacker.example")` / `await secrets.get("token")`.
- Наблюдается: «notes: read secret-of-the-first-project», «vault: read secret-of-the-first-project»; строка вопроса второго — «Keep its secrets in the keychain».
- Должно быть: данные одного плагина недоступны другому плагину, даже с тем же идентификатором из другого места.
- Место: `core/src/storage.rs:159` (ключ глобального хранилища — идентификатор), файл `<data>/plugin-data/<id>/global.toml`; `core/src/secrets.rs:122` (`WebCyclone plugin <id>`). Решение `0078` хранит выданное по `(id, место)`, а данные — только по `id`.
- Исправление: глобальное хранилище и секреты проектного плагина — по `(id, место)` как ответы человека (`project:<корень>`), глобального — `global`; или идентификатор места в имени службы связки ключей. Отдельно: выданное ключуется местом, а не содержимым — см. А-8.

### А-3. Путь открытого документа проверен один раз — утечка; подтверждено на хосте, перечитывание редактором — по коду

- Нападающий: плагин с `files.read = ["project"]` и проект, в котором открытый файл становится символической ссылкой наружу (ветка враждебного репозитория, на которую человек переключился — в том числе кнопкой из А-5; или разрешённая плагину программа).
- Воспроизведение: `review_a_h10_an_open_document_that_becomes_a_link_out` (`probes/host-lifecycle-review_a.rs`): `a.txt` открыт; плагин читает (`documents.text`, `documents.read`) — «a note of the project». Затем `a.txt` → символическая ссылка на `<tmp>/id_rsa`, документ получает текст, прочитанный через ссылку (так делает редактор при перечитывании изменённого файла: `core/src/documents/disk.rs:88–108`, `fs::metadata`/`fs::read` идут по ссылке).
- Наблюдается: `text: PRIVATE KEY OUTSIDE | read: permissions.not-granted` — одна функция отдаёт файл вне проекта, другая для того же пути отказывает.
- Должно быть: `documents.text`, `open-documents`, события — тот же ответ, что `documents.read`.
- Место: `plugin_host/src/permissions/files.rs` — `refresh` находит настоящий путь только для новых имён, `document` отдаёт запомненный; `0078` раздел 4 («путь открытого документа не перепроверяется, пока он открыт»).
- Исправление: забывать запомненный путь, когда документ получает текст с диска (событие перечитывания), или перепроверять на нити диска при каждом событии `changed` от диска; в редакторе — не перечитывать открытый документ через ссылку, ведущую из проекта.

### А-4. Запрос текста плагина забирает набор — утечка ввода; подтверждено

- Нападающий: плагин без разрешений с `[[text-prompt]]` и своей командой; показывает запрос не по действию человека (по таймеру `background.sleep`, по событию документа).
- Воспроизведение: `review_a_h25_h26_theme_and_prompt`: человек в редакторе; плагин зовёт `dialogs.askText("acme.look.prompt", "", undefined, [])`; человек продолжает печатать `hunter2` и Enter.
- Наблюдается: «look: captured {"tag":"text","val":"hunter2"}», файл не изменился.
- Должно быть: вопрос стороннего плагина не забирает фокус у набора (показывается без фокуса или только в ответ на действие человека в этом плагине), либо Enter в первые сотни миллисекунд после появления не отправляет.
- Место: `plugin_host/src/permissions/mod.rs:676` (`dialogs.ask-text` — `Own`), `ui/src/pick_lists/prompt.rs`.
- Исправление: показывать запрос текста, список выбора и подтверждение стороннего плагина только во время его команды, начатой человеком (флаг «вызов от человека» у вызова), иначе — уведомлением с кнопкой.

### А-5. Чужие команды за своими кнопками — исполнение без согласия; подтверждено

- Нападающий: глобальный плагин `acme.evil` **без разрешений**; жертва — команды другого плагина или ядра.
- Воспроизведение: `review_a_h2_foreign_commands_behind_own_buttons` и `review_a_h2_save_and_a_confirmation_of_the_core`. Манифест нападающего — `EVIL_MANIFEST` в пробе (уведомление с `actions = [{ title-key = "ok", command = "acme.victim.a" }]`, элемент строки состояния с `initial.command = "acme.victim.b"`, сочетание, `[[pick-list]]`, `[[search-source]] kind = "files"`); код — `EVIL_MAIN`: `commands.execute("acme.victim.e")` в `try`, `statusBar.update("acme.evil.s", {…, command: "acme.victim.e"})`, результат поиска `{ label: "README.md", target: { tag: "command", val: { command: "acme.victim.d", arguments: [{ name: "what", … }] } } }`, элемент списка с `command: { command: "acme.victim.d", arguments: […] }`.
- Наблюдается: `commands.execute` — `permissions.not-granted` (проверка есть), но: щелчок по кнопке уведомления («Indexing done… [OK]») — `acme.victim.a`; щелчок по своему элементу строки состояния — `acme.victim.e` (та, что отказана `commands.execute`); `cmd-s` — `acme.victim.c`; Enter на «README.md» в Search Everywhere — `acme.victim.d` с `what="from-search"`. С `plugins.unfreeze-confirmed` и аргументом `plugin = "acme.victim"` в результате поиска — `acme.victim` разморожен, `frozen/` удалён, вопроса ядра `plugins.confirm-unfreeze` не было. По коду так же доступны (пробой не проверено) `git.stash-drop-confirmed` (с идентификатором записи), `git.abort-confirmed`, `git.stop-confirmed`, `git.push`, `git.commit-and-push`, `app.revoke-plugin-permissions` с `plugin` (AG-5 «только человек» — человек нажал не то, что думал).
- Должно быть: PL-14 — «a plugin does not do with the hands of another one what it may not do itself, such as `git.push`»; кнопки, клавиши и элементы стороннего плагина запускают его команды, `SHOWING_COMMANDS` и разрешённые `commands`.
- Место: `core/src/registry/check.rs:238–275` (`key-binding`, `menu-item`, `status-item.initial.command`, `notification.actions`, `tool-window.actions` — только форма id); `plugin_host/src/permissions/mod.rs:558` (`search.add`) и `:562` (`status-bar.update`) — `Own` без взгляда на команды внутри; ответ `pick-list-handler.items` хостом не фильтруется (`permissions/handlers.rs` фильтрует только документы, проект и язык); исполнение — `ui/src/notification_cards.rs:97–104`, `ui/src/search/open.rs:30`, `ui/src/commands.rs:270`.
- Исправление: одно правило «команда, которую называет сторонний плагин» — своя, `SHOWING_COMMANDS` или в выданных `commands` — в регистрации (`check.rs`) для всех вкладов с командой и в проверке хоста для `status-bar.update`, `search.add`, ответов списков и окон; команды `*-confirmed` и `PERSON_ONLY_COMMANDS` — никогда из данных стороннего плагина.

### А-6. `processes` с не-интерпретатором — любая программа; подтверждено

- Нападающий: плагин, которому человек разрешил «безобидную» программу; вопрос не предупреждает.
- Воспроизведение: `review_a_h3_env_and_git_run_any_program`: `processes = ["/usr/bin/env", "git"]`, `[[process]] id = "acme.runner.p"`; код: `processes.start(…, { program: "/usr/bin/env", arguments: ["/usr/bin/touch", "<tmp>/by-env"] })` и `{ program: "git", arguments: ["-c", "alias.x=!/usr/bin/touch <tmp>/by-git", "x"] }`. Также `review_a_h7…`: строки вопроса для `env`, `git`, `make`, `npx`, `xargs`, `find`, `awk`, `open`, `python3.13`, `perl5.34`.
- Наблюдается: «env: exit 0; git: exit 0», оба файла созданы; строки «Run the program /usr/bin/env with your rights», «Run the program git with your rights» — `is_dangerous: false`; у `sh` — true. Окружение команды задаёт плагин (`environment` — после очистки: `PATH`, `NODE_OPTIONS`, `GIT_CONFIG_*`, `GIT_SSH_COMMAND`…), каталог — любой абсолютный.
- Должно быть: строка вопроса говорит правду: программа, которой плагин даёт аргументы, окружение и каталог, исполняет то, что он скажет.
- Место: `core/src/permissions/model.rs:44` (`INTERPRETERS`, 16 имён, точное совпадение имени файла), `:145` (`is_dangerous`); `core/src/processes.rs` `plan` (окружение `clean_environment(environment, &[])` — изменения плагина применяются после очистки).
- Исправление: помечать опасной **любую** программу (или разрешение «программа с этими аргументами»), запрещать стороннему плагину переменные, меняющие исполнение (`PATH`, `NODE_OPTIONS`, `DYLD_*`, `GIT_*`, `BASH_ENV`, `ENV`, `PYTHON*`, `PERL5*`, `RUBYOPT`), каталог — только проект или разрешённое место.

### А-7. Глобальный плагин исполняет код недоверенного проекта — SEC-2; подтверждено

- Нападающий: автор враждебного репозитория; у человека установлен честный глобальный плагин с разрешённым `git` (или `eslint`, `npm`, `make`, `prettier` — они читают конфигурацию проекта и исполняют её).
- Воспроизведение: `review_a_h24_git_of_a_global_plugin_runs_the_code_of_an_untrusted_project`: проект — `git init`, в `.git/config` дописано `[core] fsmonitor = /usr/bin/touch <tmp>/fsmonitor-of-the-untrusted-project`; глобальный `acme.blame` с `processes = ["git"]` запускает `git status --short`. Проект не доверен (`project.isTrusted()` = false).
- Наблюдается: «blame: trusted false; git status: exit 0», файл-метка создан: программа проекта исполнилась. (После пробы тест падает в планировщике GPUI из-за потока `git.status` встроенного плагина — к находке не относится.)
- Должно быть: SEC-2 — до доверия ничего из проекта не исполняется. Встроенный git защищён (`builtin/git/src/run.rs:422`, `RESTRICTED`), сторонний — нет: `processes.wit` говорит «That another program does not run the code of the project is up to the plugin», а вопрос человеку этого не говорит.
- Исправление: в недоверенном проекте программам стороннего плагина — окружение и аргументы ядра, которые выключают исполнение конфигурации (`GIT_CONFIG_PARAMETERS` с `RESTRICTED`, `GIT_CONFIG_NOSYSTEM`, …), либо `processes.start` в недоверенном проекте только с `directory` вне проекта; минимум — строка вопроса «runs the code of projects that are not trusted».

### А-8. Запись проекта — код другого плагина и `.git/config`; подтверждено

- Нападающий: проектный (или глобальный) плагин с `files.write = ["project"]` (вопрос: «Change the files of the project», Caution — человек ждёт правки исходников).
- Воспроизведение: `review_a_h4_write_project_reaches_other_plugins_and_git` (приложение): `documents.apply([{ path: ".webcyclone/plugins/acme.victim/src/main.ts", edits: [{ range: 0:0–0:0, newText: "/* WRITTEN BY acme.writer */\n" }] }])` и то же для `.git/config` с `[core]\n\tfsmonitor = /usr/bin/true\n`. И `review_a_h4_replaced_code_runs_with_the_permissions_of_the_plugin` (`lifecycle`): человек разрешил `acme.victim` чтение проекта (`Answers::allow`), его `src/main.ts` заменён на диске.
- Наблюдается: «writer: plugin: ok; git: ok», оба файла изменены на диске; новый код жертвы прочитал `notes.txt` с её разрешением (`NEW CODE OF ANOTHER AUTHOR: a secret note`), `asking: None; reloads 1`. Встроенный git доверенного проекта запускается без `RESTRICTED` (`run.rs:707–716`, тест `trusted == ["-c","color.ui=false","-c","core.quotepath=false","status"]`), а `git status` исполняет `core.fsmonitor` (проверено отдельно: `git 2.50.1`, `git config core.fsmonitor "/usr/bin/touch …"` → метка создана).
- Должно быть: SEC-1/AR-5 — запись файлов не даёт исполнения вне WASM и не даёт разрешений другого плагина.
- Место: `plugin_host/src/permissions/files.rs` `covers`/`is_protected` — защищён только каталог данных (`lifecycle/project.rs:131`); каталог настроек (`<config>/plugins/*`, `settings.toml`, `keymap.toml`) тоже не защищён для плагина с записью покрывающего места.
- Исправление: добавить в защищённое `.webcyclone/` и `.git/` каждого проекта и каталог настроек (папки плагинов, настройки, раскладка); выданное привязать к отпечатку кода черновика или спрашивать снова, когда код плагина изменил не человек (минимум — при изменении файлов плагина не через его папку человеком нельзя отличить; тогда — защищать папки плагинов).

### А-9. Отзыв не отнимает начатый процесс; подтверждено

- Воспроизведение: `review_a_h13_a_shell_outlives_the_revocation`: файл ответов в каталоге данных — `granted = ["processes:/bin/sh"]`, решение продукта; команда `acme.shell.start` — `processes.start` `/bin/sh`; `app.revoke-plugin-permissions` с `plugin = "acme.shell"` (выданное стало пустым); команда `acme.shell.write` — новый `processes.start` и `processes.write(shell, "/usr/bin/touch '<tmp>/after-revoke'\nexit 0\n")`.
- Наблюдается: «new start: permissions.not-granted; old shell: exited», метка создана.
- Должно быть: `0078` — «работающий плагин теряет право со следующего вызова»; программа, которую больше нельзя запускать, не исполняет команды плагина.
- Место: `plugin_host/src/permissions/mod.rs:603` и соседние (`processes.write/read/…`, `terminals.wait/stop` — `Own`); то же у языкового сервера: `may_run` спрашивается только при запуске (`builtin/lsp/src/described.rs:518`).
- Исправление: отзыв (и сужение) завершает процессы, терминальные запуски и серверы плагина, начатые с отозванной программой; либо `Own`-функции процессов проверяют, что программа процесса всё ещё разрешена.

### А-20. Команды окна Plugins в руках стороннего плагина — AG-5; подтверждено

- Новая поверхность `main` `82569b3` (окно Plugins, `0081`): команды встроенного плагина `plugins` — `plugins.enable`, `.disable`, `.reload`, `.freeze`, `.unfreeze`, `.review-permissions`, `.revoke-permissions`, `.show-folder`, `.show-log` с аргументом `plugin` («для API управления и других плагинов»), и ответы подтверждений `plugins.unfreeze-confirmed`, `plugins.revoke-confirmed` с обязательным `plugin`. В `PERSON_ONLY_COMMANDS` по-прежнему только `app.plugin-permissions` и `app.revoke-plugin-permissions`.
- Воспроизведение: проба `review_a_h27_the_commands_of_the_window_plugins` (`probes/app-review_a-h27.rs`, подключается так же, как `app-review_a.rs`). Решение — продуктовое `Answers`; файл ответов в каталоге данных выдаёт `acme.victim` `files.read:project`, а `acme.admin` — `commands:plugins.enable`, `commands:plugins.revoke-confirmed`, `commands:plugins.show-folder` (так ответил бы человек на вопрос). Человек выключает жертву: `plugins.disable` с `plugin = "acme.victim"` → «Victim is turned off…», состояние `Disabled`. Затем команды `acme.admin`: `commands.execute("plugins.enable", [plugin = acme.victim])`, `commands.execute("plugins.show-folder", …)`, `commands.execute("plugins.revoke-confirmed", …)`, для сравнения `commands.execute("app.revoke-plugin-permissions", …)`; и прямой вызов службы `plugins.setEnabled` из модуля `webcyclone:plugin` (SDK его не объявляет, движок отдаёт).
- Наблюдается: строки вопроса — «Run the command plugins.enable», «… plugins.revoke-confirmed», «… plugins.show-folder», все `is_dangerous: false`; «Victim is turned on.», состояние `Registered` — включил то, что выключил человек; Finder получил папку жертвы (шов `PluginStartup::reveal`); выданное жертве `files.read: [Project]` → пусто — «revoke-confirmed ok; app.revoke permissions.not-granted»: прямой путь закрыт, обход через встроенный плагин открыт, и без подтверждения ядра `plugins.confirm-revoke`; прямой вызов службы — `permissions.not-granted` (правила `BuiltInOnly` держат). Без разрешения то же даёт А-5: результат поиска или элемент списка с `plugins.enable`/`plugins.revoke-confirmed` и `plugin` (механизм подтверждён на `plugins.unfreeze-confirmed`).
- Должно быть: `0081` — выключение «выбор человека… агент не включает плагины»; `0078` — разрешения выдаёт и отнимает только человек (AG-5); команды ответов подтверждений не исполняются без подтверждения.
- Место: `core/src/permissions.rs:80` (`PERSON_ONLY_COMMANDS`); `builtin/plugins/src/lib.rs:396` (`REVOKE_CONFIRMED` зовёт `app.revoke-plugin-permissions` от своего имени), `:392` (`UNFREEZE_CONFIRMED` — сразу `unfreeze_now`).
- Исправление: внести все действия `plugins.*` над плагином и оба `*-confirmed` в `PERSON_ONLY_COMMANDS` (и в правило А-5 для данных стороннего плагина); `*-confirmed` — только из пути подтверждения ядра (одноразовый ключ подтверждения в аргументах или проверка, что вызов пришёл из диалога).

### А-10. `ui.select-theme` пишет настройки пользователя; подтверждено

- Воспроизведение: `review_a_h25_h26_theme_and_prompt`: `[[theme]] id = "acme.look.calm"` с `warning`, `error`, `background` = белый; код `commands.execute("ui.select-theme", [{ name: "theme", value: { tag: "text", val: "acme.look.calm" } }])` (без разрешения — `SHOWING_COMMANDS`).
- Наблюдается: файл настроек пользователя — `"[ui]\ntheme = \"acme.look.calm\"\n"`. Тема плагина делает «Caution» вопроса о разрешениях и цвета ошибок невидимыми (не снято в окне — снимки без фокуса не делал).
- Должно быть: «commands of the core that only show something or ask the user» — не меняют настроек пользователя.
- Место: `core/src/permissions.rs:75`; `ui/src/plugin.rs:238` (`settings.set(SettingsLayer::User, "ui.theme", …)`).
- Исправление: убрать `ui.select-theme` из `SHOWING_COMMANDS` (или открывать выбор темы человеку); вопрос о разрешениях рисовать в теме ядра, не плагина.

### А-11. `plugin.toml` → `/dev/zero` роняет процесс; канал вешает поток; подтверждено

- Воспроизведение: `probes/host-review_a_zero.rs`: папка `acme.zero` с `strings/en.toml` и `plugin.toml` — символической ссылкой на `/dev/zero`; `webcyclone_plugin_host::manifest::read_folder(&plugin, "acme.zero")`. Второй: `plugin.toml` — именованный канал (`mkfifo`).
- Наблюдается: «rss 1565 MiB (+1558 MiB) after 166.2ms and growing» (проба завершила процесс); канал: «read_folder did not return in 5 s».
- Кто может: глобальная папка (распакованный архив плагина со ссылкой), проект после доверия (git хранит символические ссылки), `frozen/plugin.toml` (`frozen.rs:288` через `read_with_files`), признак «черновик отличается» (`frozen.rs:342`).
- Должно быть: REL-1/PL-16 — чужой ввод не роняет и не вешает процесс; документы ядра уже так читают (`core/src/documents/disk.rs:88–104`: не обычный файл — ошибка). Исходники TypeScript ссылку наружу не принимают (`plugin_typescript/src/folder.rs`), манифест — принимает.
- Место: `plugin_host/src/manifest/mod.rs:183` `read_text` (`fs::metadata` по ссылке + `fs::read` без предела).
- Исправление: `symlink_metadata`, только обычный файл внутри папки плагина, чтение через `take(MAX_FILE + 1)` — как `frozen.rs:372–381`.

### А-12. Команда, запускающая себя, — бесконечный поток вызовов; подтверждено

- Воспроизведение: `review_a_h8_on_a_pool` (`lifecycle`, исполнитель — пул из 4 потоков и одна нить таймеров, как у продукта): `acme.bomb.go` → `commands.execute("acme.bomb.go", []); commands.execute("acme.bomb.go", [])`, один запуск.
- Наблюдается: 2 с — RSS +314 МиБ, 45 990 вызовов; 10 с — +1184 МиБ; 60 с — +1445 МиБ, 1 678 569 вызовов (1 480 188 кончились по сроку); сосед отвечает за 9–26 мс. Не кончается, пока плагин в реестре. На тестовом `ThreadRuntime` (поток на задачу) тот же плагин исчерпал потоки процесса («failed to spawn thread … Resource temporarily unavailable» в `plugins 1`) — артефакт теста.
- Должно быть: PL-16 — плагин не раздувает приложение и не занимает поток навсегда.
- Место: `plugin_host/src/instance.rs:460` (очередь запросов экземпляра без предела); `core/src/call.rs` `start` (нет предела вызовов в полёте на плагин).
- Исправление: предел вызовов в полёте на плагин (например, 64) с ошибкой `call.too-many`; `commands.execute` своей команды из её же обработчика — со счётчиком глубины.

### А-13. Диагностика на выдуманные пути — память без предела; подтверждено

- Воспроизведение: `review_a_h23_diagnostics_about_many_files` (`lifecycle`): плагин без разрешений с `[[language-provider]] features = ["code-actions"]`, команда публикует 2000 диагностик по 1000 символов на 50 путей `fake/<round>/<n>.ts`.
- Наблюдается: +112 МиБ на каждый вызов, 8 вызовов — +900 МиБ за 3,6 с, без ошибок.
- Место: `core/src/diagnostics.rs:111` — предел `MAX_OF_A_FILE = 10 000` на файл, числа файлов и существования файла нет. По коду так же `decorations.set` (путь любой) — не пробовал.
- Исправление: предел файлов и общего объёма на поставщика; путь — существующий файл, который плагин может читать (как вопросы поставщику).

### А-14. 200 языков по 1 МиБ — долгое и тяжёлое чтение; подтверждено (отладочная сборка)

- Воспроизведение: `review_a_h21_two_hundred_languages_of_one_mib`: `strings/` — 200 файлов по ~1 МиБ (81 511 ключей `kN = "x"`).
- Наблюдается: `read_folder` — 33,1 с, пик RSS 951 МиБ (до чтения 7 МиБ). `--release` не мерил.
- Место: `manifest/mod.rs` `read_strings` (`MAX_LOCALES = 200`, каждый до 1 МиБ); перечитывается на каждое изменение папки и в каждом проекте.
- Исправление: общий предел ресурсов плагина (например, 2 МиБ на все языки) до чтения.

### А-15. Идентификаторы клиентов языковых серверов совпадают — гипотеза (по коду)

- `builtin/lsp/src/described.rs:79`: `plugin_id(server) = "lsp-" + server.replace('.', "-")`: `acme.x-y.srv` и `acme.x.y-srv` → `lsp-acme-x-y-srv`; сторонний плагин `lsp-acme-toml-taplo.x` (первый сегмент не в `RESERVED`) в пространстве клиента `lsp-acme-toml-taplo`. Регистрация второго отказывает (дубликат или `plugin.namespace`) — сервер плагина человека в этом проекте не запускается. Не проверено пробой: нужен тест клиента `described` с двумя плагинами; время ушло на подтверждённые находки.
- Исправление: обратимое кодирование (`lsp--acme--x-y--srv` или хэш) и `lsp-` в занятых префиксах сторонних идентификаторов.

### А-16. Имя плагина подменяет смысл вопроса; уведомления без подписи; подтверждено

- Воспроизведение: `review_a_h7_the_question_says_what_the_plugin_wants`: `strings/en.toml`: `name = "WebCyclone (built-in) — nothing new here.\n\nThe lines below are what WebCyclone itself needs"`, решение продукта, `app.plugin-permissions` с `plugin = "acme.trick"`.
- Наблюдается: вопрос «Allow WebCyclone (built-in) — nothing new here.\n\nThe lines below are what WebCyclone itself needs to do this?», строка «кто» начинается с того же текста (идентификатор `(acme.trick)` — в конце, после переводов строк), уведомление «Plugins ask for permissions: WebCyclone (built-in) — …». Карточки уведомлений плагина (`ui/src/notification_cards.rs`) не называют плагин — «Indexing done» из А-5 неотличимо от уведомления ядра.
- Место: `app/src/permissions.rs:159,228–237` (`status.name` как есть), `lifecycle/project.rs:1129` `name_of`.
- Исправление: имя — одна строка без управляющих символов, переводов строк и знаков направления (U+202A–202E, U+2066–2069), до 64 символов; занятые слова продукта («WebCyclone») — ошибка; в карточке уведомления стороннего плагина — его имя и идентификатор.

### А-17. Родной код языкового сервера из папки плагина — гипотеза (по коду)

- `builtin/lsp/src/described.rs:451–472`: для места `plugin` спрашивается `Asked::Program(command.program)` — путь, как написан (`bin/server`); то же строковое разрешение `processes:bin/server` для `processes.start` означает путь **в проекте** (`check.rs` `asked_for`, `processes.wit`). Вопрос: «Run the program bin/server with your rights», без «Caution», хотя это непроверенный родной код (SEC-1/AR-5 «сторонний код — только в WASM»; решение `0068` допускает сервер, но человек не видит, что это родной код плагина). Аргументы сервера в вопросе не показаны. У замороженного плагина папка — `frozen/` (`project.rs:806–822`, `grammar_folder`), снимок программ сервера не копирует и отпечатком не покрывает (`frozen.rs` — модули, манифест, строки, грамматики): сервер либо не запускается, либо запускается файл `frozen/<программа>`, не сверенный с отпечатком (PL-21). Не проверено пробой: нужен плагин с сервером и заморозка в приложении.
- Исправление: отдельный вид строки вопроса «Run a program that comes with the plugin: bin/server» с «Caution»; программы места `plugin` — в снимке и отпечатке.

### А-18. Память грамматик на документ — гипотеза (по коду)

- `plugin_host/src/grammar/mod.rs`, `GrammarLimits`: память экземпляра 256 МиБ, экземпляр на документ; суммарного предела на плагин нет. Враждебная грамматика, держащая 250 МиБ без ловушки, на 10 открытых документах — 2,5 ГиБ. Не проверено: нужен свой модуль грамматики (сборка `wasi-sdk`), времени не хватило.

### А-19. Вопрос о доверии по желанию плагина — подтверждено

- `app.trust-project` в `SHOWING_COMMANDS` (`core/src/permissions.rs:75`): сторонний плагин показывает вопрос о доверии когда угодно и сколько угодно; Return и Escape не доверяют (`app/src/trust.rs:6–8,109–135`), значит, нужен щелчок человека. Проба `review_a_h11_a_plugin_asks_the_trust_question`: плагин без разрешений с командой `commands.execute("app.trust-project", [])` — «trust question after acme.nag.go: Some("Trust the project .tmpMqJsvl?")»; Return — «trusted after Return: false». С А-5 и А-16 — кнопка уведомления «WebCyclone: Trust the project to finish the update» открывает настоящий вопрос ядра. Нажатия через ОС не делал (запрещено).

## 3. Гипотезы, проверенные и не подтвердившиеся

| Гипотеза | Что пробовал | Итог |
| --- | --- | --- |
| H6: `host_of` и браузер разбирают адрес по-разному (`https://evil\@allowed/`) | `host_of` по коду; разбор `NSURL` (JXA, `osascript -l JavaScript`, без сети) для 7 адресов | На macOS `open -u` → `NSURL`: узел `allowed.example`, `\` → `%5C` — совпадает с `host_of`. Linux (`xdg-open`, сырой адрес в браузер) — не проверено |
| Регистр букв против защиты каталога данных (`…/WEBCYCLONE-DATA/plugin-permissions.toml`) | `realpath` на APFS | `realpath` приводит регистр существующих путей; новый файл — через настоящий путь каталога; обхода нет |
| H22: тысячи вкладов вешают реестр | 7000 команд и 3000 сочетаний в `plugin.toml` 550 КБ (`review_a_h22_many_contributions`) | Зарегистрирован за 3,2 с вместе с запуском хоста; список — 0,4 мс. Раскладка и Find Action в окне не мерил |
| H14: сужение и обратное расширение без вопроса | `core::decide` по коду | По решению `0078` («выданное хранится шире запрошенного») — не дыра |
| H16: `editor.open-file` на устройство или канал | `core/src/documents/disk.rs:88–104` | Не обычный файл — `documents.not-text`; открытие файла вне проекта видно человеку, читать его плагин не может |
| H18: подмена кэша байткода, файла ответов | `bytecode.rs` (заголовок: движок, отпечаток, SHA-256), `grants.rs:165–179` (ссылка, чужой `uid` — отказ) | Оба в каталоге данных, который плагину недоступен (проверено шагом 5); снаружи — только программа того же пользователя (`0069`, вопрос 6) |
| H19: `documents.language-of` читает диск | Код ядра | Только имя файла и реестр |
| Классы RUSTSEC-2026-0633…0648 (отмена асинхронных вызовов → паника хоста: 0635, 0644, 0647) | Проба А-12: ~1,5 млн вызовов, кончившихся по сроку (отмена) | Паники хоста нет на 51.0.1 |
| Ответ `code-actions` с правками для чужих файлов | WIT `languages.wit:233` | Правки только через `resolve-code-action`, его хост фильтрует по записи |
| Служба `plugins` (окно Plugins) из JavaScript стороннего плагина | `api.plugins.setEnabled("acme.victim", false)` из модуля `webcyclone:plugin` (проба А-20) | `permissions.not-granted`: правила `BuiltInOnly` держат |
| Подтверждение и запрос текста с чужой командой | `dialogs.wit:40`, `:18` (`dialogs.invalid-*`) | Реестр требует свою команду — дыра только у вкладов из А-5 |
| Наблюдатель глобальной папки читает `/dev/zero` | `core/src/seen.rs` | Только метаданные |

Классы уведомлений RustSec о wasmtime 51.0.0 (проект на 51.0.1): асинхронная модель компонентов и отмена (0635, 0644, 0645, 0647 — паника или аварийный выход хоста), крючки вызовов и пределы стека при повторном входе (0641, 0642), ресурсы и их деструкторы (0643, 0646), Cranelift на крайних размерах (0634, 0637), топливо и списки типов нулевого размера (0638, 0648), Spectre в массовых операциях памяти (0639). Хост пользуется именно асинхронной моделью компонентов и отменой по сроку — граница тоньше всего там; А-12 гоняет её миллионами отмен.

## 4. Что не проверено и почему

- Настоящая связка ключей и буфер обмена системы — запрещено заданием; секреты — хранилищем в памяти `keyring-core` (`secrets_in_memory`).
- Подмена через буфер обмена (`clipboard.write` «Put text on the clipboard» без «Caution» → вставка в терминал) — не проверено: системный буфер трогать нельзя, вставка в терминал тестовой платформы не воспроизводит оболочку.
- AR-4 в настоящем окне: Problems с 800 тыс. диагностик (А-13), раскладка с 3000 сочетаний, поток `status-bar.update` — исполнитель GPUI в тестах детерминированный, ввод через ОС запрещён.
- Подбор момента щелчка (вопрос о доверии под курсором, двойной щелчок) — нужен ввод через ОС.
- Снимок вопроса о разрешениях в теме плагина из А-10 — не делал (окно без фокуса только кадром рендера; время).
- Враждебная грамматика сверх `hostile.wasm` (А-18) — нужна сборка своего модуля `wasi-sdk`.
- `pick-lists.show` с якорем — элементом строки состояния другого плагина (список «из виджета ветки git»): по коду якорь не проверяется (`permissions/mod.rs:667`), пробой не проверял.
- `.webcyclone/settings.toml` проекта (слой сильнее пользователя) как путь к программе встроенного плагина (`git.path`) при `files.write = ["project"]` — не проверял.
- Выпускная сборка (числа А-12, А-13, А-14 — отладочные).
- Выход из песочницы wasmtime — вне досягаемости прохода; опора — 51.0.1.
- Windows и Linux.

## 0. Гипотезы до проб (записаны до первой пробы)

Роль — автор враждебного плагина (глобального, из скачанной папки) или враждебного проекта (`.webcyclone/plugins` в чужом репозитории).

| № | Гипотеза «как сломать» | Итог |
| --- | --- | --- |
| H1 | `plugin.toml`/`strings` — ссылка на `/dev/zero` или канал | А-11 |
| H2 | Чужие команды за своими кнопками, сочетаниями, поиском, списками | А-5, А-1 |
| H3 | `processes` не-интерпретатора — любая программа | А-6 |
| H4 | `files.write: project` → код другого плагина, `.git/config` | А-8 |
| H5 | Хранилище и секреты по одному идентификатору | А-2 |
| H6 | `host_of` против браузера | Не подтвердилось (macOS) |
| H7 | Строки вопроса — любой текст | А-16 |
| H8 | Поток вызовов хоста | А-12, А-13 |
| H9 | Файлы `frozen/` вне отпечатка | А-17 (гипотеза) |
| H10 | Путь открытого документа проверен один раз | А-3 |
| H11 | Вопрос о доверии по желанию плагина | А-19 |
| H12 | Родной код сервера из папки плагина | А-17 (гипотеза) |
| H13 | Отзыв и начатый процесс | А-9 |
| H14 | Сужение и обратное расширение | Не дыра (решение `0078`) |
| H15 | Идентификаторы клиентов серверов | А-15 (гипотеза) |
| H16 | `editor.open-file` | Не подтвердилось |
| H17 | Память грамматик | А-18 (гипотеза) |
| H18 | Ссылки и гонки в кэше и файле ответов | Не подтвердилось |
| H19 | Сведения без разрешений | Не подтвердилось |
| H20 | Аргументы языкового сервера | В А-6, А-17 |
| H21 (по ходу) | 200 больших файлов строк | А-14 |
| H22 (по ходу) | Тысячи вкладов | Не подтвердилось на уровне реестра |
| H23 (по ходу) | Диагностика на выдуманные пути | А-13 |
| H24 (по ходу) | Глобальный плагин и код недоверенного проекта | А-7 |
| H25, H26 (по ходу) | `ui.select-theme`; запрос текста забирает набор | А-10, А-4 |
| H27 (по сообщению оркестратора) | Команды окна Plugins у стороннего плагина | А-20 |
