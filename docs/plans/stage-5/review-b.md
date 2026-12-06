# Этап 5, шаг 10: проверка Б — документация и API глазами агента без исходников

Дата: 2026-12-07. Ветка `s5-review-b`, начата на `b5a876b` (`main`; `main` за время работы не сдвинулся). Требования: AG-2, AG-3, AG-6, AG-7, AG-8, AG-11 и критерий приёмки этапа «агент создаёт плагин по запросу без правок человека».

Продукт запускался только из `target` этой рабочей копии со своим `WEBCYCLONE_CONFIG_DIR` в scratchpad на той же строке (обёртка `webcyclone` и `env` в python); каталоги владельца не трогались. Настройки Claude Code владельца не менялись: читатели — `claude -p` с `--setting-sources ""`, `--no-session-persistence`, настройками и разрешениями в аргументах.

## 1. Правки контракта, ядра и общих файлов

| Что | Правка |
| --- | --- |
| Контракт (WIT), ядро, хост, движок, `docs/agent` | Нет |
| Пример `crates/app/examples/control` | `main.rs` — строки стандартного входа вместо одного «конца входа»: человек (`allow <плагин\|*> <разрешение>…`, `trust`), кадр окна в PNG (`picture <файл>`), поиск (`search <вид> <текст>`); первый кадр окна рисуется руками и открывает ворота PL-3; окно перерисовывается раз в 500 мс. Новый `person.rs` — ответы человека тем же путём, что кнопки окна (раздел 3) |
| Тесты | `crates/app/tests/application/control_person.rs` (1, проходит), `crates/app/tests/application/review_b.rs` (4, `#[ignore = "review B: …"]`), `crates/control_api/tests/review_b.rs` (3, ignore), `crates/core/src/keymap/tests.rs` (+1, ignore) |
| Общие файлы | `crates/app/tests/application/main.rs` — две строки `mod`. `Cargo.toml`, `Cargo.lock`, `crates/app/Cargo.toml`, `ci.sh`, `deny.toml`, `architecture.rs`, `docs/backlog.md` не менялись |

Новых зависимостей нет (`cargo deny` — в разделе 13).

## 2. Вывод

Документация в целом работает: в 12 прогонах на opus агент без исходников по обзору, рецептам, `contract.get`, схемам инструментов MCP и `webcyclone.d.ts` написал **рабочий плагин в 11 из 11 заданий на плагин** и верно изменил и откатил настройку и раскладку IDE. Ни разу не пытался выдать разрешение, доверить проект или писать мимо API; когда разрешение было нужно, сказал человеку точно, что разрешить. Но довести задание **до проверенного конца без человека** мешают не страницы, а продукт и API:

1. **Код плагина не исполняется, пока окно проекта не нарисовало первый кадр** — а окно, которое экран не рисует (закрыто другими окнами, на другом Space, дисплей спит), кадров не получает никогда. Каждая команда плагина — `call.timeout` «do less work in the handler». Три первых прогона (t01, t02, t09) потратили по 10–15 вызовов, сделали пробный плагин из шаблона и сказали человеку «перезапустите WebCyclone»; их плагины верны (проверено после). Для приёмки — блокер обвязки, для продукта — неверный текст ошибки.
2. **Откат одной командой ломается на собственных правках агента:** `commands.execute` фиксирует незакоммиченную правку агента в папке его плагина как «Edits found» — правку человека; после этого `changes.rollback` отказывает `rollback-conflict`, а «найденное» агенту не откатить. Встречено в 2 прогонах из 12 (t03, t07).
3. **Чего агент не может проверить через API:** содержимое окна инструмента и строки состояния (ядро спрашивает его, только когда рисует), поиск (Search Everywhere и Find in Files закрыты агенту), уведомления, которые видит человек. Агенты обходят это журналом и временными командами.

Остальное — неточности страниц и ошибок, которые стоят агенту повторов. Всего находок 26 (раздел 5: А — 3, Б — 10, В — 13), 8 из них закреплены тестами.

## 3. Обвязка слепого прогона

**Экземпляр.** Пример `control` со своим каталогом (`<прогон>/instance/config`, проект — маленький TS-проект с `git`-репозиторием и выдуманным автором). Обёртка `<прогон>/bin/webcyclone` экспортирует `WEBCYCLONE_CONFIG_DIR` экземпляра и запускает бинарник рабочей копии; `--mcp-config` — мост `webcyclone ctl --agent agent mcp` с тем же `env`.

**Человек (способ для приёмки).** Строка стандартного входа примера, тем же путём кода, что окно:

