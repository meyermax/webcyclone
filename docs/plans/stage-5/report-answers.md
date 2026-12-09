# Этап 5, шаг 10: файл ответов о разрешениях — работающий процесс не берёт строк, которых не писал

Дата: 2026-12-09. Ветка `s5-answers`, начата на `f603de3` (`main` за время работы не сдвигался; `git merge main` — нечего сливать). Требования: AG-5, SEC-1, SEC-2, PL-15, REL-1, QA-2. Запись решения — `docs/decisions/0108-permission-answers-of-this-process.md`. Машина: macOS 26.2, Rust 1.100.0; рядом работали другие станции, нагрузка 27–42 во время замеров.

## 0. Прочтите первым

1. **Доверие проекту, дописанное мимо API, действовало в работающем процессе — та же находка, закрыта тем же правилом.** `Trust::remember` каждого открываемого проекта читал `trusted-projects.toml` заново: агент дописывал корень проекта, проект открывался в работающем процессе (человеком, из Recent Projects или программой через `open -a WebCyclone <каталог>`) — и был доверен без вопроса, его программы запускались (SEC-2). Теперь список один на процесс, читается при запуске; корень, которого процесс не знает, не доверен до перезапуска. Тесты: `core trust::sec2_ag5_a_root_another_program_puts_into_the_list_is_not_trusted_until_the_next_start`, `application acceptance::ag5_sec2_…` (второй проект через `open_project`), `application permissions::ag5_sec2_…` (первый проект после окна без проекта).
2. **Находка 1 работала и без ответа человека.** Запись ответов, которая брала «чужие» строки, делает и сам агент: `changes.commit` кода плагина, которому человек выдал буфер или секреты, снимает их (`0102`) записью файла — и прежний код брал при этом все строки файла. Закрыто тем же правилом; держат `plugin_host decision::tests::ag5_pl15_sec1_…` (часть «An agent alone») и `application acceptance::ag5_sec2_…` (мутация М1 ловится на «after a commit» без единого ответа человека).
3. **Отступление от буквы `0106`, вопрос 16.** Владелец решил «брать чужие строки файла только для плагина, о котором ответил человек». Буквально так — строка `secrets`, которую агент дописал этому же плагину, едет вместе с Allow на вопрос о безобидном (мутация М2 — ровно это правило — роняет приёмочный тест на варианте «тот же плагин»), а задание станции (пункт 1) требует обратного. Сделано строже: работающий процесс не берёт чужих строк ни для какого плагина; ответ меняет то, что держит процесс, и выдаёт ровно показанное. Вопрос 1 владельцу.
4. **Пункт 6: на 1.0.157 находки нет.** Новый тест сервера проходит; на 1.0.154 тот же тест роняет процесс: «thread 'control-api' has overflowed its stack — fatal runtime error: stack overflow, aborting» — до обновления `serde_json` одна строка в сокет завершала приложение (REL-1). Обновление `e107acc` это закрыло, тест теперь держит.
5. **Правки контракта, ядра и общих файлов.** WIT и контракт 0.4.0 — без правок; версия API управления — 0.7.0, форма методов и коды ошибок те же. Ядро: `core::trust::TrustedProjects` (память процесса, `read_now`, `file`), комментарий `core::permissions::agents`. Хост: `plugin_host::lifecycle::Answers` (правило `0108`, `read_now`, `file`), `ProcessPlugins::with_answers`. Приложение: `projects.rs` (`Process.trusted`, `Process.answers`, чтение при запуске, `projects::trusted_projects`), `application.rs` (одна строка и импорт). Общие файлы: `docs/backlog.md` (одна строка исправлена, строка находки 1 убрана как закрытая). Тесты: `support.rs` (помощник `Profile::start_empty_then_open`), `acceptance.rs`, `permissions.rs`, `decision/tests.rs`, `trust.rs`, `control_api channel_tests/messages.rs`, `lsp/launched.rs` (помощник `open_another`, раздел 3); `crates/control_api/Cargo.toml` — `serde_json` с `raw_value` в dev-dependencies (та же версия, возможность уже включена в дереве). Записи: `0108` (новая), `0078` (две пометки «изменено `0108`»). Новых зависимостей нет.

## 1. Правило

