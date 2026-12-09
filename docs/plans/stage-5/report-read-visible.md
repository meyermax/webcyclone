# Этап 5, шаг 10: чтение того, что видит человек

Дата: 2026-12-09. Ветка `s5-read-visible`, начата на `f603de3` (`main`; за время работы `main` не сдвигался — см. раздел 9). Запись решения — `docs/decisions/0107-reading-what-the-person-sees.md`. Требования: AG-1, AG-2, AG-5, AG-6, AG-7, AG-8, SEC-1, AR-4, REL-1, QA-1, QA-2. Основа: решение владельца `0106` (вопрос 5), проверка Б (`review-b.md`, находка А3, прогоны t04, t05, t07). Машина: macOS 26.2, Rust 1.100.0; загрузка во время работы 18–55 (соседние станции).

Нарушений правил запуска нет: каждый бинарник (`webcyclone ctl`, примеры `control`, `control_reading`) запускался из `target` рабочей копии с `WEBCYCLONE_CONFIG_DIR` каталога в scratchpad на той же строке (аргументы — списком из python); каталоги, связка ключей и буфер обмена владельца не трогались; процессы завершались сами (пример — концом стандартного входа), после работы `ps` чист (раздел 9).

## 1. Правки контракта, ядра и общих файлов

| Где | Правка |
| --- | --- |
| Контракт (WIT, `generated.rs`, модуль-движок) | Нет |
| `core` | `ErrorCode::ToolWindowsHidden` (`tool-windows.hidden`); история `NotificationStore` хранит время и номер показа, `past()` → `PastNotification` (показано ли сейчас); `SearchResults::start_source` (один источник тем же `start_one`, предел вызова `within`); `Calls::search_within` (предел поиска короче 60 с — без таймера у вызывающего) |
| `ui` | `ToolWindowPanel::read` (`tool_windows/panel/reading.rs`) — содержимое окна тем же путём, что панель; `texts_of` общий с панелью; `Elements::expansion`, `Level::elements`, `Page::into_parts`; `MainWindow::is_tool_window_open`; `Messages::on_screen` — зеркало карточки «не используется», `not_used_title`, `error_line` |
| `plugin_host` | `Statuses` хранит историю сказанного человеку о плагине (`Told`, до 100, «взято назад»), `ProjectPlugins::told()` |
| `control_api` | Четыре метода (`methods/tool_windows.rs`, `search.rs`, `notifications.rs`, `status_bar.rs`), `Source::Shown`, `API_VERSION` 0.8.0, `methods.stamp`; сервер кладёт в область агента обработчик любого метода главного потока (`handler.rs`); `json_size`; объяснение `tool-windows.hidden`, новые смыслы `plugin.built-in`, `tool-windows.unknown`, `search.unknown`; советы `dialogs.not-asked` для `ui.search-everywhere` и `ui.find-in-files` называют `search.results`; строка «Check it» страниц точек (`points::CHECKED_BY`) |
| Приложение | Обработчики `control/{tool_windows,search,notifications,status_bar,shown}.rs`; пять строк в `control/mod.rs`; пример `control_reading` — часть `shown` (замер) |
| Общие файлы | `docs/backlog.md` — убрана строка 2026-12-07 «Чего агент не проверит через API», две строки в конце; `crates/app/tests/application/main.rs` — строка `mod visible;`. `Cargo.toml`, `Cargo.lock`, `crates/app/Cargo.toml`, `application.rs`, `architecture.rs`, `ci.sh`, `deny.toml` — без правок |
| Страницы для агента | Генератором: `methods.md`, `errors.md`, `closed.md`, 12 страниц `points/`; руками: обзор `README.md` (раздел «Check what the person sees», строки «Check» цикла и вступления), рецепты `tool-window.md`, `first-command.md`, `permissions.md` (ответы — тестом `recipes::` в режиме обновления), `recipes/tool-window/src/main.ts` |

Новых зависимостей нет; `cargo deny` — в прогоне `ci.sh` (раздел 8).

## 2. Метод → что отвечает → чьё закрыто → предел → тесты (лицо) → возврат ошибки