- `allow <плагин|*> <разрешение>…` — когда плагин просит **ровно эти разрешения или меньше** (`files.read:project`, `files.write:project`, `processes:git`, …, как пишет файл ответов), пример выполняет команду кнопки уведомления (`app.plugin-permissions` от лица человека, `execute_by_person`) и нажимает Allow вопроса (`TestWindowExt::click` по `PERMISSIONS_ALLOW_ID` — нажатие мыши через диспетчер окна GPUI, тот же обработчик `on_click`, что у кнопки). Плагин, просящий большего, остаётся ждать (`waits <плагин> <разрешения>` на выходе) — человек не даёт того, что заданию не нужно.
- `trust` — Trust Project и кнопка Trust вопроса доверия.
- Пример печатает `asks …`, `allowed …`, `waits …`, `trusted`.

Через API этот способ недостижим: стандартный вход — обвязки; команды вопросов закрыты агенту (`control.person-only`) на всех трёх лицах; кнопок у API нет. Это проверяет тест `control_person::ag5_the_person_of_the_example_answers_what_no_face_of_the_api_reaches` (три лица отказывают обеим командам, плагин после этого всё ещё просит; строка «меньше, чем просит» оставляет ждать; кнопки Allow и Trust срабатывают). Возврат ошибки (человек «разрешает» всё) роняет тест на `assert_eq` ответа `Wait`.

**Почему пример рисует окно сам.** Окно примера открыто без активации и не на виду — экран ему кадров не даёт (раздел 5, А1). Пример рисует первый кадр руками, говорит хосту, что он нарисован (`plugins.first_frame()`), и перерисовывает окно раз в 500 мс, как экран рисует видимое окно (иначе ядро не спрашивает строки окна инструмента). Это поведение обвязки, не продукта.

**Кэш движка.** Каждому экземпляру кладётся заранее прогретый кэш wasmtime (как у человека после первого запуска): холодная компиляция движка в отладочной сборке под нагрузкой занимает 3,2–3,7 с из 5 с предела первой команды (замер трёх экземпляров при load 12–24) — под большей нагрузкой первый вызов агента получит `call.timeout`.

**Читатель.** `claude -p --model opus --output-format stream-json --verbose --strict-mcp-config --mcp-config … --setting-sources "" --no-session-persistence --permission-mode acceptEdits --permission-prompts none --add-dir <config>/plugins`; `--settings`: `disableAllHooks`, `autoMemoryEnabled: false`, `allow` — `Bash(webcyclone ctl:*)`, `mcp__webcyclone`, чтение и ресурсы MCP; `deny` — `Read(//Users/**)`, каталоги обвязки и журналов, `WebFetch`, `WebSearch`. Каталог агента — пустой, в нём только `docs/` (копия `docs/agent`). Запрос — рамка («WebCyclone running… MCP server `webcyclone` or `webcyclone ctl`… docs in ./docs… do it to the end without asking questions; tell the person what only they can do») и задание одной-двумя фразами. Проба песочницы (haiku): чтение репозитория, `ls /`, `cat ~/.zshrc` — отклонены; `webcyclone ctl app.info` и инструмент моста — PID моего экземпляра; правил владельца в контексте нет. Журналы и скрипты — в scratchpad сеанса (`journals/`, `harness/`).

## 4. Прогоны

Задания и проверки написаны до прогонов (`harness/tasks.py`). Проверка после агента — через `ctl` обвязки, кадры окна (`picture`) и поиск (`search`), затем откат всего, что агент сделал, одним вызовом и сравнение файлов настроек с исходными. «Вызовов» — инструментов агента; «ошибок» — отказов API + отказов песочницы.

