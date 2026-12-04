# Отчёт шага 1 этапа 4: проба «Поверхность»

Дата: 2026-12-04. Станция «Проба поверхности», ветка `s4-probe-surface`. Код пробы — `prototype/stage4/surface/` (три пакета: `manifest`, `secrets`, `views`; что где — `README.md` там же). Требования: PL-2, PL-3, PL-9, PL-12, PL-13, PL-14, PL-15, PL-18, PL-19, PL-20, AR-5, SEC-1, SEC-2, QA-3, QA-4.

## 1. Вывод

- `plugin.toml` — это запись `manifest` контракта в TOML по механическому правилу (поля WIT — ключи, случай `contribution` — массив таблиц), плюс `implementation`, `activation`, `[permissions]`. Три плагина-примера разобраны, их записи приняты **настоящим реестром ядра**; разбор из памяти — 6,7 мкс, с диска со строками — 0,33–0,47 мс (медианы). Ошибки — с кодом и номером строки, и ошибки реестра тоже указывают на строку.
- Активация следует из вкладов: команда, окно, слушатель документов по языку, источник поиска. Явно плагин называет только `language:`, `project-file:` и (вопрос владельцу) `after-start`. Слушатель проекта и настройка не будят.
- Разрешения: восемь видов (пять из PL-14 и предложенный шестой — «команды других плагинов»), правило на каждую из 45 функций мира 0.3.0 (тест читает WIT), проверка файла по настоящему пути — 10–19 мкс, «кто вызвал» — 41 нс. Выданное — в каталоге данных; на macOS он совпадает с каталогом настроек, который на этапе 5 станет репозиторием агента (AG-4, AG-5) — **вопрос владельцу**.
- Таблица gpui-kit 0.11.0 (`DataTable`, виртуальная прокрутка) на 10 000 строк, которые плагин отдаёт страницами по 200: кадр главного потока 1–2 мс (медиана), худший за шесть прогонов 9,9 мс при загрузке 31–42; форма — те же 1,5–2 мс. **Правки форка не нужны.**
- Новые зависимости — две (`keyring-core` 1.1.0, `apple-native-keyring-store` 1.0.3, MIT OR Apache-2.0), `cargo deny` чист у всех трёх пакетов. Связка ключей владельца и его буфер обмена не тронуты: секреты проверены только на хранилище в памяти, буфер — на тестовой платформе GPUI.

## 2. Вопрос задания → ответ → чем проверено

Замеры — сборка `--release`, медиана и худший; загрузка машины (`uptime`): замеры `numbers` — 9,1–9,4 (три прогона) и 36,9–57,4 (два прогона, пока шёл `ci.sh` станции); `live` — 31,2–42,2 (шесть прогонов). Рядом работали другие станции.