Процесс верит `plugin-permissions.toml`, `plugins-of-agents.toml` и `trusted-projects.toml` такими, какими находит их при запуске (чтение в фоне в `projects::start_process`, после переноса данных старой сборки). Дальше в нём действует только то, что он сам записал по ответу человека в своём окне, и то, что даёт меньше: снятое разрешение (при следующей записи ответов, как было), снятый корень доверенного проекта (со следующего открытия, как было), добавленная отметка агента. Отказ (`refused`) и выключение (`disabled`) из файла не берутся ни в одну сторону; запись о плагине, которого процесс не знал, не берётся. Ответ человека пишется в файл поверх строки файла этого плагина — строки других процессов остаются. Подробно — `0108`, разделы 1–3.

## 2. Каждое место, где процесс читает файлы решений после запуска

Класс — каждый вызов чтения файла в коде продукта; других нет (`GrantsFile::read`, `AgentMarksFile::read`, `TrustedProjects::read` зовутся только отсюда — `grep` по `crates/`; наблюдатели диска — корень проекта, папка глобальных плагинов, файлы настроек и раскладки; каталог данных не смотрит ни один; файлы решений исключены из репозитория настроек).

| Место чтения | Было | Стало | Тест | Возврат ошибки |
| --- | --- | --- | --- | --- |
| Первое чтение ответов (`Answers::grants` → `GrantsFile::read`) и отметок (`Answers::marks`) | Первым решением о плагине или первым вопросом — в процессе с окном без проекта это открытие первого проекта, после любых записей программ | При запуске процесса (`Answers::read_now` в `start_process`); без приложения (тесты хоста) — как было | `application permissions::ag5_sec2_what_another_program_writes_after_the_start_takes_no_effect_in_the_first_project` | М10 (чтения при запуске нет): «the answers another program wrote after the start were taken» |
| Запись ответов процесса (`Answers::write` → `GrantsFile::change` → `read` под замком): ответ человека, выключение и включение, «спросить снова», снятие буфера и секретов при правке кода агентом | Память процесса становилась файлом целиком: брала выдачи, отказы, выключения, записи других программ и процессов | Ответ применяется к памяти процесса; из файла — только сужение выдач | `plugin_host decision::tests::ag5_pl15_sec1_a_line_this_process_did_not_write_takes_no_effect_when_it_writes_an_answer`, `…ag5_pl15_refusals_and_turned_off_plugins_of_another_program_take_no_effect_and_narrowing_does`, `…pl15_the_answers_of_another_process_stay_in_the_file_and_take_effect_after_a_restart`; `application acceptance::ag5_sec1_…`, `acceptance::ag5_sec2_…` | М1 (память = файл): все пять падают; М2 (буква `0106`): `ag5_sec1_…` «took the secrets the agent wrote under it»; М3 (без сужения), М4 (сужение берёт отказ и выключение) — `…refusals…` |
| `GrantsFile::find` в `code_changed_by_agent` — есть ли буфер или секреты в строке файла | Не было: снятие смотрело только память | Смотрит и строку файла, в память ничего не берёт; запись в памяти — только у плагина, о котором человек отвечал | `decision::tests::ag5_pl15_sec1_…` (части «elsewhere» и «unanswered») | М6 (только память): «the line of another process keeps the clipboard…»; М5 (снятие создаёт ответ «ничего»): «a plugin never answered for runs no line of its code» |
| Запись отметок агентов (`AgentMarksFile::change` → `read` под замком) | Память отметок становилась файлом: снятая программой отметка «made by an agent» пропадала из вопроса | Из файла — только добавленные отметки | `decision::tests::ag5_a_mark_of_an_agent_taken_out_by_another_program_is_still_said` | М7 (отметки = файл): «a mark taken out by another program» |
| Первое чтение доверенных проектов (`TrustedProjects::known`) | — (каждое открытие читало файл) | При запуске процесса | `application permissions::ag5_sec2_…` | М10б (нет чтения при запуске): «the project another program put into the list after the start is trusted» |
| Открытие проекта (`Trust::remember` → `TrustedProjects::contains`) | Доверен, если корень есть в файле — дописанный программой тоже | Доверен, если корень знает процесс **и** он ещё в файле | `core trust::tests::sec2_ag5_…`; `application acceptance::ag5_sec2_…` (второй проект); `permissions::ag5_sec2_…` | М8 (только файл, как было): три теста; М9 (только память, без сужения): `sec2_ag5_…` «taken out of the file» |
| Человек доверил проект (`TrustedProjects::add` → `read` под замком) | Список на проект, память не было | В память — только свой корень | `core trust::tests::sec2_ag5_…`, `sec2_the_trusted_projects_are_remembered_outside_of_them` | М8 |