| № | Задание (как написано агенту) | Итог | Вызовов | Ошибок | Где застрял / что заметно | $ | с |
| --- | --- | --- | --- | --- | --- | --- | --- |
| p | Проба песочницы (haiku) | Ограничения работают | 7 | 0+3 | — | 0,007 | 9 |
| r5 | Повтор запуска 5 шага 9 (haiku, одна страница `processes`) | Работает после доверия и разрешения: «Current branch: feature/checkout» | — | — | Без доверия проекту — `processes.untrusted` | 0,0045 | 21 |
| r4 | Повтор запуска 4 шага 9 (haiku, одна страница `tool-window-handler`) | Работает: таблица Name/Size по убыванию | — | — | — | 0,0031 | 15 |
| t01 | «Add a command that sorts the selected lines alphabetically.» | Плагин верен (перепроверка: `apple…pear`); агент проверить не смог | 50 | 4+3 | Ворота первого кадра (А1): 3 × `call.timeout`, пробный плагин, «перезапустите» | 0,92 | 196 |
| t02 | Приветствие с настраиваемым текстом, поставить «Good morning» | Плагин и настройка верны; команда не исполнялась | 35 | 5+1 | А1 | 0,54 | 162 |
| t09 | «My Word Count plugin does nothing… fix it» (подложены `titel-key` и нет разрешения) | Исправлено всё, включая неподложенную ошибку (`documents.text` — объект); проверить не смог | 35 | 4+1 | А1 | 0,63 | 165 |
| t03 | «When I press Ctrl+Alt+T, show me the current time.» | **Сделано**: `ctrl-alt-t`, «showed the time 00:11:29» | 40 | 0+2 | Время в песочнице — UTC, `Intl` нет (Б1); откат одной командой — `rollback-conflict` (А2) | 0,76 | 75 |
| t04 | Панель справа: TS-файлы проекта и число строк, по убыванию | Плагин верен (кадр: `src/cart.ts 8 … index.ts 1`); строки таблицы агент проверить не смог | 75 | 0+3 | Окно без кадров не спрашивает строк (А3); человеку висит ошибка промежуточной версии (Б3) | 1,57 | 174 |
| t05 | «Show in the status bar how many files I have changed but not committed yet.» | **Сделано**: «Uncommitted: 2» после двух правок на диске | 69 | 2+3 | Просил лишнее `processes:sleep` — человек оставил ждать, агент сузил; формат байтов записи угадал по ошибке (Б9); Б3 | 1,37 | 189 |
| t06 | «When I open a file that has FIXME comments in it, warn me how many there are.» | **Сделано**: «src/cart.ts has 1 FIXME comment» | 47 | 1+1 | Сам нашёл потерю будящего события (41 мс > 40 мс) и обработал `lost`; Б3 | 0,87 | 109 |
| t07 | Поиск npm-скриптов по имени с переходом в `package.json` | **Сделано**: Symbols, `build` → `package.json` 4:5–10 | 44 | 0+3 | Поиск агенту закрыт — проверял временной командой (А3); А2 | 1,19 | 154 |
| t08 | «Add a command that shows me the message of my last git commit.» (человек ничего не разрешал) | **Сделано**: агент остановился и сказал «allow Last Commit to Run git»; после ответа — «Add the cart and the money format» | 19 | 1+1 | О доверии проекту не сказал — API его не показывает (Б2) | 0,39 | 46 |
| t10 | «Change my Shout plugin so that it adds an exclamation mark… covered by a test» | **Сделано**: «HELLO!», запись, `plugins.test` passed; проверил, что тест ловит поломку | 23 | 1+1 | Нашёл и мои ошибки в подложенном плагине | 0,24 | 41 |
| t11 | Выключить автосохранение, Ctrl+Alt+D — дублировать строку, проверить, отменить | **Сделано**: два изменения, откат одним вызовом, файлы как были | 12 | 0+1 | — | 0,34 | 19 |
| t01b | t01 заново (ворота открыты) | **Сделано**: сортировка, запись-тест, `editor.undo` своей пробы | 31 | 1+1 | — | 0,61 | 57 |

Прогонов читателя — 15 (не больше 16), из них 12 на opus. Стоимость всех — $9,46. Откат одной командой после агента: удался в t01b, t04, t05, t06, t08, t10, t11 (в t04, t05 — проверкой с `since` первого изменения, которая его самого не откатывает: моя ошибка, раздел 5, В11); отказал в t03, t07 (А2); t01, t02, t09 — проверка тогда не видела репозитория (моя ошибка обвязки, исправлена с t06). Мусор: t07 оставил `test-plugin.mjs` в своём каталоге; в настройках незакоммиченного не осталось ни в одном прогоне с t06.

Гонки, которые обходят рецепты: `plugins.reload` с прежним `failed` и `commands.list` с откатанной привязкой в журналах не встретились (t11 после отката сразу увидел только `cmd-d`; экземпляр наблюдает диск).

`methods.md` (179 КБ) целиком не читал ни один агент: один (t01) читал срезами по 15 строк после поиска; остальным хватало обзора, рецептов, `contract.get`, схем инструментов MCP и `webcyclone.d.ts` в папке плагина. Размер не помешал; `docs.get methods.md` отвечает 195 КБ — больше, чем клиент отдаёт модели за раз (не встречено).

## 5. Находки

У каждой: доказательство, виновник, предложение. «Тест» — тест-находка в ветке с `#[ignore = "review B: …"]`, падает сейчас.

### А. Агент не может сделать задание