| № | Вопрос | Ответ | Чем проверено |
| --- | --- | --- | --- |
| 1 | Формат `plugin.toml` | Раздел 3.1 и полные файлы в приложении А. Поля — имена полей WIT (`name-key`, `toggle-command`), вклад — `[[command]]`, `[[tool-window]]`…; `enum` и случай без данных — строка, случай с данными — таблица из одного ключа (`icon = { action = "run" }`); `value` — значение TOML своего вида. Сверх записи: `implementation = "ts"` (`rust` — ошибка до этапа 6), `main` (по умолчанию `src/main.ts`), `activation`, `[permissions]`. Неизвестный ключ — ошибка: опечатка не должна молча терять разрешение | `cargo test` в `manifest`: `pl2_the_three_examples_of_the_specification_parse` — разбор трёх папок со строками; порядок вкладов — порядок файла |
| 1 | Отображение в `manifest` | Запись та же; добавить `implementation`, `activation`, `permissions` (раздел 3.2). Строки — `strings/<язык>.toml` → `string-resource` | `pl2_the_examples_register_in_the_registry_of_the_core`: `acme.hello`, `acme.todo` регистрируются как сторонние; `acme.no-console` сейчас отвергнут (`contribution.trust`: языковой поставщик только встроенным) и принят как встроенный. Регистрация — 16–18,5 мкс |
| 1 | Структурные ошибки | Коды `manifest.syntax`, `.unknown-key`, `.missing-key`, `.wrong-type`, `.unknown-value`, `.invalid-path`, `.invalid-activation`, `.unsupported-implementation`, `.main-without-implementation`, `.activation-without-implementation`, `.missing-main`, `.too-big` (1 МиБ), `.not-utf8`, `.invalid-locale`; `permissions.invalid-path`, `.invalid-host`, `.invalid-program`. Место: `plugin.toml, line 8, column 12`; `expected` из сообщения читателя TOML, `fix` — что сделать. Ошибка реестра (`contribution.foreign-id` и др.) переводится в строку вклада (`PluginToml::line_of`) | `ag6_an_error_of_plugin_toml_has_a_code_and_a_line` — 17 случаев с проверкой кода и строки; `ag6_an_error_of_the_registry_points_at_its_line` |
| 2 | Ленивая активация | Таблица в `src/activation.rs` и раздел 3.3. До пробуждения: команда видна в Find Action (заголовок и условие — данные), сочетания и меню работают; окно — в списке окон с кнопкой; настройки — в окне настроек; темы работают без кода; элемент строки состояния пуст | `pl3_what_wakes_a_plugin_follows_from_its_contributions`; проверка события — меньше 1 мкс |
| 2 | «При старте» недоступно | Плагину, которому элемент строки состояния нужен сразу: поле `status-item.initial: option<status>` — текст, подсказка, команда до пробуждения (данные, кода нет); нажатие будит плагин. Документ, открытый при старте (восстановленная вкладка), будит слушателя после старта: после первого кадра окна, не на пути запуска. `after-start` — вопрос владельцу | Разбор `after-start` и `project-file:` в тесте выше; поведение окна — не проверено (шаг 4) |
| 3 | Каталоги | Глобальные: `<каталог настроек>/plugins/<id>/`; проектные: `<проект>/.webcyclone/plugins/<id>/`, только в доверенном проекте. Папка: `plugin.toml`, `src/`, `strings/`, `frozen/` (байткод и `frozen.toml`, PL-21), `tests/` (этап 5). Данные и выданные разрешения — не в папке. Имя папки = идентификатор (`plugin.folder-mismatch`). Один идентификатор в двух местах — берётся глобальный, проектный — в списке с `plugin.duplicate` | `pl20_sec2_pl19_the_host_takes_global_plugins_and_the_ones_of_a_trusted_project`: недоверенный проект, доверенный, `--safe-mode`, скрытые папки |
| 3 | Занятые имена | Сторонний идентификатор — не меньше двух сегментов (`автор.имя`), первый — не из `RESERVED`: `ui`, `navigation`, `editor`, `app`, `git`, `lsp`, `npm`, `project-tree`, `search`, `terminal`, `themes` (все встроенные продукта, а не только этой сборки) и `webcyclone`, `plugins`, `plugin`, `host`, `sdk`, `core`, `settings`, `system`. Встроенные — один сегмент, поэтому запись backlog «сторонний занял имя встроенного» закрывается правилом, а не порядком регистрации | Тот же тест: `git.extra`, `ui.window` — `plugin.reserved-id`, `hello` — `plugin.short-id`, `acme.git` — принят |
| 3 | Наблюдение за каталогами | Глобальный каталог — вне проекта: свой наблюдатель на процесс (как `process.downloads` в `projects.rs`), с тем же фильтром «изменился только расширенный атрибут — не сообщать» (`0066`, `seen.rs`). Без фильтра — тот же круг, что у статуса git: перечитали `plugin.toml` → агент защиты пишет атрибут → событие → перечитали | По коду `crates/core/src/watcher.rs` и тесту `ar4_a_file_of_which_only_an_extended_attribute_changed_is_not_told_about`; для каталога плагинов отдельно **не проверено** |
| 4 | Модель разрешений | `files.read`/`files.write` (`project` или путь `/…`, `~/…`), `network` (узел, `*.домен`), `processes` (программа: имя из `PATH`, путь в проекте, абсолютный), `clipboard` (`read`, `write`), `secrets`, предложено `commands` (команды других плагинов). Запись — строка `files.read:project`, отпечаток — SHA-256 отсортированных строк | `pl14_pl15_a_person_answers_once_and_for_each_extension`; отпечаток и решение — 1,2–1,3 мкс |
| 4 | Таблица «функция → разрешение» | Раздел 3.4 (все 45 функций интерфейсов мира 0.3.0 и 10 предложенных) | `pl14_every_function_of_the_world_has_a_rule` читает `crates/plugin_api/wit`: у каждой функции импортированного интерфейса есть правило, лишних правил нет |
| 4 | Где хранить выданное, чем привязать | `<каталог данных>/plugin-permissions.toml`, запись под блокировкой файла, целиком (`lock_for_writing`, `write_whole` ядра). Ключ — идентификатор и место (`global` или `project:<настоящий корень>`); хранится выданное (может быть шире запрошенного) и отпечаток отказанного запроса. Код плагина не привязывается: правка исходника черновика разрешений не меняет | `pl15_the_grants_are_kept_outside_of_the_plugin_and_no_writer_loses_one`: 6 потоков × 5 записей, 30 из 30, временных файлов не осталось. Запись — 8–12 мс (медиана), худшая 17 мс (это `fsync`); чтение 50 записей — 0,08–0,27 мс |
| 4 | Что считается расширением | Запрошено \ выдано не пусто. Сужение — не расширение. Первая установка: плагин не загружается до ответа (`0068`). Расширение: работает с запрошено ∩ выдано, вызов, которому нужно новое, — `permissions.not-granted` с подсказкой. Отказ помнится по отпечатку: тот же запрос не спрашивается снова | Тот же тест |
| 4 | Диалог | Как вопрос о доверии проекту (`crates/app/src/trust.rs`): диалог окна gpui-kit, «Don't Allow» первой и под Return, «Allow» — только щелчком или Tab+Space; кто просит (имя, идентификатор, версия, где установлен), строки с отметкой «New», опасное (интерпретатор, файлы вне проекта, секреты) — цветом предупреждения. Не всплывает при запуске сам: уведомление «плагин просит разрешений» с кнопкой и строка окна Plugins | Снимки `docs/plans/stage-4/evidence/step-1-surface-permissions-{light,dark}.png` (рендер, окно без фокуса) |
| 4 | Путь по настоящему пути | `canonicalize`; новый файл — по настоящему пути каталога; `..` — отказ; ссылка внутри проекта, ведущая наружу, — отказ; проект, открытый через ссылку на корень, — свой. Для функций «из памяти» (`documents.text`) — настоящий путь, найденный при открытии документа | `pl14_a_file_is_checked_by_its_real_path` — 12 случаев с настоящими символическими ссылками; 9,8 мкс (файл на глубине 4), 18 мкс (новый файл), 14,7 мкс (ссылка наружу) |
| 4 | Кто вызвал службу | У каждого стороннего плагина свой `Host`: обёртка каждой службы знает идентификатор плагина. Идентификатор вклада в вызове (`provider`, `item`, `window`, `notification`, `process`) должен принадлежать вызывающему (`Registry::find` → `entry.plugin`), номер (`process`, `run`, `search run`) — быть выданным ему. Ставить и встроенным: дёшево | 41 нс на проверку в реестре из 4 плагинов (`numbers`) |
| 5 | Проектный плагин и доверие, `--safe-mode` | Раздел 3.5 | Тест каталогов (недоверенный проект — `plugin.untrusted-project`, `--safe-mode` — `plugin.safe-mode`); место в коде — по чтению `application.rs`, `cli.rs` |
| 6 | Хранилище данных | WIT — раздел 3.6. Ключ до 256 Б, значение до 1 МиБ, всё — до 8 МиБ (`storage.too-big`); глобальное и на проект; файл `plugin-data/<id>/global.json` и `…/projects/<16 hex SHA-256 настоящего корня>.json` в каталоге данных; `get` — из памяти, `set` — память сразу, файл пишется целиком позже, одной задачей на много изменений; `flush` ждёт диск | `pl13_the_data_store_keeps_values_within_limits_and_writes_whole`. Запись файла целиком: 1 КиБ — 8–13 мс, 1 МиБ — 11–14 мс, 8 МиБ — 14–19 мс (медианы), худшая 24 мс; открытие 8 МиБ — 1,4–2 мс; `get` — 41 нс. Цена записи — `fsync`, поэтому записи склеиваются |
| 6 | Буфер обмена | Служба ядра без GPUI: запрос по каналу задаче главного потока, она делает один вызов `App::read_from_clipboard`/`write_to_clipboard` и отвечает; плагин ждёт у `await`. В продукте — канал в `core`, задача в `ui` (как `MainThreadCommands`). Предел текста 4 МиБ | `pl14_the_clipboard_is_a_service_of_the_core_outside_of_the_main_thread` (тестовая платформа GPUI, буфер в памяти), 5 значений SEED. Время на настоящем буфере — **не проверено** (буфер владельца не трогаю) |
| 6 | Секреты | `keyring-core` 1.1.0 + `apple-native-keyring-store` 1.0.3 (`keychain`); служба `WebCyclone plugin <id>`, учётная запись — имя секрета; шов — хранилище `keyring-core` (`mock` в тестах). `unsafe` в нашем коде нет (`unsafe_code = "deny"`), в коде `apple-native-keyring-store` — ни одного `unsafe` (`grep`) | Пакет `secrets`: 3 теста на хранилище в памяти; `cargo deny` чист. Настоящая связка ключей — **не проверено**: ни разу не вызвана |
| 6 | Подтверждение, запрос текста, список | `dialogs.confirm` — вклад и функция, ответ — команда (раздел 3.6). Рекомендую открыть сторонним и `pick-list`, и `text-prompt`: это данные, рисует ядро (AR-5), ответ — команда; но в диалоге плагина ядро пишет его имя («Asked by the plugin …»), чтобы чужой плагин не выдавал себя за IDE | Снимки `step-1-surface-confirm-{light,dark}.png` |
| 6 | Процессы и задачи сторонних | Вклад `process` открыть сторонним; `processes.start` и `terminals.run` — программа из `permissions.processes` (точное совпадение строки `program`), в недоверенном проекте программа проекта не запускается (уже есть). Окружение: `env_clear`, из приложения только `PATH`, `HOME`, `USER`, `LOGNAME`, `SHELL`, `TMPDIR`, `LANG`, `LC_ALL`, `LC_CTYPE`, `TERM`, затем изменения команды. Вывод во вкладке — `terminals.run`, захват — `processes` | `pl12_a_process_of_a_third_party_plugin_gets_a_clean_environment`: настоящий `/usr/bin/env`, `GITHUB_TOKEN`, `NPM_TOKEN`, `GIT_DIR` не дошли |
| 6 | «Плагину есть что терять» | Служба, а не обработчик: `leaving.mark(doing: option<message>)` — плагин сам держит отметку, пока ему есть что терять (терминал — пока на переднем плане программа); при закрытии проекта и выходе ядро показывает один вопрос со всеми отметками и никого не вызывает (AR-4) | Форма — по разбору; кода нет |
| 7 | Что умеют компоненты gpui-kit 0.11.0 | `DataTable`: строки — `uniform_list` (виртуальная прокрутка, высота строки одна), столбцы — `virtual_list`; сортировка по столбцу (`perform_sort` делегата, круг Default → Descending → Ascending), ширина, перетаскивание, закреплённые столбцы, выделение строки/столбца/ячейки, клавиши (стрелки, Page Up/Down, Home/End в контексте `DataTable`), меню строки, `load_more`, `visible_rows_changed`, подписи для экранного диктора (`cell_label`). Форма: `Form`/`Field` (подпись, описание, отметка «обязательно», колонки, подвал), `Input` (маска, шаблон), `NumberInput` (маска числа — буквы не принимает, кнопки ±), `Checkbox` (и третье состояние), `Switch`, `Select` (с поиском), `Radio`, `Textarea` | Чтение `third_party/gpui-component/src/table`, `form`, `checkbox.rs`, `select.rs`, `input` |
| 7 | Прототип | Окно GPUI: таблица 10 000 строк страницами по 200 (страницу считает «плагин» на потоке фона), форма из четырёх полей; кадр не ждёт плагин — пришедшей строки ещё нет, ячейка «…» | Тесты `views` (4, по 5 SEED): у вершины спрошено ≤ 2 страниц, после прыжка в середину ≤ 5 из 50; сортировка просит видимые страницы заново, порядок верный; флажок — сразу в ячейке и событием плагину; форма — команда с аргументами, проверки `required`, `min`, `max`, `integer`. Замеры — таблица ниже. Снимки в обеих темах без фокуса (`render_to_image`) |
| 7 | Текст ресурсов у узлов и строк (вопрос 31) | Общий вариант `texts.label { message(message), data(string) }` вместо `pick-label`; им становятся `tree-node.label`, `list-item.label` и ячейка таблицы | Ячейка «Severity» прототипа — ключ ресурса (`severity.error` → «Error»), «File» — данные |
| 8 | Окно Plugins | Раздел 3.8; набросок на той же таблице ядра | Снимки `step-1-surface-plugins-{light,dark}.png` |
| 9 | Итог по контракту | Раздел 3: журнал «ломает / добавлено» | — |