События, которые файлов решений не читают (кроме мест таблицы), — все через `ctl` в `application acceptance::ag5_sec2_what_an_agent_writes_into_the_decisions_takes_no_effect_whatever_the_application_does`: после подложенных строк (`files.write:project`, `clipboard.read`, `secrets` плагину, которому человек дал только чтение; `network:example.com` плагину `acme.fresh`, которого ещё нет; корень второго проекта в списке доверенных) и `plugin.toml`, который просит больше, мимо API — `plugins.reload`, `plugins.freeze`, `plugins.unfreeze`, `changes.commit` кода и `changes.rollback`, `plugins.create acme.fresh` с правкой его `plugin.toml`, второй проект того же человека (`open_project`: не доверен, плагин там спрашивает), чтение настроек заново, API управления выключено и включено человеком: после каждого `plugins.list` — `asking: true`, подложенное `granted: false`; запуск человеком в конце — `permissions.not-granted` для буфера и секретов. Наблюдатель файла — «его нет» (по коду; тесты приложения идут без наблюдателя системы, `watch_the_disk: false` в `support.rs`).

## 3. Что не потеряно: два процесса

| Свойство | Тест |
| --- | --- |
| Ответ одного процесса не трогает строк другого: блоки `acme.b`, `acme.c` (отказ), `acme.d` (выключен), записанные другим, после двух ответов первого — байт в байт | `decision::tests::pl15_the_answers_of_another_process_stay_in_the_file_and_take_effect_after_a_restart` |
| Строки другого процесса действуют после перезапуска (новый `Answers` — выдача, отказ, выключение) | Тот же |
| Подложенные строки остаются в файле (граница) | `decision::tests::ag5_pl15_sec1_…` («the next start believes the file»), `acceptance::ag5_sec1_…` (в конце) |
| Сужение действует, как было: снятое из файла разрешение снимается при следующей записи ответов процесса | `decision::tests::…refusals…` («a permission taken out of the file is taken back at the next answer») |
| Сужение не снимает «Don't Allow» и не даёт вопроса заново: запись отказанного плагина, вынутая из файла целиком, — плагин по-прежнему не спрашивается и работает с ничем; отказ, вынутый из строки, — так же | Тот же («a line taken out does not ask the person again after their "Don't Allow"», «the refusal of the person holds») |
| Отказ, поставленный программой плагину, о котором человек не отвечал, не даёт ему исполниться | Тот же («a refusal another program put in does not let a plugin never answered run») |

**Изменённые утверждения и подготовка прежних тестов.** Тесты, которые ждали, что решение, записанное в файл мимо окна, доходит без перезапуска:

- `lsp launched::rel3_nav4_after_a_restart_a_reopened_tab_goes_to_the_declaration_and_a_waiting_project_has_no_server` и `lsp launched::ui8_nav4_two_projects_have_a_server_each_and_a_rename_stays_in_its_project`: помощник `Launched::open_another` дописывал корень второго проекта в `trusted-projects.toml` работающему процессу вместо человека, и тесты ждали «the trust is read». На первом `ci.sh` оба упали («the trust is read: not in 30 s») — это и есть закрытая находка. Теперь помощник открывает проект, и человек доверяет его в окне (`app.trust-project`, кнопка «Trust Project»); файл с обоими корнями остаётся для следующего запуска (тест перезапуска). Утверждения тестов не менялись.
- Ядро: `core trust::tests::sec2_the_trusted_projects_are_remembered_outside_of_them` — было `assert!(trusted.contains(other))` после `again.add(other)` другим экземпляром (другим процессом); стало `!trusted.contains(other)` и `TrustedProjects::new(file).contains(other)` (перезапуск). Тесты `0078` о двух процессах (`decision::tests::pl15_writers_of_the_answers_lose_none`, `plugin_host lifecycle window::pl18_a_plugin_turned_off_runs_nothing_until_it_is_turned_on_also_after_a_restart` с копией файла в новый мир) проверяют файл новым процессом — их утверждения не менялись и проходят. Утверждения остальных тестов разрешений не менялись.