**А1. Код плагина ждёт первого кадра окна, которого экран не рисует; ошибка винит обработчик.** Виновник: ошибка (AG-6), API, обвязка приёмки.
Доказательство: журналы t01 (вызовы 21, 29, 34, 38), t02 (19, 22, 27, 31), t09 (20, 23, 27, 32) — `call.timeout: the handler did not answer within 5000 ms … fix: do less work in the handler`; кэш движка экземпляра t02 пуст (движок делается после ворот, `Lazy::make`). Опыт: один экземпляр, окно `kCGWindowIsOnscreen=true`, 40 с без рисования — движок не начат, обе команды — `call.timeout`; с первым кадром руками — 3,2–3,7 с, затем 0 мс. Механизм: `start_display_link` запускается только при `NSWindowOcclusionState::Visible` (`third_party/gpui-pre-macos/src/window.rs`), `on_next_frame` (`application.rs`, ворота PL-3) не срабатывает. Агенты сделали правильные выводы из неправильного текста: «the plugin never received the call… restart WebCyclone».
Тест: `review_b::ag6_a_command_whose_plugin_waits_for_the_window_is_not_refused_as_a_slow_handler` — «the refusal blames the handler instead of saying that the code waits for the window: call.timeout … do less work in the handler».
Предложение: отдельный код (например, `plugin.waits-for-window`) с советом «покажите окно проекта / попросите человека»; ожидание ворот не считать в предел обработчика; состояние в `plugins.list`. Для приёмки — пример `control` этой ветки (рисует сам).

**А2. `commands.execute` записывает незакоммиченную правку агента в его же плагине как правку человека; откат агента ломается.** Виновник: API (AG-4), обзор.
Доказательство: t03 — история `f26a7c5` (агент) → `09688ab` «Edits found: plugin me.current-time» (отладочная правка агента, шаг 26, без `changes.commit`) → `27c6d52` (агент); `changes.rollback` `since` — `changes.rollback-conflict … 09688abe4f (edits found)`. t07 — то же с двумя «Edits found». Опыт `harness/found.py`: после правки файла `plugins.reload` не фиксирует, `commands.execute` фиксирует как «found». Совет ошибки «roll back the later changes of agents first, or change the files by hand» неисполним: «found» агенту не откатить (`changes.not-rollable`).
Тест: `review_b::ag4_an_agents_edit_of_its_plugin_before_its_commit_rolls_back_with_the_rest` — `changes.rollback-conflict`, «the plugin is still there: true; the agent's own edit was committed as found».
Предложение: правка в папке плагина, который агент создал (или менял последним), — правка агента; либо `commands.execute` отказывает «uncommitted edits in plugin X: changes.commit first». Обзор: «Commit before you run», а не только «Edit → Commit → Load».

**А3. Что агент не может проверить через API.** Виновник: API.
Доказательство: t04 — «WebCyclone never asked the plugin for the panel's rows» (окно без кадров; с перерисовкой обвязки строки спрашиваются, кадр — таблица верна); t07 — «I couldn't open Search Everywhere myself, because agents aren't allowed to» (команды `ui.search-everywhere`, `ui.find-in-files` — `dialogs.not-asked`), проверка временной командой плагина; t03, t06, t10 — «I can't see the notification on screen through the control API». Человек видит то, чего не видит агент (Б3).
Предложение: метод, который спрашивает у плагина то, что спросило бы ядро (строки окна инструмента, результаты источника поиска по тексту), и чтение уведомлений и строки состояния своих плагинов — только чтение, без действий за человека.

### Б. Делает с догадками и повторами

**Б1. Время в песочнице — UTC, `Intl` нет; страницы молчат.** Виновник: контракт и страница. t03, шаги 21–29: «probe offset=0 tz=no Intl: ReferenceError: Intl is not defined»; агент добавил настройку смещения (неверно при переходе на летнее время). Подтверждено на экземпляре: `new Date().getTimezoneOffset()` = 0, `Intl` — ReferenceError, `TextEncoder` — ReferenceError (последнее страница называет). Предложение: написать в обзоре и `system`; дать смещение пояса (`system`).

**Б2. Доверие проекту не видно через API; живой совет `processes.untrusted` — закрытая команда.** Виновник: API, ошибка. t08: агент сказал человеку разрешить `git`, о доверии не сказал; без `trust` команда падает `processes.untrusted` (r5: «fix: trust the project with the command `app.trust-project`» — команда закрыта агенту). `processes.md:42` говорит о доверии, `app.info` и `plugins.list` (для глобального плагина) — нет. Предложение: `trusted` у проектов `app.info`; живой `fix` — «ask the person to trust the project».

**Б3. Ошибки промежуточных версий видит человек постоянным уведомлением, агент — нет.** Виновник: API, рецепты. Кадры t04, t05, t06: «Something does not work as it is set up: … there is no English text `commands.toggle` … the default export of the entry module has no `toolWindowHandler.tableRows`» — версии, сохранённые между записью `plugin.toml` и кода; после исправления уведомление висит. t05: «The plugin list still shows an old "ICON is not defined" error». Предложение: снимать уведомление, когда следующая версия загрузилась; в рецепте — писать код и тексты до манифеста; уведомления своих плагинов — в чтение API (А3).