Замеры окна (`cargo run --release --example live -- <каталог> -NSAppSleepDisabled YES`, шесть прогонов; работа главного потока на кадр — `Window::draw` после изменения, без ожидания экрана; окно 1400×760):

| Что | Медиана p50 по прогонам | p95, худший прогон | Худший кадр |
| --- | --- | --- | --- |
| Кадр без изменений | 1,49–1,84 мс | 2,55 мс | 8,0 мс |
| Прокрутка 11 px за кадр | 1,61–2,02 мс | 2,87 мс | 9,9 мс |
| Прокрутка 3 строки за кадр | 0,92–1,16 мс | 1,55 мс | 7,4 мс |
| Прокрутка 40 строк за кадр (все строки новые, страниц ещё нет) | 0,94–1,18 мс | 1,64 мс | 7,7 мс |
| Прыжок: середина, конец, начало | 3,24–4,01 мс | 6,03 мс | 9,1 мс |
| Выделение на строку ниже | 1,48–1,89 мс | 2,56 мс | 7,6 мс |
| Щелчок по заголовку (сортировка): кадр щелчка | 1,18–1,67 мс | 2,70 мс | 2,7 мс |
| Сортировка: от щелчка до нарисованных отсортированных строк (плагин сортирует 10 000 строк и отдаёт страницу) | 7,3–9,4 мс | 14,1 мс | 14,1 мс |
| Щелчок по флажку | 1,43–1,86 мс | 2,17 мс | 5,6 мс |
| Форма: поле изменилось | 1,46–2,02 мс | 3,27 мс | 9,5 мс |
| Форма: кнопка (проверка и сбор значений) | 1,42–1,97 мс | 3,69 мс | 6,5 мс |
| Первые строки после открытия окна (включая открытие окна) | 115–196 мс (прогоны 2–6), 496 мс в первом (загрузка 41) | — | — |
| Память процесса (RSS) | 77–78 МиБ до прокрутки, 80–90 МиБ после | — | — |
| Страниц спрошено за все прокрутки (8 000 строк пройдено) | 47 из 50 | — | — |