| Метод | Что отвечает | Чьё закрыто | Пределы | Тесты (лица) | Возврат ошибки |
| --- | --- | --- | --- | --- | --- |
| `tool-windows.content` | Окно стороннего плагина как его нарисует ядро: вид, заголовок, элементы списка или уровня дерева (`parent`), строки текста, столбцы и строки таблицы (`first`, `count`, `sort`), поля формы со значениями плагина; выделение; `message` (пусто, ошибка), `plugin_error`; `total`, `truncated` | Окна ядра и встроенных — `plugin.built-in`; закрытое окно — `tool-windows.hidden` с командой; набранное человеком в форме не отдаётся | 4 КиБ / 4 МиБ / 30 с; `count` 1–1000 | `visible::ag2_ag1_the_rows_of_a_table_are_the_ones_the_window_draws_by_each_face` (три лица: ответ = нарисованные строки, выделение, страница, порядок, отказ `hidden`, `wrong-content`), `…a_list_a_tree_a_text_and_a_form…` (три лица), `…ag6_sec1_what_is_no_window…` (три лица), `…ag5_sec1_rel1…` (сокет, `ctl`, MCP по одному), `…ag5_ag6_a_plugin_that_waits…`, `…ag2_ar4…changes_nothing` | Числа без группировки — «1204» против «1,204»; подпись = id — `["item-0"…]` против нарисованного; без проверки открытости — «answered …, where each face must refuse»; без отказа встроенным — `tool-windows.hidden` вместо `plugin.built-in` |
| `search.results` | Результаты одного источника стороннего плагина, порядок палитры, цель выбора данными; `ended`, `plugin_error` | Источники ядра и встроенных — `plugin.built-in`; пустой текст — `control.invalid-params` | 4 КиБ / 1 МиБ / 70 с; `limit` 1–100, `seconds` 1–60 | `visible::ag2_ag1_ag6_the_results_of_a_search_source_and_what_they_open` (три лица), `…ag5_sec1_rel1…` (буфер агенту — `control.clipboard`; источник, который ищет дольше `seconds`, — `ended: false` с тем, что добавил) | Без сортировки — `build` раньше `build:prod`; без `unless_not_registered` — `search.unknown` вместо `plugin.not-now` |
| `notifications.list` | Уведомления плагина и ядра о нём (ошибки версии и файлов, вопрос о разрешениях): текст, вид, время, `shown`, кнопки; история | Уведомления ядра не о сторонних плагинах не отдаются (тест: ошибка файла настроек); `plugin` встроенного — `plugin.built-in` | 4 КиБ / 1 МиБ / 2 с; `count` 1–200 | `visible::ag2_ag1_ag6_the_notifications_about_a_plugin_and_their_history` (три лица: показано, снято плагином, ошибка версии и взятие назад), `…ag5_ag6_a_plugin_that_waits…` (вопрос `app.plugins-ask`), рецепты `first-command`, `permissions` | `shown` всегда истинно — «the history: … "shown":true»; подстрока id вместо id в скобках — модульный тест `notifications::tests` красный |
| `status-bar.items` | Пункты строки состояния стороннего плагина: текст, подсказка, уровень, значок, `visible`, команда клика с названием | Пункты ядра и встроенных (ветка, документ) не отдаются; `plugin` встроенного — `plugin.built-in` | 4 КиБ / 256 КиБ / 2 с | `visible::ag2_ag1_the_items_of_the_status_bar_of_a_plugin` (три лица: `initial`, после `update`, скрытый) | `visible` всегда истинно — «"visible": Bool(true)» против `false`; метод, который запускает команду, — разные ответы лиц |

Общие сторожа и тесты класса:

| Тест | Что держит | Возврат ошибки |
| --- | --- | --- |
| `review_a_fixes::ag5_every_method_that_acts_makes_code_run_as_the_agent` (дополнен) | Каждый метод главного потока (`Runs::Main`, `Long`) — и читающий — имеет сценарий; код, который он заставил исполниться (строки окна, поиск), — вызов агента: буфер — `control.clipboard`. 13 сценариев чтения добавлены к 13 действиям | Сервер оборачивает только действия — «tool-windows.content: the code it made run got the clipboard: ["tag-0 rows: the person's secret 0"]» |
| `reading::sec1_ag5_no_answer_has_a_secret_or_the_clipboard` (дополнен) | Плагин, чьи окно, поиск, уведомление, строка состояния показали бы секрет и буфер: ни один ответ их не содержит, чтения получают `control.clipboard` и `control.person-only` | То же нарушение — «tool-windows.content: … "secret s3cr3t-of-the-plugin clipboard copied-by-the-person"» |
| `visible::ag5_sec1_rel1_the_code_a_read_runs_is_the_agents_and_a_hung_one_is_refused` | Чтение окна и поиска агентом — `control.clipboard`; обработчик за пределом — `call.timeout` с состоянием плагина («the plugin is `…` now») меньше чем за 20 с | То же нарушение — «got the person's» |
| `visible::ag2_ar4_reading_what_the_person_sees_changes_nothing` | Чтения всех видов всеми лицами: состояние окна (фокус, окна, строки, уведомления, строка состояния), нарисованные строки, история уведомлений, файлы каталога настроек — прежние; закрытое окно закрытым и осталось | Метод, который запускает команду, — `State` до и после различаются |
| `control_api table::ag1_ag6_no_answer_has_error_at_its_top_where_ctl_prints_a_refusal` (новый) | Ни у одного ответа нет поля `error` верхнего уровня: `ctl` печатает отказ как `{"error": …}` | Поле `error` вместо `plugin_error` — красный с именем метода |
| `control_api points::ag7_ag2_the_pages_name_the_methods_that_check_what_a_point_shows` (новый) | Строки «Check it» называют точки и отвечающие методы; каждый метод `Source::Shown` назван на странице точки | Без `notifications.list` в строках — «notifications.list reads what the plugins show and no page of a point names it» |
| `faces::ag1_qa1_…` (`THROUGH` + 4 строки), `reading::ag1_ag7_every_method_answers_as_its_schema…` (+4 вызова), `reading::ag5_ag2_reading_works_in_safe_mode` (+3), `reading::ar4_the_methods_that_read_start_nothing_that_stays` (+5 файлов), `control_api` `policy` (перечень источников), `table` и `review_a` (диапазоны: 3 → 8), `errors` | Сторожа таблицы и лиц для новых методов | `ar4_…start_nothing…` сам нашёл таймер GPUI в первом виде `search.rs` (раздел 4) |
| `ui reading::tests` (2), `app control::notifications::tests` (1) | Имя значка словами контракта; совпадения в единицах UTF-16; вопрос о разрешениях называет плагины по id | Без дефисов — «action:expandall» против «action:expand-all»; байты вместо единиц — 12 против 7; подстрока id — `acme.count` найден в «(acme.count-words» |

Порча — в рабочей копии, файлы возвращались копией с новым временем изменения (`touch`), `git diff` после — пуст; сборка один раз отказала агентом защиты (`Operation not permitted` при переименовании архива), повторена.

## 3. Требование или пункт задания → чем проверено

Команды — из корня рабочей копии: `cargo nextest run -p webcyclone-app --test application -E 'test(/^visible::|^reading::|^faces::ag1_qa1|^review_a_fixes::ag5_every|^recipes::/)'`, `cargo nextest run -p webcyclone-control-api`; итог — раздел 8.

| Пункт | Чем проверено | Итог |
| --- | --- | --- |
| 1а. Содержимое окна: каждый вид контракта 0.4.0, заголовки, строки и ячейки, выделение, пусто, ошибка; тот же путь данных; окно без кадров; закрытое — отказ с командой | `visible::` таблица, список/дерево/текст/форма; настоящий процесс (раздел 5): чтение до первого рисования окна, снимок совпал | Проходит |
| 1б. Поиск: тот же вызов, пределы, порядок, цель данными | `visible::…search_source…`, раздел 5 (`author.bookmarks` из примеров `docs/agent`, свой источник) | Проходит |
| 1в. Уведомления плагина и ядра о нём, история, кнопки | `visible::…notifications…`, `…waits_for_permissions…`, рецепты | Проходит |
| 1г. Строка состояния: текст, подсказка, виден ли, команда названием | `visible::…status_bar…`, снимок | Проходит |
| 2. Чьё: правило `plugins.log`, отказ встроенным, данные человека, секрет и буфер | `…ag6_sec1_what_is_no_window…`, `…notifications…` (ошибка файла настроек не отдаётся), форма — набранное не отдаётся, `reading::sec1_ag5_…` | Проходит |
| 3. Вызов агента; сторож по таблице; вид метода; `--safe-mode`; ничего не меняется | `review_a_fixes::ag5_every…`, `visible::ag5_sec1_rel1…`, `reading::ag5_ag2_reading_works_in_safe_mode`, `visible::ag2_ar4…` | Проходит |
| 4. Пределы, `truncated`, мусор, огромный текст, несуществующее с ближайшими, зависший и ждущий плагин | Диапазоны — `control_api table`, `review_a`; `count: 0` — отказ тремя лицами; ближайшие — `tabel` → `acme.sees.table`, `fnd` → `acme.sees.find`; ждущий — `plugin.not-now` с разрешениями; зависший — `call.timeout` с состоянием | Проходит |
| 4. Главный поток и покой | Пример `control_reading`, часть `shown` (раздел 6) | Главный поток ≤ 0,18 мс; покой 0,01 → 0,02 с за 60 с |
| 5. Три лица и сторожа | `THROUGH`, тесты `visible::` через `faces`/`refused` | Проходит |
| 6. Страницы | Генератор (`update-plugin-api.sh`), `recipes::` (14), `agent_docs`, `points` | Проходит |
| 7. Настоящий процесс | Раздел 5 | Совпало со снимками |
| 8. Слепой читатель | Раздел 7 | Оба нашли и использовали методы |
| AR-4 | Главный поток — раздел 6; сторож текста обработчиков | — |
| QA-1 | `sh scripts/ci.sh` | Раздел 8 |
| QA-2 | Идентификаторы требований в именах тестов и в сообщении коммита | — |

## 4. Что нашлось по ходу

1. **Ответ с полем `error` наверху неотличим от отказа в выводе `ctl`.** Первый вид ответа `tool-windows.content` и `search.results` нёс ошибку обработчика полем `error`; основа трёх лиц прочла такой ответ `ctl` как отказ («invalid type: null, expected struct Error»). Агент, читающий строку `ctl`, ошибся бы так же. Поле — `plugin_error`; сторож по таблице на любой метод (раздел 2).
2. **Сторож AR-4 поймал одноразовый таймер GPUI** в первом виде `search.results` (ожидание `seconds`). Таймер убран: срок `seconds` — предел вызова источника в ядре (`Calls::search_within`), его держит уже работающий сторож пределов ядра; источник, который не кончил, — `call.timeout` → `ended: false` с тем, что добавил. Таймер `tokio` (тоже пробовал) не годится: ответ долгого метода в тестах ждёт исполнитель GPUI, не сервер.
3. **Плагин в тестах приложения регистрируется и мимо хоста** (`register_plugins` с `TrustLevel::ThirdParty`) — правило «чьё» берёт и статусы хоста, и плагины реестра с доверием `ThirdParty`; в продукте это одно множество.
4. **Вызов после зависшего.** Поиск с `seconds: 1` сразу после того, как предыдущий вызов того же плагина кончился `call.timeout` (`for (;;) {}`), не дошёл до кода за секунду; до зависшего — дошёл. Не разобрано; строка backlog.

## 5. Настоящий процесс: пример `control`

Скрипт `harness/real.py` (scratchpad): экземпляр со своим `config/`, плагины — `acme.sees` тестов (таблица, список, дерево, текст, форма, источник, пункт строки состояния, уведомление; в `tableRows` строка журнала на каждую спрошенную страницу) и три примера `docs/agent/examples` — `search-source` (`author.bookmarks`), `status-item` (`author.ready`), `notification` (`author.greeting`). Пример окна не рисует, кроме `picture` (окно не на экране — как в t04).

| Шаг (`webcyclone ctl`) | Ответ |
| --- | --- |
| `tool-windows.content acme.sees.table` до показа | `tool-windows.hidden`, `fix`: «commands.execute with `acme.sees.toggle-table`» |
| `commands.execute acme.sees.toggle-table` | Первый раз — `plugin.loading` (холодная компиляция движка, 5,2 с, Б10), второй — ответ |
| `tool-windows.content` до первого `picture` | Три строки: `src/cart.ts 1,204 ✓`, `src/index.ts 8`, `src/money.ts 75`; журнал плагина — одна строка `rows asked from 0, 100` до чтения (панель спросила при показе), две после |
| `picture table.png` | Снимок: столбцы File/Lines/Big, те же три строки с теми же числами и галочкой у первой — **совпадает с ответом** (просмотрено глазами); после снимка панель страницу заново не спрашивала |
| `… sort {"by": "lines", "descending": true}` | `cart 1,204`, `money 75`, `index 8`; окно на снимке после — в порядке плагина (ничего не изменилось) |
| `search.results author.bookmarks.actions "home"` | «Bookmark: Home Page», цель — команда `author.bookmarks.show` с `url` |
| `search.results acme.sees.fnd` | `search.unknown`, ближайшие `acme.sees.find`, `author.bookmarks.actions` |
| `status-bar.items` | `acme.sees.count` «Not counted», затем после команды «Counted: 1», `warning`; `author.ready` «Ready», «Nothing to do» |
| `commands.execute author.greeting.greet`, `notifications.list` | «Hello, World!», `shown: true`, кнопка «Again» → `author.greeting.greet` |
| `picture after.png` | Карточка «Hello, World!» с кнопкой «Again»; в строке состояния «Ready» и «Counted: 1» цветом предупреждения — **совпадает** |

Каждый вызов чтения — 21–32 мс всего (`ctl` с запуском процесса, отладочная сборка). Пример завершён концом стандартного входа (exit 0).

## 6. Замеры

Пример `control_reading`, новая часть `shown` (выпускная сборка, `-NSAppSleepDisabled YES`, окно без фокуса; загрузка машины 32–60): плагин `acme.big` с таблицей из 10 000 строк, списком из 10 000 элементов, текстом из 10 000 строк, источником поиска на 100 результатов, 100 уведомлениями в истории и пунктом строки состояния; главный поток — тот, что у продукта, с часами вокруг каждой задачи сервера (`ControlStartup::main_thread`), как в `0096`; агент — поток процесса на настоящем сокете, каждый вызов 30 раз.

| Вызов | Ответ | Главный поток, мс: p50 / p99 / max | Весь вызов, мс: p50 / p99 / max |
| --- | --- | --- | --- |
| `tool-windows.content` таблица, 1000 из 10 000 строк (10 страниц) | 66 770 Б | 0,046 / 0,080 / 0,080 | 6,0 / 16,2 / 16,2 |
| `tool-windows.content` таблица, 100 строк | 6 557 Б | 0,010 / 0,031 / 0,031 | 0,6 / 1,7 / 1,7 |
| `tool-windows.content` список, 1000 из 10 000 | 81 945 Б | 0,036 / 0,042 / 0,042 | 28,5 / 53,6 / 53,6 |
| `tool-windows.content` текст, 1000 из 10 000 строк | 38 052 Б | 0,032 / 0,038 / 0,038 | 6,2 / 16,2 / 16,2 |
| `search.results`, 100 результатов | 7 505 Б | 0,013 / 0,030 / 0,030 | 1,0 / 4,0 / 4,0 |
| `notifications.list`, 100 в истории | 15 559 Б | 0,097 / 0,182 / 0,182 | 0,3 / 0,8 / 0,8 |
| `status-bar.items` | 167 Б | 0,005 / 0,031 / 0,031 | 0,03 / 0,12 / 0,12 |

- **Главный поток:** худшее — 0,18 мс (`notifications.list`, три истории и ресурсы), меньше худшего, которое назвал `0096` (0,54 мс, `plugins.log` 1 МиБ). Окно и поиск на главном потоке только начинают вызовы плагина (до 0,08 мс за 10 страниц); ответ плагина в вид панели и обрезка — на потоке сервера. Весь вызов списка (53 мс) — код плагина, который строит 10 000 элементов, и их подготовка вне главного потока.
- **Покой:** время процессора процесса за 60 с покоя — 0,01 с до серии чтений и 0,02 с после (`ps`, точность 10 мс); в `0096` — 0,01 и 0,02. Обработчики не заводят ни подписок, ни таймеров (сторож текста `reading::ar4_…`); срок `seconds` поиска держит предел вызова ядра.
- Выпускная сборка после замера убрана (`cargo clean --release`, 2,7 ГиБ).

## 7. Слепой читатель

Обвязка — `harness/blind.py` (scratchpad): пример `control` этой ветки со своим `config/` (TS-проект с `git` и выдуманным автором, прогретый кэш движка из раздела 5), обёртка `webcyclone` с `WEBCYCLONE_CONFIG_DIR`, мост `webcyclone ctl --agent agent mcp`; человек — строкой `allow * files.read:project`. Читатель — `claude -p --model opus --strict-mcp-config --setting-sources "" --no-session-persistence --permission-mode acceptEdits --max-budget-usd 2.2` из пустого каталога с копией `docs/agent`; `deny` — `Read(//Users/**)`, сеть, каталоги обвязки. Задания — свои; проверка после — `ctl` обвязки и кадр окна. Журналы — `blind/r1`, `blind/r2` в scratchpad.

| № | Задание | Итог | Вызовов | Отказов API + песочницы | Новые методы | $ | с |
| --- | --- | --- | --- | --- | --- | --- | --- |
| r1 | «Add a panel on the right side of the window that lists the TypeScript files of my project with how many lines each has, the biggest first. Make sure it shows the right numbers.» | **Сделано**: таблица `cart 12`, `money 3`, `index.ts 1`, `src/index.ts 1`; кадр обвязки — то же | 30 | 0 + 7 | Прочёл рецепт `tool-window.md`, проверил окно `tool-windows.content` (в том числе в окне, которое экран не рисует); `notifications.list` — сам сказал человеку, что две ошибки промежуточных версий «are no longer on screen» | 0,87 | 109 |
| r2 | «I want to find my npm scripts by name with Search Everywhere; choosing one should open package.json at that script. Make it work and check it.» | **Сделано**: источник `symbols`, ранги, цель — место имени скрипта в `package.json` | 28 | 0 + 4 | Прочёл страницы `search-source`, `search-handler`, `search` (строка «Check it») и проверил `search.results` трижды (`build`, `lnt`, `zzz`) с целью каждого результата; `notifications.list` — вопрос о разрешениях отвечен | 0,58 | 79 |

Оба прогона — **$1,45**. Отказы песочницы — правила обвязки (`find`, `ls`, составные команды вне рабочего каталога), не API. r1 проверил числа строк временной командой плагина, которая пишет найденные файлы в журнал, — потому что песочница не дала ему `wc -l` в проекте, а не потому что не мог проверить окно: окно он проверил методом; временную команду убрал отдельным коммитом. Оба сказали человеку, что видит только он: расположение панели (r1) и что делает клик по результату (r2) — как и пишет обзор.

## 8. CI

`sh scripts/ci.sh` из корня, загрузка 18–55:

| Прогон | Итог |
| --- | --- |
| 1 | `format` — исправлено `cargo fmt` |
| 2 | Тесты: `plugin_sandbox_c::pl16_rel1_a_chain_does_not_start_again_from_the_list_of_the_plugin` — нестабильный под нагрузкой (строка backlog 2026-12-06), отдельно проходит (3,9 с, загрузка 33) |
| 3 | Тесты: `reading::ar4_the_methods_that_read_start_nothing_that_stays` — «src/control/search.rs has `timer(`» — мой таймер (раздел 4, пункт 2), исправлено |
| 4 | Тесты: `agent_changes::ar4_ag4_commits_and_statuses_wake_no_watcher_and_the_process_rests` — нестабильный под нагрузкой (строка backlog 2026-12-06), отдельно проходит (34,7 с) |
| 5 | Тесты: `lsp acceptance::ed6_prettier_of_the_project_formats` — «neither a result nor an error» при загрузке 46–55 (класс `lsp acceptance::*` правил этапа), отдельно проходит (4,1 с) |
| 6 | Тесты: `diff::ar4_show_diff_does_not_wait_for_git` — нестабильный под нагрузкой (строка backlog 2026-12-01), отдельно проходит (5,0 с, загрузка 28) |
| 7 | Копия `ci.sh` в scratchpad, где тесты идут с `--no-fail-fast` и шаги после них идут и при упавшем тесте: **3090 из 3091 тестов прошли, 16 пропущено**; упал `control_api reference::ag1_ag7_the_reference_of_the_methods_and_the_stamp_match_the_table` — я изменил текст `search.results` и не обновил `methods.md`; **все остальные шаги прошли**: модуль преобразователя, тесты документации, `cargo deny` (advisories ok, bans ok, licenses ok, sources ok), лицензии, модуль-движок, модули грамматик, сборка и clippy без каждого встроенного плагина и без всех (AR-1) — «ci.sh: all steps passed» |
| После 7 | `sh scripts/update-plugin-api.sh` (только `methods.md`), затем `cargo nextest run -p webcyclone-control-api` — 95 из 95, `recipes::`, `agent_docs`, `reading::ag1_ag7_…` — 15 из 15 |

Полный `ci.sh` без единого падения при загрузке 28–60 от соседних станций не получился ни разу: каждый прогон останавливался на своём нестабильном тесте из списка backlog (четыре разных; каждый отдельно проходит). Прогон 7 показывает, что, кроме исправленной страницы, падений нет. WIT и модуль-движок не менялись.

## 9. Что не сделано и не проверено

- Уведомления записи вызовов (`app.recording*`) и карточки отказа и ошибки команды плагина, которую запустил человек, `notifications.list` не отдаёт (строка backlog); пометки на полях и в тексте не читаются.
- Окно, которое плагин изменил без `refresh`: метод отвечает новым содержимым, человек видит прежнее — признака «устарело» в ответе нет (строка backlog).
- Вызов после зависшего (раздел 4, пункт 4) — не разобрано.
- Другие клиенты MCP и модели, кроме Claude Code на opus; выпускная сборка — только в замере.

## 10. Что нужно следующим шагам

- **Приёмке:** агент проверяет то, что видит человек, четырьмя методами; обвязка приёмки (пример `control`) может по-прежнему брать кадр `picture`, но для окна, поиска, уведомлений и строки состояния он больше не обязателен. Версия API управления — 0.8.0; если к слиянию соседние станции поднимут версию, — следующая.
- **Станциям «Файл ответов» и «Долги приёмки»:** сервер теперь кладёт в область агента обработчик любого метода главного потока; новый метод главного потока требует строки в `review_a_fixes::ag5_every…` (сторож падает с текстом).

## 11. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| 1. Новый источник чтения `Source::Shown` в закрытом перечне — по вашему решению `0106` (вопрос 5); вид методов — чтение (отвечают в `--safe-mode`), а не действие без записи | Оставить: методы ничего не меняют, в `--safe-mode` они честно говорят, что сторонние плагины не работают |
| 2. Ответ окна — то, что ядро получило бы, спросив сейчас; человек может видеть старое, если плагин забыл `refresh` | Оставить; признак «окно показывает устаревшее» — позже, по строке backlog, если приёмка на это наткнётся |
| 3. Уведомления записи вызовов и карточки отказа команды, которую запустил человек, не отдаются | Оставить до нужды: агент видит запись в `recording.list`, отказ своей команды — в ответе `commands.execute` |