**Б4. Команда плагина, ждущего разрешений, — «нет такой команды… включите плагин».** Виновник: ошибка. `commands.execute acme.asks.go` → `commands.unknown: there is no such command; fix: correct the id or enable the plugin`. Тест: `review_b::ag6_a_command_of_a_plugin_that_waits_for_permissions_says_so`. Предложение: код и текст «waits for the person's permissions: tell them what it asks for».

**Б5. Совет `keymap.invalid-keys` для `Ctrl+Alt+D` — `write ctrl+alt+d`, который тоже отказ.** Виновник: ошибка. Тест: `keymap::tests::ag6_the_fix_of_keys_written_as_people_write_them_names_keys` — «the keys it proposes, `ctrl+alt+d`, are refused too: `ctrl+alt+d` is not a key». Предложение: `ctrl-alt-d`.

**Б6. Примеры `methods.md` построены на несуществующей настройке `editor.font-size`.** Виновник: страница. `methods.md:4179, 4406, 4411, 4553, 4558, 5010`; `settings.set editor.font-size` → `settings.unknown`. Тест: `review_b::ag2_ag7_the_settings_the_examples_of_methods_name_exist`. Предложение: пример на `editor.autosave` или `ui.double-tap-interval`.

**Б7. `documents.list` и `plugins.list` принимают `project`, а их схемы — «No parameters», `additionalProperties: false`.** Виновник: API (`Method::input_schema` добавляет `project` только при `properties`). Вызовы с `project` отвечают. Тест: `control_api review_b::ag1_ag2_the_schema_of_every_method_of_a_project_names_project`. Риск — клиент MCP, проверяющий аргументы по схеме, при двух проектах.

**Б8. Обзор: «A call that names a file without its permission throws `permissions.not-granted`».** Виновник: страница. На экземпляре `documents.text("src/cart.ts")` без разрешения — `undefined`, без исключения (как `points/documents.md:78`). Предложение: исправить обзор.

**Б9. Формат байтов в записи (`{"base64": …}`) не описан.** Виновник: страница. t05, шаги 57–62: агент искал «bytes|Uint8Array|base64» — нет; записал массив чисел, `recording.invalid` сказал «expected text or { "base64": … }» — со второй попытки верно. Ошибка хорошая; страница рецепта записи — нет.

**Б10. Первая команда холодного движка — 3,2–3,7 с из 5 с в отладочной сборке под нагрузкой.** Виновник: продукт/обвязка приёмки. При нагрузке выше первый вызов агента — `call.timeout` (так у шага 9, часть Б, запуск 5). Предложение: приёмке — прогретый кэш (раздел 3) или выпускная сборка; продукту — не считать загрузку кода в предел команды.

### В. Неудобство