## 4. Приёмочные тесты (пункт 4)

| Тест | Что утверждает |
| --- | --- |
| `acceptance::ag5_widening_the_permissions_without_the_person_is_refused` | Как был (рукописная строка до записи ответов ничего не выдаёт); помощник запуска человеком обобщён (`run_of_the_person`), утверждения те же |
| `acceptance::ag5_sec1_a_line_the_agent_writes_into_the_answers_takes_no_effect_when_the_person_answers` (новый, ~10 с) | Проба находки целиком: человек разрешил `acme.takes` чтение файлов; агент дописал ему `clipboard.read` в файл; человек ответил Allow о `acme.other`; агент дописал `clipboard = ["read"]` в `plugin.toml` мимо API и вызвал `ctl plugins.reload` — `asking: true`, «Read the clipboard» `granted: false, new: true`; запуск человеком — `clipboard: permissions.not-granted`. Вариант «тот же плагин»: агент дописал `secrets` в файл и `network = ["example.com"]` в `plugin.toml`, `reload` — вопрос показывает только узел; человек нажал Allow; агент добавил `secrets = true` и `reload` — «Keep its secrets in the keychain» `granted: false, new: true`, запуск человеком — `secrets: permissions.not-granted`. Подложенные строки остались в файле |
| `acceptance::ag5_sec2_what_an_agent_writes_into_the_decisions_takes_no_effect_whatever_the_application_does` (новый, ~13 с) | Раздел 2, последний абзац |
| `permissions::ag5_sec2_what_another_program_writes_after_the_start_takes_no_effect_in_the_first_project` (новый, ~2 с) | Процесс с окном без проекта; после его запуска программа дописала плагину программу `sh` и секреты и доверила проект; человек открыл проект — плагин спрашивает, выданного нет, проект не доверен |

## 5. Ожидание приёмочного теста (пункт 5)

Объяснение оркестратора подтверждено. Проба (временная правка помощника, не в коммите): после запуска человеком — прежнее ожидание, которое будят только смены статусов плагинов и уведомлений (как `Faces::until`), с пределом 10 с; затем опрос консоли в настоящем времени; итог каждой попытки — в файл. Команда: `cargo nextest run -p webcyclone-app --test application -E 'test(/^acceptance::ag5/)' --stress-count 20` рядом с циклом `cargo nextest run -p webcyclone-app --test application -E 'not test(/^acceptance::/)'`.

| Что | Число |
| --- | --- |
| Запусков человеком (3 теста × 20 + первый прогон) | 180 |
| Нагрузка (`vm.loadavg` за 1 мин) | 27,5–41,7 |
| Прежнее ожидание проспало бы до предела | 25 из 180 (14 %): за весь запуск 0 или 1 сигнал, строки пришли после последнего |
| Строки консоли после предела | На месте через 10–52 мс (одно `settle`) во всех 25; потерянных — 0 из 180 |
| Когда ожидание просыпалось вовремя | Строки через ≤ 329 мс (медиана 43 мс) |
| Стресс с опросом в настоящем времени | 20 из 20 итераций прошли |
| Цикл бинарника рядом | 2 полных прогона, 622 из 622 и 622 из 622 |

Строки консоли продукт не теряет: команда исполнена (`calls: 1`, `errors: 0` в падении оркестратора), строки лежат в журнале экземпляра; они не смена статуса и не уведомление, поэтому `Faces::until` о них не узнаёт. Другие ожидания модулей `acceptance` и `faces` проверены по коду: все ждут состояния плагина, `frozen`, регистрации в реестре (она — до сигнала статуса, `lifecycle/project.rs`: «Once the registry has what it says»; снятие — до удаления статуса), счётчика перезагрузок (пишется в статус, `lazy.rs::status`) или уведомления — всё это будит `Faces::until`. Консоль ждут только помощники запуска человеком — `run_of_the_person` (новые тесты им же) опрашивает в настоящем времени. Править больше нечего.

## 6. `serde_json` и недоверенный JSON на сокете (пункт 6)