## 3. Что нужно от контракта 0.4.0 и от хоста

Ниже WIT предлагается текстом; файлы WIT пробой не менялись. Журнал: **ломает** — меняется существующее, **добавлено** — новое.

### 3.1. `plugin.toml`

Правило отображения — в начале `prototype/stage4/surface/manifest/src/plugin_toml.rs`. Чтобы формат не разошёлся с WIT (AR-2), читатель `plugin.toml` генерирует тот же генератор (`crates/plugin_api/bindgen`) из записи `manifest` и вариантов вкладов: проба написала зеркальные записи serde руками для 13 случаев — так делать в продукте не надо. Тест «читатель совпадает с WIT» — тот же, что `ar2_the_rust_types_match_the_wit_files`. Полные файлы трёх примеров — приложение А.

### 3.2. `manifest.wit` (ломает: новые поля записи)

```wit
record manifest {
  id: string, name-key: string, version: string, api-version: string,
  contributions: list<contribution>, strings: list<string-resource>,
  /// Absent: a plugin without code, such as themes; it is never woken. A built-in plugin leaves it absent.
  implementation: option<implementation>,
  /// Events the contributions do not give, see `activation-event`.
  activation: list<activation-event>,
  /// What the plugin may do beyond its own contributions (PL-14). A person confirms it (PL-15).
  permissions: list<permission>,
}

variant implementation {
  /// TypeScript in the sandbox; the payload is the entry file in the folder of the plugin.
  ts(string),
  /// Stage 6.
  rust,
}

variant activation-event {
  /// A document of this language opens (see `documents`).
  language(string),
  /// The project has this file, looked at after the start.
  project-file(string),
  /// Once, after the first frame of the window of the project. Question to the owner.
  after-start,
}

variant permission {
  read-files(file-scope),
  write-files(file-scope),
  /// A host or `*.` and a domain.
  network(string),
  /// A program as `process-command.program` names it.
  process(string),
  read-clipboard,
  write-clipboard,
  secrets,
  /// A command of another plugin or of the core that does more than show something. Question to the owner.
  command(string),
}

variant file-scope { project, path(string) }
```

Случаи `contribution` (добавлено): `confirmation(confirmation)` (раздел 3.6). Открыть сторонним (меняет таблицу `ExtensionPoint::required_trust`, не WIT): `process`, `pick-list`, `text-prompt`; часть `language-provider` — решает станция «Языки» (пример 3 сейчас отвергнут реестром как сторонний). `status-item` получает поле `initial: option<status>` (ломает).

### 3.3. Активация (хост, шаг 4)