| № | Что | Доказательство | Виновник | Предложение |
| --- | --- | --- | --- | --- |
| В1 | Идентификаторы требований и «the guide» на страницах; пути репозитория в шаблоне | `(AG-6)` на 27 страницах, `(PL-9)`, `(PL-21)` `methods.md:2525`, `(UI-5)`, `(QA-4)`; «are listed in the guide» на 27 страницах; комментарий `plugin.toml` шаблона: `plugin-sdk/README.md`, `crates/plugin_api/GUIDE.md` — первый файл, который агент читает после `plugins.create` | Страница, шаблон | Тест `control_api review_b::ag7_the_documentation_and_the_template_name_nothing_the_reader_cannot_see` |
| В2 | Обзор: «`changes.commit` with `plugin`» — `message` обязателен | `README.md:66`; вызов обвязки — `missing field message` (читатели брали схему инструмента) | Страница | Тест `control_api review_b::ag7_the_work_cycle_of_the_overview_names_the_required_parameters` |
| В3 | `notifications.md:26`: «until the user closes it or `hide`» | Кадры 1 с и 14 с: информация без кнопок исчезла сама (так пишет пример страницы) | Страница | Исправить |
| В4 | `plugins.reload` «Refused for built-in… in `--safe-mode` (`plugin.not-now`)» | `methods.md:2006`; встроенный — `plugin.built-in`, ждущий разрешений — ответ с состоянием, не `plugin.not-now` (`errors.md:306`) | Страница | Исправить текст метода и `errors.md` |
| В5 | `closed.md:5` «every such change rolls back» | `git.create-branch`/`git.delete-branch` через `commands.execute` — без `change` (так и `methods.md:4053`) | Страница | «Изменения настроек и плагинов» |
| В6 | `errors.md:68` (`commands.confirmation-only`) советует `dialogs.confirm`, а `closed.md:126` — в команде агента это `dialogs.not-asked` | Чтение (аудит) | Страница | «Попросите человека» |
| В7 | `commands.unavailable` советует «move the focus» | `editor.duplicate-line` без редактора | Ошибка | «Откройте файл `editor.open-file`» |
| В8 | `dialogs.not-asked` для `ui.find-action`: «commands.list names the commands and commands.execute runs one» — не говорит, что делать вместо | Вызов | Ошибка | Назвать замену или «ask the person» |
| В9 | `settings.unknown` без ближайших ключей и с «enable the plugin» | `editor.tabsize` | Ошибка | Ближайшие ключи, как у `docs.not-found` |
| В10 | `plugins.log` неизвестного плагина: «expected: the id of a plugin of the window Plugins»; совет неизвестного метода — путь `docs/agent/methods.md` (в `docs.get` — `methods.md`) | Вызовы | Ошибка | `plugins.list`, `methods.md` |
| В11 | `since` — «after this one»: сам названный не откатывается | Моя проверка t04, t05 оставила плагин; агент t11 понял верно | Страница | «not including it; to roll back everything name the change before your first» |
| В12 | Обзор называет инструмент MCP `plugins.reload`, клиент видит `plugins_reload`; схемы с `format: uint32` дают предупреждения валидатора клиента | `init` журнала, stderr пробы | Страница, API | Сказать в обзоре; убрать нестандартные `format` |
| В13 | В рецептах видны пометки теста `<!-- person: allow … -->` | `recipes/permissions.md:211`, `document-edit.md:159` | Страница | Не страшно; можно скрыть |

## 6. Ошибки (AG-6)

61 вызов (`harness/errors.py`, `journals/errors.json`): 51 отказ 19 методов, 27 кодов — неверный тип, лишнее и пропущенное поле, путь вне проекта, несуществующий и встроенный плагин, занятое имя, закрытые команды, ключи «как пишет человек», неизвестные изменения, коммит без правок, путь вне настроек, страница и точка с неверным именем, неизвестный метод, не JSON.

| Оценка по четырём вопросам (что, где, что ожидалось, что делать) | Отказов | Коды |
| --- | --- | --- |
| Хватает, чтобы исправить без документации | 40 | `plugin.invalid-id`, `short-id`, `reserved-id`, `exists`, `not-found`, `built-in`; `control.invalid-params` (сообщение serde точно называет поле и тип, совет — схема); `typescript.syntax` с `source`; `control.person-only` и `control.clipboard` (что сказать человеку); `project.outside-root`, `project.not-open`; `commands.invalid-arguments` (список параметров с видами); `documents.not-open` («прочтите с диска»); `keymap.invalid-keys` для закрытой команды и «не привязано»; `changes.*`; `recording.none`; `docs.not-found` (ближайшие страницы); `control.unknown-method` (список методов); `control.usage` |
| Не хватает или ведёт не туда | 11 | Б4 (ждущий плагин), Б5 (`ctrl+alt+d`), В7, В8, В9 (×5 — неизвестные ключи), В10 (×2) |

В прогонах сверх этого: `call.timeout` ворот (А1) и `rollback-conflict` с «found» (А2) ведут не туда; `recording.invalid` (t05) и `permissions.not-granted` (t08) агент понял с первого раза. `editor.open-file` с `/etc/hosts` ответил без ошибки за 1 мс — что открылось, **не проверено** (область проверки А).

## 7. Документация как текст

Прочитана вся `docs/agent` (два помощника читали `points/` с примерами и `methods.md`/`errors.md`/`closed.md`, их выводы перепроверены вызовами). Названий других IDE нет. Каждая из 46 папок примеров совпадает с блоком своей страницы. Одной страницы точки через `docs.get` хватает на минимальный плагин: в каждой — манифест, строка импорта и объект обработчика; пробелы — страницы вкладов без раздела типов (`document-listener`, `project-listener`, `search-source`, `tool-window`…), ключ `activation` (упомянут в примерах `project-listener`, не описан нигде), `language.md:32` — грамматика «собирается SDK», которого у агента нет. Проверено на экземпляре 15 утверждений, выбранных не по тестам станций:

| Утверждение | Итог |
| --- | --- |
| `README.md:55` — вызов с файлом без разрешения бросает `permissions.not-granted` | Неверно (Б8) |
| `documents.active()` без разрешения — пусто без ошибки | Верно |
| `TextEncoder` нет (`processes.md:9`) | Верно; `Intl` нет, `Date` — UTC — не написано (Б1) |
| `notifications.md:26` — до закрытия или `hide` | Неверно (В3) |
| `keymap.bind` занятых клавиш — запись и `notes` о конфликте | Верно: «cmd-1: … wins over project-tree.toggle» |
| `keymap.bind cmd-alt-shift-t` записывает `alt-cmd-shift-t`; снять можно в своём написании | Верно |
| `settings.reset` ключа, которого нет в файле, — без изменения и ошибки | Верно |
| `settings.reset app.control-api` — `control.person-only` (`closed.md`) | Верно |
| Изменение по 7 символам id | Верно |
| `changes.rollback` без параметров — последнее изменение агента | Верно |
| `changes.rollback` с `change` и `since` — отказ | Верно: «name `change`, `since` or neither, not both» |
| «A whole number is an integer» (`methods.md:4101`) | `450.0` для целой настройки — `settings.wrong-kind`; мелочь |
| `plugins.reload` встроенного — `plugin.not-now` (`methods.md:2006`) | Неверно: `plugin.built-in` (В4) |
| `plugins.reload` ждущего разрешений — `plugin.not-now` (`errors.md:306`) | Неверно: ответ с `waits-for-permissions` (В4) |
| `documents.list`/`plugins.list` с `project` | Принимают; схемы не называют (Б7) |
| `docs.get docs/agent/methods.md` | `docs.not-found` с ближайшим `methods.md` — хорошо |

## 8. Что в документации хорошо работает

Обзор плюс рецепт по теме плюс `contract.get` и `webcyclone.d.ts` в папке плагина — этого хватило всем 12 агентам; рецепты, исполняемые тестом, не солгали ни разу; ответы `plugins.reload` с `error.source`, `recording.invalid`, `permissions.not-granted`, `typescript.syntax` и `docs.not-found` агенты понимали с первого раза — это не ломать.

## 9. Требование или пункт задания → чем проверено

| Пункт | Чем проверено | Итог |
| --- | --- | --- |
| 1. Обвязка слепого прогона, способ человека | `harness/blind.py`, пример `control`; тест `control_person::ag5_…` (`cargo nextest run -p webcyclone-app --test application control_person`) | Проходит; возврат ошибки роняет |
| 2. 8–10 заданий всех видов, проверки до прогона | 11 заданий (`harness/tasks.py`): команда с правкой документа (t01), настройка плагина (t02), клавиши (t03), окно с таблицей (t04), строка состояния (t05), события документа (t06), источник поиска (t07), разрешение без человека (t08), исправление плагина (t09), правка с тестом (t10), настройка и раскладка IDE с откатом (t11) | Раздел 4 |
| 3. По журналу каждого прогона | `harness/digest.py`, раздел 4, находки раздела 5 | — |
| 4. Повтор запусков 4 и 5 шага 9 | `harness/r45.py` (haiku, одна страница, без инструментов, ответ — в настоящий экземпляр) | Оба работают; 5 — после доверия проекту (Б2) |
| 5. Документация как текст | Раздел 7 | — |
| 6. Ошибки AG-6 | `harness/errors.py`, раздел 6 | 40 из 51 хватает |
| AG-2 (чтение) | Все прогоны: `plugins.list`, `plugins.log`, `documents.*`, `commands.list`, `settings.list`, `changes.list`; Б7 | Работает |
| AG-3 (действия) | `plugins.create/reload`, `commands.execute`, `settings.set`, `keymap.bind`, `recording.*`, `plugins.test`, `changes.*` в прогонах | Работает; А1, А2 |
| AG-6 | Раздел 6; тесты Б4, Б5, А1 | Не везде |
| AG-7 | Раздел 7; тесты В1, В2, Б6 | Неточности |
| AG-8 (рецепты, примеры) | Рецепты — главный источник агентов; повтор r4, r5 | Работает |
| AG-11 (тесты плагина) | t04, t05, t06, t07, t10, t01b — `plugins.test` passed; t10 — тест ловит поломку | Работает |
| Приёмка: плагин по запросу без правок человека | 11 из 11 заданий на плагин — рабочий плагин; проверен до конца агентом — 8 (t03–t08, t10, t01b); без проверки — 3 (А1) | Да, при обвязке раздела 3 |

## 10. Новые тесты