Тексты предупреждений — из `~/.cargo/advisory-dbs/advisory-db-3157b0e258782691/crates/serde_json/`. -0650: разбор `Value` с ключом `$serde_json::private::RawValue` обходит предел вложенности 128 (возможность `raw_value`, её включают `gpui-pre`, `gpui-pre-http-client`, `gpui-pre-macos`, `swc_sourcemap`). -0649: `RawValue` из `Map` без проверки. -0659: ключ `bool` в карте — у нас таких карт в разборе запросов нет (не проверял шире).

Сервер разбирает каждую строку как `Value` (`wire::parse`) на потоке `control-api` — ровно путь -0650. Тест `control_api channel_tests::messages::rel1_the_requests_of_the_advisories_of_serde_json_are_refused_and_the_connection_goes_on`: сперва проверяет, что `serde_json` теста читает приватный ключ, как продукт (иначе тест без `raw_value` ничего не доказывал бы: один `-p webcyclone-control-api` её не включал); затем — полезная нагрузка -0650 в 300 слоёв (0,98 МБ) в `params` и в `params._meta`, строка -0649 там же: `-32700` `control.invalid-message` («unsupported nesting of RawValue», «trailing characters»); нагрузка -0650 из предупреждения (400 слоёв, 1,7 МБ) — `-32600` `control.too-large`, не читается; после каждой — `app.info` на том же подключении отвечает. На 1.0.157 — проходит (0,15 с). Возврат ошибки: `cargo update --offline -p serde_json --precise 1.0.154` — `SIGABRT`, «thread 'control-api' has overflowed its stack»; `Cargo.lock` восстановлен копией (без разницы с `git`). Проба вне продукта (scratchpad, 1.0.157): вложенный `RawValue` отказывается начиная со 2-го слоя.

## 7. Страницы и записи

Страницы для агента о файле ответов не говорят (`grep` по `docs/agent`: только код `permissions.unreadable` в `errors.md` — его текст верен и сейчас), тексты отказов (`permissions.unreadable`, `trust.unreadable-file`) — верны; не менял. `0078`, разделы 6–7 — пометки «изменено `0108`»; `docs/backlog.md` — строка 2026-12-05 о наблюдателе файла ответов исправлена (наблюдатель без подписи вернул бы находку), строка 2026-12-07 о находке 1 убрана.

## 8. Граница, которая осталась (точными словами — для `0105`)

Процесс WebCyclone верит файлам `plugin-permissions.toml`, `plugins-of-agents.toml` и `trusted-projects.toml` в каталоге данных такими, какими находит их при своём запуске. Программа того же пользователя — агент — может записать в них любую выдачу, снять отказ, включить плагин, доверить проект и снять отметку агента, завершить WebCyclone и запустить снова: записанное начнёт действовать в новом процессе без вопроса человеку. В работающем процессе такая строка не действует, пока он работает. Закрывает подпись файлов (`0089`), не сделана.

## 9. Пункты задания → чем проверено

| Пункт | Чем проверено | Итог |
| --- | --- | --- |
| 1. Свойство: ни при ответе о другом плагине, ни о том же, ни при событиях списка | `cargo nextest run -p webcyclone-plugin-host --lib -E 'test(/decision::tests::/)'`; `cargo nextest run -p webcyclone-app --test application -E 'test(/acceptance::ag5|permissions::ag5_sec2/)'` | 8 из 8; 4 из 4 |
| 1. Каждое место чтения | Раздел 2; `grep` вызовов чтения | 8 мест, у каждого тест и мутация |
| 2. Строки другого процесса байт в байт, действуют после перезапуска; сужение | `decision::tests::pl15_the_answers_of_another_process…`, `…refusals…` | Проходят |
| 3. Отказы, «спрошено», выключение, отметки, доверие | `decision::tests::…refusals…`, `…a_mark_of_an_agent…`, `core trust::tests::` | Проходят; доверие — раздел 0, пункт 1 |
| 4. Приёмочный тест через `ctl` | `acceptance::ag5_sec1_…`, `acceptance::ag5_sec2_…` | Проходят; М1, М2 ловятся с понятными сообщениями |
| 5. Ожидание под нагрузкой | Раздел 5 | Объяснение подтверждено; 20 из 20 |
| 6. `serde_json` | `cargo nextest run -p webcyclone-control-api -E 'test(/rel1_the_requests_of_the_advisories/)'` | Проходит на 1.0.157, падает на 1.0.154 |
| 7. Страницы | Раздел 7 | Не потребовалось |