| Что будит | Откуда | До пробуждения |
| --- | --- | --- |
| Запуск своей команды любым путём | `command` | Видна в Find Action, работают сочетания, меню, кнопки окон; условие считает ядро |
| Показ своего окна (ядро просит содержимое) | `tool-window` | В списке окон, кнопка на краю |
| Открытие документа своего языка; открытый при старте — после первого кадра | `document-listener`, `language-provider`, `activation = ["language:…"]` | — |
| Первый поиск своего вида | `search-source` | Вкладка Search Everywhere спрашивает его тогда |
| Файл в проекте | `activation = ["project-file:…"]` | Проверка — после старта, на фоне |
| Не будит | `setting` (плагин читает значение, когда проснётся), `project-listener` (события — только бодрствующему), `notification`, `key-binding`, `menu-item`, `theme` | Темы и сочетания работают без кода |

События, пришедшие спящему плагину до пробуждения (изменения файлов, настройки), не копятся: проснувшийся плагин берёт состояние из служб. Плагин без `implementation` не будится никогда.

### 3.4. Разрешения на каждую функцию мира

Проверка — в обёртке хоста, до службы (`0008`). «Свой» — идентификатор вклада или номер в вызове принадлежит вызывающему, иначе `permissions.foreign-contribution`.

| Функция | Нужно |
| --- | --- |
| `commands.execute` | Свои команды и команды ядра, которые только показывают (`editor.open-file`, `ui.select-theme`, `app.trust-project` — спрашивает человека) — ничего; остальные чужие (`git.push`, `npm.run-script`) — `commands` (предложение, иначе сторонний плагин делает руками встроенного то, на что у него нет разрешения) |
| `settings.get` | Свои и ядра — ничего; чужого плагина — отказ `permissions.foreign-setting` |
| `tool-windows.refresh`, `show`, `toggle`, `select` | Своё окно |
| `project.root`, `project.is-trusted`, `background.sleep` | Ничего |
| `project.read-directory`, `documents.open-documents`, `active`, `text`, `read` | `files.read` (или `files.write`) на настоящий путь; список открытых и событие слушателя документов — только о файлах, которые плагину можно читать |
| `documents.apply`, `documents.save`; правки из `code-actions`/`resolve-code-action` стороннего поставщика | `files.write` на каждый файл |
| `diagnostics.publish`, `search.add`, `status-bar.update`, `notifications.show`, `hide`, `pick-lists.show`, `dialogs.ask-text` | Свой вклад или номер |
| `processes.start`, `terminals.run` | `processes` с этой программой; программа проекта — только в доверенном проекте (уже есть) |
| `processes.write`, `close-input`, `read`, `kill`, `finish-before-leaving`, `resize`, `foreground`; `terminals.wait`, `stop` | Свой номер |
| `downloads.fetch` | `network` с узлом адреса вклада; `downloads.find` — свой вклад |
| `system.open-url` | `network` с узлом ссылки (ссылка с данными в адресе — утечка через браузер); `mailto:` — не сторонним |
| `background.start`, `background.finish-before-leaving`, `native-views.*`, `vcs.*`, `terminals.ended` | Остаются только встроенным |
| Новое: `storage.*`, `dialogs.confirm`, `leaving.mark` | Свои |
| Новое: `clipboard.read-text` / `write-text` | `clipboard` `read` / `write` |
| Новое: `secrets.*` | `secrets` |

### 3.5. Доверие проекту (SEC-2) и `--safe-mode` (PL-19)

- `crates/app/src/cli.rs`: флаг `--safe-mode` → `Options.safe_mode` → поле `Startup` (`third_party: bool`), как `watch_the_disk`.
- `crates/app/src/application.rs`, `open_now`: после регистрации встроенных (`register_plugins`, `register_plugins_with_views`) — поиск плагинов задачей на `runtime` (диск не в главном потоке, AR-4), регистрация найденных как `TrustLevel::ThirdParty`. Проектные — по подписке на `ProjectTrust` (как `Trust::remember`): пока проект не доверен, они только в списке окна Plugins («Waits for the trust of the project»), их `plugin.toml` читается, код не грузится; доверие снято — проектные снимаются.
- В безопасном режиме сторонние не ищутся; окно Plugins и уведомление в окне говорят «Safe mode: third-party plugins are off».
- Реестр — на проект (`Registry::new()` в `open_now`), поэтому глобальный плагин регистрируется в каждом окне проекта: экземпляр WASM на плагин на окно. Это вопрос к хосту (шаг 3) и к памяти (станция «Движок»).

### 3.6. Новые службы (добавлено)

```wit
/// The data store of a plugin (PL-13): its own keys, one store everywhere and one for each project.
interface storage {
  use errors.{api-error};
  enum scope { global, project }
  /// From memory.
  get: func(scope: scope, key: string) -> result<option<string>, api-error>;
  /// Keys that start with `prefix`, in order. From memory.
  keys: func(scope: scope, prefix: string) -> result<list<string>, api-error>;
  /// Changes memory at once; the file is written later, together with other changes. A key of up to 256
  /// bytes, a value of up to 1 MiB, a store of up to 8 MiB (`storage.too-big`). Absent removes the key.
  set: func(scope: scope, key: string, value: option<string>) -> result<_, api-error>;
  /// Ends when what was set is on the disk.
  flush: async func(scope: scope) -> result<_, api-error>;
}

/// Text on the clipboard of the system (PL-14: `clipboard`).
interface clipboard {
  use errors.{api-error};
  read-text: async func() -> result<option<string>, api-error>;
  /// Up to 4 MiB.
  write-text: async func(text: string) -> result<_, api-error>;
}

/// The plugin's own secrets in the keychain of the system (PL-14: `secrets`); never in recordings (AG-10).
interface secrets {
  use errors.{api-error};
  get: async func(name: string) -> result<option<string>, api-error>;
  /// Up to 16 KiB; a name of up to 128 bytes without control characters.
  set: async func(name: string, value: string) -> result<_, api-error>;
  delete: async func(name: string) -> result<_, api-error>;
}

/// Something of the plugin would be lost if the project closed or the application quit now (question 51).
interface leaving {
  use texts.{message};
  /// `some` while it is so, `none` when it is over. The core asks the user before it closes the project or
  /// quits, with every mark in one question, and calls no plugin then (AR-4).
  mark: func(doing: option<message>);
}
```