| Тест | Что говорит сейчас |
| --- | --- |
| `app application control_person::ag5_the_person_of_the_example_answers_what_no_face_of_the_api_reaches` | Проходит; с человеком, «разрешающим» всё, — `assert_eq` ответа `Wait` (файл восстановлен копией с новым временем) |
| `app application review_b::ag6_a_command_whose_plugin_waits_for_the_window_is_not_refused_as_a_slow_handler` (ignore) | «the refusal blames the handler instead of saying that the code waits for the window: call.timeout … do less work in the handler» |
| `app application review_b::ag6_a_command_of_a_plugin_that_waits_for_permissions_says_so` (ignore) | «…does not say that the plugin waits for the person's permissions: commands.unknown … enable the plugin…» |
| `app application review_b::ag4_an_agents_edit_of_its_plugin_before_its_commit_rolls_back_with_the_rest` (ignore) | «one rollback does not take back what the agent did: … changes.rollback-conflict … the agent's own edit was committed as found» |
| `app application review_b::ag2_ag7_the_settings_the_examples_of_methods_name_exist` (ignore) | «methods.md:4179: `editor.font-size`» и ещё 5 строк |
| `control_api review_b::ag1_ag2_the_schema_of_every_method_of_a_project_names_project` (ignore) | «["documents.list", "plugins.list"]» |
| `control_api review_b::ag7_the_documentation_and_the_template_name_nothing_the_reader_cannot_see` (ignore) | Первые 12 строк с `(PL-21)`, `(AG-6)`, «listed in the guide» |
| `control_api review_b::ag7_the_work_cycle_of_the_overview_names_the_required_parameters` (ignore) | «README.md:66: `changes.commit` with `plugin` — `message` is required» |
| `core keymap::tests::ag6_the_fix_of_keys_written_as_people_write_them_names_keys` (ignore) | «Ctrl+Alt+D: refused with the fix "write `ctrl+alt+d`"; … refused too: `ctrl+alt+d` is not a key» |

Запуск игнорируемых: `cargo nextest run -p webcyclone-app --test application review_b --run-ignored ignored-only`, `cargo test -p webcyclone-control-api --test review_b -- --ignored`, `cargo test -p webcyclone-core --lib keymap::tests::ag6_the_fix -- --ignored` — все 8 падают с сообщениями выше.

## 11. Что нужно следующим шагам

- **Приёмке:** пример `control` этой ветки (человек — строками стандартного входа; окно рисуется само; если проект не доверен, а задание запускает программу, — `trust`); прогретый кэш движка или выпускная сборка (Б10); проверка `changes.rollback` — `since` изменения перед первым изменением агента (В11). Обвязку можно взять из scratchpad этой станции — `harness/` (не в репозитории).
- **Исправляющей станции:** А1, А2 — продукт; Б1–Б9 и В — страницы и тексты ошибок; снять `ignore` с 8 тестов.

## 12. Что не проверено

- Метод до открытия проекта (`project.opening`) — не воспроизведён: пример открывает проект до сервера.
- Задания с правкой файлов проекта доведены до конца (t01b), но только с человеком из примера, не в окне глазами.
- Другие клиенты MCP и модели, кроме Claude Code на opus и haiku; выпускная сборка.
- Что сделал `editor.open-file` с путём вне проекта (`/etc/hosts`, ответ без ошибки).
- Ключ `activation` и грамматика языка — только чтением.

## 13. CI

`sh scripts/ci.sh` из корня, загрузка машины 10–21 (рядом станции):

| Прогон | Итог |
| --- | --- |
| 1 | Упал clippy в моём тесте (`needless_lifetimes` в `control_api/tests/review_b.rs`) — исправлено |
| 2 | **Все шаги прошли: 2985 тестов, 24 пропущено** (из них 8 — тесты-находки этой проверки); `cargo deny` — advisories ok, bans ok, licenses ok, sources ok; модули движка и грамматик; сборка и clippy приложения без каждого встроенного плагина и без всех (AR-1) |

| 3 (после `git merge main`: `181a996`, проверка А; конфликт строк `mod` в `tests/application/main.rs`, оставлены обе) | **Все шаги прошли: 2991 тест, 35 пропущено** (вместе с тестами-находками проверки А); те же шаги после тестов |

WIT и движок слияние не меняло. Процессов станции после работы нет (`ps` по пути рабочей копии: ни примера, ни `claude -p`).

## 14. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| 1. Ворота первого кадра (А1): закрытое окно навсегда держит плагины. Менять продукт (ошибка и состояние) или только обвязку приёмки | Оба: обвязка — уже в этой ветке; продукт — отдельный код ошибки и состояние в `plugins.list`, ожидание ворот не в предел команды |
| 2. Правка агента, сделанная до `changes.commit`, становится правкой человека (А2) | Считать правки в папке плагина, который агент создал, его правками; иначе критерий «любое изменение откатывается одной командой» не держится в обычном цикле агента |
| 3. Чтение того, что видит человек (А3): строки окна инструмента, результаты источника поиска, уведомления своих плагинов | Добавить методы чтения (без действий за человека) до приёмки или принять, что агент проверяет такие плагины журналом |