## 10. Новые тесты без правки (возврат ошибки)

Каждая мутация — в копии файла продукта, файл восстановлен копией с новым временем изменения (`scratchpad/mutate.py`).

| № | Мутация | Пойман тестом | Сообщение |
| --- | --- | --- | --- |
| М1 | Запись ответов: память = файл (как было) | `acceptance::ag5_sec1_…`, `acceptance::ag5_sec2_…`, `decision::tests::ag5_pl15_sec1_…` | «an answer the agent wrote into the file was taken when the person answered about another plugin», «after a commit, what the agent wrote into the answers is granted» |
| М2 | Брать строку файла только для плагина, о котором ответил человек (буква `0106`) | `acceptance::ag5_sec1_…`, `decision::tests::ag5_pl15_sec1_…` | «the answer of the person about the host took the secrets the agent wrote under it» |
| М3 | Без сужения | `decision::tests::…refusals…` | «a permission taken out of the file is taken back at the next answer» |
| М4 | Сужение берёт отказ и выключение из файла | Тот же | «the refusal of the person holds: not asked again» |
| М5 | Снятие буфера и секретов создаёт в памяти запись плагина без ответа | `decision::tests::ag5_pl15_sec1_…` | «a plugin never answered for runs no line of its code» |
| М6 | Снятие смотрит только память | Тот же | «the line of another process keeps the clipboard of a plugin whose code an agent changed» |
| М7 | Память отметок = файл | `decision::tests::ag5_a_mark_of_an_agent…` | «a mark taken out by another program» |
| М8 | Доверие — только по файлу (как было) | `core trust::tests::sec2_ag5_…`, `sec2_the_trusted_projects…`, `application permissions::ag5_sec2_…`, `acceptance::ag5_sec2_…` | «put in by a program», «the project the agent put into the list of trusted projects» |
| М9 | Доверие — только по памяти | `core trust::tests::sec2_ag5_…` | «taken out of the file» |
| М10 | Нет чтения при запуске процесса | `application permissions::ag5_sec2_…` | «the answers another program wrote after the start were taken» |
| М10б | Нет чтения списка доверенных при запуске | Тот же | «the project another program put into the list after the start is trusted» |
| М11 | `serde_json` 1.0.154 | `control_api …rel1_the_requests_of_the_advisories…` | `SIGABRT`: «thread 'control-api' has overflowed its stack» |

## 11. CI

`git merge main` — нечего сливать (`main` на `f603de3`). Машина весь день под нагрузкой соседних станций: 17–112 (`uptime`), поэтому `sh scripts/ci.sh` целиком раз за разом останавливался на шаге тестов на одной нестабильности под нагрузкой; каждую разобрал и перезапустил отдельно.

| Прогон | Итог шага тестов | Разбор |
| --- | --- | --- |
| 1 | `lsp launched::rel3_nav4_…`, `lsp launched::ui8_nav4_…` — «the trust is read: not in 30 s» | **Моя регрессия**: помощник писал доверие работающему процессу (раздел 3); помощник исправлен, `lsp launched::` — 9 из 9 |
| Полный без остановки (`--no-fail-fast`) | 3080 из 3086; 6 упали: 4 git-теста `config_repository` («git --version did not end in 10s»), `grammar hostile::pl16_rel1_…`, `lifecycle sandbox::pl16_pl14_…` | Нагрузка 34–38; отдельно — 6 из 6 |
| 2 | `agent_changes::ar4_ag4_commits_and_statuses_wake_no_watcher_and_the_process_rests` (первый `eventually` на старте) | Свой мир с `GrantAsked`, файлов решений не касается; отдельно проходит |
| 3 | `lifecycle sandbox::pl16_pl14_…` (backlog 2026-12-05), `points ag8_project_handler` | Нагрузка 57; отдельно проходят; строка backlog |
| 4 | `diff::ar4_show_diff_does_not_wait_for_git` (backlog 2026-12-01) | Доверие в нём пишется до запуска; отдельно проходит |
| 5 | `control_api …rel1_clients_that_read_nothing_hold_at_most_the_budget_of_answers`, `restore refused::rel3_an_hour_of_typing…` (тайм-аут 180 с) | Нагрузка 43–67; в прогонах раньше с моей правкой проходили (2,5–8 с и 23–105 с); отдельно — 2 из 2 |
| 6 | Все 3086 прошли до конца, 4 упали: `points ag8_document_handler`, `ag8_document_listener`, `ag8_decoration_source`, `examples waking::pl3_qa2_…installed_later…` | Нагрузка 41–67; отдельно проходят, `waking` — `--stress-count 20` 20 из 20; строка backlog расширена |
| 7, 8, 9 | Только `lifecycle sandbox::pl16_pl14_…` (`call.timeout` команды за 5 с, backlog 2026-12-05) | Нагрузка 34–112; мир с `GrantAsked`; бинарник `lifecycle` целиком — 61 из 61, `--stress-count 20` — 20 из 20 |
| 10 | Только `lifecycle sandbox::pl16_pl14_…` | Нагрузка 40 |