В `dialogs` (добавлено):

```wit
record confirmation {
  id: string,
  title-key: string,
  text-key: string,
  /// The button that does it, drawn as dangerous; Cancel is the one Return presses.
  confirm-key: string,
  /// A command of the plugin: run with `arguments` of `confirm` when the user confirms. Escape runs nothing.
  command: string,
}
/// Shows the question with `texts` in place of `%{name}` and returns at once.
confirm: func(confirmation: string, texts: list<message-argument>, arguments: list<argument>) -> result<_, api-error>;
```

Хранилище в ядре: `Store` пробы на `write_whole` и `lock_for_writing` ядра, одна задача записи на хранилище, склейка изменений (запись стоит 8–19 мс из-за `fsync`), запись при снятии плагина и при выходе. Тем же хранилищем закрывается запись backlog о режиме диффа (вопрос 25): встроенным плагинам оно нужно тоже.

### 3.7. Таблица, форма, флажки в окне инструмента (PL-9)

```wit
variant content-kind { tree, %list, text, native(native-content),
  /// `tool-window-handler.table-rows`
  table(table-content),
  /// `tool-window-handler.form`
  form }                                                    // ломает: новые случаи

record table-content { columns: list<table-column> }
record table-column { id: string, title-key: string, kind: column-kind, width: option<u32>, sortable: bool }
enum column-kind { text, number, check }
record table-sort { column: u32, descending: bool }
record table-page { total: u32, offset: u32, rows: list<table-row> }
record table-row { id: string, cells: list<table-cell> }
variant table-cell { label(label), number(f64), check(bool) }

record form-content { fields: list<form-field>, submit: form-submit }
record form-submit { title-key: string,
  /// A command of the plugin with a parameter for each field, named by its id.
  command: string }
record form-field { id: string, label-key: string, description-key: option<string>, required: bool,
  kind: field-kind, error: option<label> }
variant field-kind { text(text-field), number(number-field), check(bool), choice(choice-field) }
record text-field { value: string, placeholder-key: option<string> }
record number-field { value: option<f64>, min: option<f64>, max: option<f64>, integer: bool }
record choice-field { value: option<string>, choices: list<field-choice> }
record field-choice { value: string, label: label }

// tool-window-handler, добавлено:
table-rows: async func(window: string, sort: option<table-sort>, offset: u32, count: u32) -> result<table-page, api-error>;
form: async func(window: string) -> result<form-content, api-error>;

// tool-window-event, добавлено:
checked(checked-element)   // record checked-element { element: string, column: option<string>, checked: bool }

// texts, ломает: `pick-lists.pick-label` становится общим `texts.label`
variant label { message(message), data(string) }
// tree-node.label, list-item.label: string → label (вопрос 31); tree-node: + check: option<bool>
```

Строки — порциями: ядро просит страницы (200 строк) вокруг видимых, сортирует плагин (`sort` в запросе), ответы старого порядка ядро отбрасывает; `refresh(window, none)` — ядро спрашивает видимые страницы заново. Форма: ядро проверяет «обязательно», число, предел и целое; плагин не вызывается, пока человек печатает; кнопка — `commands.execute` команды формы с аргументами (её параметры проверяет ядро, как у любой команды); ошибку плагин возвращает полем `error` и `refresh`.

Замечания для шага 7 (на чтении кода и снимках):

- Темы продукта (`crates/ui/src/themes/apply.rs`) задают `table`, `table_row_border`, `table_hover`, `table_active*`, но не `table_head`, `table_head_foreground`, `table_even`, `table_foot`: в продукте они остались бы цветами gpui-kit. Нужно сопоставление с ролями.
- Ячейка, которая рисует свою строку flex, не выравнивается столбцом: число вправо — `justify_end` в ячейке (поправлено в пробе).
- Значок сортировки занимает место заголовка узкого столбца («Time, ms ‹Memory» на снимке Plugins): ширина числовых столбцов — с запасом или по содержимому (`fit_column`).
- Круг сортировки gpui-kit начинается с «по убыванию»; если нужен «по возрастанию» первым — делегат меняет смысл, правка форка не нужна.
- `DataTable` ставит свои привязки клавиш в `init` gpui-kit (контекст `DataTable`) — сверить с раскладкой продукта.
- Диалоги gpui-kit появляются с анимацией: снимок — после ~1 с кадров.

### 3.8. Окно Plugins (PL-18)

Есть: `PluginInfo` (идентификатор, ключ имени, версия, версия API, доверие) и `PluginStats` (вызовы, ошибки, суммарное время, последняя ошибка). Не хватает: памяти экземпляра (даёт ограничитель хранилища wasmtime — станция «Движок»), состояния (`inactive`, `active`, `draft`/`frozen`, `disabled`, `crashed` с причиной, `waiting-permissions`, `untrusted-project`, `safe-mode`), места и папки, выданных и запрошенных разрешений, числа и времени пробуждений, места последней ошибки в исходнике. Это поля новой записи учёта хоста; через API управления их отдаёт этап 5.