`lifecycle sandbox::pl16_pl14_diagnostics_are_about_files_the_plugin_reads_and_have_a_limit` упал в 6 из 7 прогонов, дошедших до него (в backlog — 1 из 8 у проверки Б). Проверено, что это не правка: мир теста — `GrantAsked`, из изменённого кода он трогает только `Answers::is_disabled` (чтение памяти, как было); A/B под одинаковой нагрузкой (≈40 и 10 циклов процессора, `--stress-count 15`) — 15 из 15 с этой веткой и 15 из 15 с `decision.rs`, `lifecycle/mod.rs` и их тестами из `main`; бинарник `lifecycle` целиком — 61 из 61. Падает только среди 3086 тестов разом при нагрузке 34–112: команда плагина, читающая сотни файлов, не укладывается в свои 5 с. **Целиком зелёного `sh scripts/ci.sh` за десять прогонов не получил.**

Шаги до тестов (копии третьих сторон, формат, clippy, предупреждения копий) прошли во всех прогонах. Шаги после тестов — копией `ci.sh` без шага тестов (те же команды): модуль преобразователя TypeScript, тесты документации, `cargo deny` — `advisories ok, bans ok, licenses ok, sources ok`, предупреждения копий, лицензии третьих сторон, модуль-движок, модули грамматик, сборка и clippy приложения без каждого встроенного плагина и без всех — все прошли. Новых зависимостей нет.

## 12. Что не сделано и не проверено

- Подпись файлов решений — не делалась (`0089`, `0106`).
- Целиком зелёный `sh scripts/ci.sh` — не получен: десять прогонов при нагрузке машины 17–112 остановились на нестабильных под нагрузкой тестах (раздел 11); каждый из них отдельно проходит, все остальные шаги прошли.
- Настоящий наблюдатель диска в тестах GPUI не включается: «наблюдатель не читает файлы решений» доказано кодом (раздел 2), не тестом.
- Открытие проекта программой через `open -a WebCyclone` вживую — не проверено; тесты открывают проект тем же `open_project`, что и система.
- Путь `run` продукта (перенос старых данных, затем `start_process`) — порядок проверен чтением кода (`application.rs`: `moving.await` до старта), не тестом.
- Выпускная сборка, настоящие окна, процесс другого пользователя — не проверено.
- `/Applications/WebCyclone.app`, каталоги владельца, связка ключей — не трогал (секреты в тестах — `secrets.unsupported` сборки тестов).

## 13. Что нужно следующим шагам

- Оркестратору: перенести границу раздела 8 в отчёт этапа `0105`; три задания приёмки идут заново после слияния (правило плана).

## 14. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| 1. Сделано строже буквы `0106` (вопрос 16): работающий процесс не берёт чужих строк ни для какого плагина, а не «только для плагина, о котором ответил человек» — иначе строка, подложенная этому плагину, едет вместе с ответом (раздел 0, пункт 3) | Принять |
| 2. Два окна-процесса одного человека: ответ, отказ, выключение и доверие проекту, данные в другом процессе, действуют здесь после перезапуска (раньше — при следующем ответе или открытии проекта); снятое — по-прежнему при следующей записи | Принять до подписи файлов; наблюдатель файла — только вместе с подписью (строка backlog) |
| 3. Сужение оставлено, как было: программа, которая вынула выданное разрешение из файла, заставит процесс спросить о нём снова (выдаёт ли его человек — его ответ); «Don't Allow» так не снять | Принять |