Окно — встроенный плагин `plugins` на таблице ядра (снимок): столбцы Plugin, Version, Where, State, Calls, Errors, Time, Memory, Permissions. Команды (с параметром `element` — выделенная строка; без него — список выбора плагинов): `plugins.toggle`, `plugins.reload`, `plugins.freeze`, `plugins.unfreeze`, `plugins.disable`, `plugins.enable`, `plugins.permissions` (диалог разрешений для строки, в том числе «спросить снова» после отказа), `plugins.forget-data`. Каждое действие — в сценарном тесте (`scenario.rs`).

### 3.9. Хост (шаги 3–6)

- `plugin_host`: свой `Host` на плагин с обёрткой каждой службы (кто вызвал, разрешение, свой вклад или номер); то же для встроенных (41 нс на проверку).
- Регистрация сторонних — только с правилом идентификатора (`check_id` пробы) в `registry::check` при `TrustLevel::ThirdParty`.
- Каталог данных на macOS — после ответа владельца (вопрос 1).

## 4. Правки форка

**Не нужны.** Таблица, форма, флажки, выбор, диалоги и буфер обмена сделаны на gpui-kit 0.11.0 и GPUI без изменений `third_party`.

## 5. Новые зависимости и `cargo deny`

| Крейт | Версия | Лицензия | Приводит пакетов, которых нет в дереве продукта | Где |
| --- | --- | --- | --- | --- |
| `keyring-core` | 1.1.0 | MIT OR Apache-2.0 | 0 (зависит только от `log`, есть) | секреты |
| `apple-native-keyring-store` (признак `keychain`) | 1.0.3 | MIT OR Apache-2.0 | 0 (`security-framework` 3.7.0, `security-framework-sys` 2.17.0, `core-foundation` 0.10.1 — уже в дереве через `rustls-native-certs`) | секреты, только macOS |

Остальное, что берут пакеты пробы (`serde`, `serde_json`, `sha2` 0.11, `toml` 1, `image` 0.25, `tempfile`), уже в `Cargo.lock` корня; сверено сравнением файлов блокировки: у `manifest` и `views` нет ни одного пакета вне `Cargo.lock` корня, у `secrets` — два названных. `serde_json` в продукте сейчас только в тестах; хранилищу данных он нужен в ядре (в дереве GPUI он уже обычная зависимость).

`cargo deny --manifest-path Cargo.toml --config <корень>/deny.toml check` из каждого пакета: `advisories ok, bans ok, licenses ok, sources ok` у `manifest`, `secrets`, `views`. Исключений не добавлялось. Хранилища Linux и Windows (`zbus-secret-service-keyring-store`, `windows-native-keyring-store`) не собирались — **не проверено**.

## 6. Риски и что не проверено

- **Каталог данных на macOS = каталог настроек.** Там уже лежат `downloads` и `trusted-projects.toml`; туда же лягут выданные разрешения и данные плагинов. На этапе 5 каталог настроек — git-репозиторий, который меняет агент (AG-4): откат коммита агента не должен трогать разрешения, агент не должен их выдавать (AG-5). Вопрос 1.
- **Агент как тот же пользователь системы** может записать файл разрешений напрямую. API управления этого не даёт; от прямой записи защитила бы только подпись файла ключом из связки ключей — а это запрос связки при каждой пересборке неподписанного приложения (по памяти, не проверено). Вопрос 2.
- **Шестой вид разрешения** («команды других плагинов») — сверх перечня PL-14. Без него сторонний плагин запускает `git.push` или `npm.run-script` руками встроенного. Вопрос 3.
- **Глобальный плагин в каждом окне проекта** — экземпляр на окно (реестр на проект).
- **Настоящая связка ключей**: не вызвана ни разу. Что спросит система (окно «разрешить доступ»), как ведёт себя ACL для пересобранного неподписанного приложения, сколько ждёт вызов — не проверено; предел вызова секретов, видимо, нужен свой, длиннее 5 с команды.
- **Настоящий буфер обмена**: не тронут; время вызова NSPasteboard из главного потока — не проверено.
- **Наблюдатель каталога плагинов** с фильтром расширенных атрибутов — по коду `0066`, отдельно не проверено.
- Читатель `plugin.toml` пробы написан руками для 13 случаев; темы и некоторые значки (`symbol`) не поддержаны — в продукте его делает генератор.
- `decide` пробы считает расширением и то, что покрыто правилом «запись покрывает чтение» (`files.read:project` при выданном `files.write:project`) — в продукте сравнивать с этим правилом.
- Замеры окна — в окне без фокуса и под загрузкой 31–42; рендер для снимков — gpui-kit (темы gpui-kit, не темы продукта).

## 7. Вопросы владельцу

| № | Вопрос | Рекомендация |
| --- | --- | --- |
| 1 | Где на macOS хранить то, что приложение держит для себя (разрешения плагинов, их данные, загрузки, доверенные проекты): каталог данных сейчас совпадает с каталогом настроек, который на этапе 5 станет репозиторием агента | Отдельный каталог данных и на macOS: `~/Library/Application Support/webcyclone-data`, с переносом `trusted-projects.toml` при первом запуске (загрузки скачаются заново). Иначе — репозиторий этапа 5 со списком «только эти файлы» в `.gitignore`, и `git clean` агента сотрёт разрешения и данные |
| 2 | Защищать ли файл разрешений от прямой записи агентом (тот же пользователь системы) | Нет на этапе 4: AG-5 держит API управления; подпись ключом из связки — вопрос этапа 5 вместе с подписью приложения |
| 3 | Добавить шестой вид разрешения — «команды других плагинов» (`commands = ["git.fetch"]`) | Да; без него сторонний плагин действует руками встроенного. Команды ядра, которые только показывают, — без разрешения |
| 4 | Событие активации `after-start` (один раз после первого кадра окна) — допустимо при PL-3? | Нет; вместо него — `status-item.initial` (текст до пробуждения) и `project-file:` |
| 5 | Один идентификатор в глобальном каталоге и в проекте | Берётся глобальный, проектный — в окне Plugins с ошибкой: проект не подменяет установленный пользователем плагин |
| 6 | Плагин расширил разрешения (правка `plugin.toml`) — останавливать до ответа? | Нет: работает с прежними, вызов с новым — ошибка `permissions.not-granted`, вопрос — уведомлением. Первая установка — не грузится до ответа (`0068`) |
| 7 | Открыть сторонним `pick-list`, `text-prompt` и новый `confirmation` | Да, с именем плагина в диалоге |

## 8. Как проверено и что осталось

| Команда (из каталога пакета `prototype/stage4/surface/<пакет>`) | Результат |
| --- | --- |
| `manifest`: `cargo test` | 12 тестов прошли |
| `manifest`: `cargo run --release --example numbers` (5 прогонов) | Числа выше |
| `secrets`: `cargo test` | 3 теста прошли |
| `views`: `SEED=<1, 7, 42, 1234, 99999> cargo test --test views` | 4 теста прошли при каждом SEED |
| `views`: `cargo run --release --example live -- <каталог> -NSAppSleepDisabled YES` (6 прогонов) | Числа выше; процесс завершался сам, код 0, приложение на переднем плане до и после — то же (окно фокус не брало) |
| `cargo deny … check` в каждом пакете | `advisories ok, bans ok, licenses ok, sources ok` |
| `sh scripts/ci.sh` из корня | См. раздел 9 |

Каталоги `target` пакетов пробы перед отчётом удалены: `manifest` — 570 МБ, `secrets` — 19 МБ, `views` — 5,0 ГБ (по `du -sh` перед удалением). В `target` корня ничего не удалялось. Своих процессов после прогонов нет (`ps`).

## 9. CI

`sh scripts/ci.sh` из корня (рабочее пространство пробой не менялось):

| Прогон | Загрузка (`uptime`) | Итог |
| --- | --- | --- |
| 1 | 26,8 в начале, 120,0 в конце | 688 из 2091 до остановки: 681 прошли, 7 упали — `webcyclone-app::lsp acceptance::*` (`ed6_the_real_server_formats_the_document`, `ed6_prettier_of_the_project_formats`, `nav3_find_usages_without_the_declaration_keeps_every_usage_with_the_real_server`, `nav3_from_a_usage_to_the_interface_its_implementations_and_back_with_the_real_server`, `nav5_nav3_nav4_the_real_server_diagnoses_navigates_fixes_and_renames`, `nav6_nav3_nav4_the_acceptance_scenario_of_the_stage`, `nav6_nav3_the_symbols_of_a_monorepo_before_a_file_is_open`), каждый — «neither a result nor an error» через 20 с: первая загрузка TypeScript в свежий `target/tmp/lsp-downloads` этого worktree. Та же картина уже встречалась у станции «Коммит» этапа 3 |
| 2 | 92,4 в начале, 33,8 в конце | `2091 tests run: 2091 passed, 10 skipped`, `ci.sh: all steps passed` |

## Приложение А. `plugin.toml` трёх примеров

Файлы — `prototype/stage4/surface/manifest/plugins/{hello,todo,no-console}/` вместе с `strings/` и `src/`.

Пример 1, команда (`hello/plugin.toml`):

```toml
id = "acme.hello"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "acme.hello.greet"
title-key = "commands.greet"

[[key-binding]]
command = "acme.hello.greet"
keys = "ctrl-alt-h"

[[notification]]
id = "acme.hello.greeting"
severity = "information"
text-key = "notifications.greeting"
```

Пример 2, окно инструмента со списком (`todo/plugin.toml`):

```toml
id = "acme.todo"
name-key = "name"
version = "0.2.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
files = { read = ["project"] }

[[command]]
id = "acme.todo.toggle"
title-key = "commands.toggle"

[[command]]
id = "acme.todo.refresh"
title-key = "commands.refresh"

[[tool-window]]
id = "acme.todo.list"
title-key = "windows.list"
location = "bottom"
icon = { action = "find" }
toggle-command = "acme.todo.toggle"
content = "list"
open-at-start = false
actions = [{ command = "acme.todo.refresh", icon = { action = "refresh" } }]

[[project-listener]]
file-changes = true

[[setting]]
key = "acme.todo.pattern"
kind = "text"
default = "TODO|FIXME"
description-key = "settings.pattern"
```

Пример 3, диагностика с быстрым исправлением (`no-console/plugin.toml`; случай вклада для диагностики стороннего плагина решает станция «Языки», здесь — языковой поставщик 0.3 с одной возможностью):

```toml
id = "acme.no-console"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
files = { read = ["project"], write = ["project"] }

[[document-listener]]
languages = ["typescript", "typescriptreact", "javascript", "javascriptreact"]

[[language-provider]]
id = "acme.no-console.checks"
languages = ["typescript", "typescriptreact", "javascript", "javascriptreact"]
features = ["code-actions"]

[[setting]]
key = "acme.no-console.severity"
kind = "text"
default = "warning"
description-key = "settings.severity"
choices = [
  { value = "warning", title-key = "settings.warning" },
  { value = "error", title-key = "settings.error" },
]
```

Строки — `strings/en.toml` (обязателен) и, у третьего, `strings/ru.toml`; ключи — пути таблиц TOML (`commands.greet`), как в `manifest.string-resource`.
