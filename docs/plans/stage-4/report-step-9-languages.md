# Этап 4, шаг 9, часть первая: языки плагинов

Дата: 2026-12-05. Ветка `s4-languages` (станция «Языки плагинов»), начата на `88623c1`. Решение — `docs/decisions/0077-plugin-languages.md`. Требования: PL-6, PL-11, AR-1, AR-3, AR-4, SEC-2, SEC-3, REL-1, QA-4.

## 1. Правки контракта, ядра и общих файлов

- **Контракт (WIT) не менялся**: вкладов `language`, `language-server` и службы `documents.language-of` из 0.4.0 хватило. `update-plugin-api.sh` и `build-plugin-engine.sh` не нужны.
- **Ядро** (`crates/core`): `check_grammar_files` в `languages.rs` (+ экспорт в `lib.rs`) — файлы грамматики есть в папке плагина; `testing/documents.rs` — тестовые документы дают язык реестра (языки плагинов).
- **Редактор** (`crates/editor`): новый `plugin_languages.rs` (язык документа, конфигурация gpui-kit, подсветчик без цветов — чтобы рисовались линии диагностики); язык документа — `DocumentLanguage` вместо `&'static str` (`document.rs`, `tabs.rs`, `tab.rs`, `lines.rs`, `language/assist.rs`, `language/marks.rs`); `PLUGIN_LANGUAGE_PREFIX` в `lib.rs`.
- **Общие файлы**: `crates/app/src/application.rs` — пять строк подключения `language_servers::follow` перед регистрацией встроенных плагинов; `crates/app/src/lib.rs` — одна строка (`pub mod language_servers`); `docs/backlog.md` — три строки в конце. `Cargo.toml`, `Cargo.lock`, `deny.toml`, `ci.sh`, `architecture.rs` не менялись.
- **Слияние `main`** (влита `s4-services`): один конфликт — строка экспортов `crates/core/src/lib.rs` (`check_grammar_files` и `leaving` рядом). После слияния клиент получает свои службы через `Registry::host_of`, а сервер стороннего плагина — чистое окружение `core::clean_environment` (тест и мутация — разделы 3 и 4).
- **Встроенные плагины**: `lsp` обобщён (`described.rs`, `locales/server.toml`, правки модулей); `git` — язык файла службой (`diff/sides.rs`, `diff/mod.rs`).
- Справочник `crates/plugin_api/GUIDE.md`: раздел «Языки и языковые серверы» и две строки таблицы «кто делает» — что готово.

## 2. Что сделано

1. **Язык плагина в редакторе.** Язык документа — из реестра; у языка плагина своё имя в gpui-kit (`plugin-<id>`, без грамматики), скобки и пары автозакрытия вклада (`set_language_config`), комментарии вклада для Comment with Line/Block Comment. Документ, открытый до регистрации плагина, получает язык при регистрации и теряет при снятии: новая версия, слушатели слышат `closed` в прежнем языке и `opened` в новом. `git` и `lsp` берут язык службой `documents.language-of`, копии таблицы убраны.
2. **Сервер по вкладу.** На каждый вклад `language-server` приложение регистрирует клиента — встроенный плагин `lsp-<id>` (`webcyclone_builtin_lsp::described`): программа (система, папка плагина, проект — только доверенный, загрузка с адресом и sha512 через `downloads`, `runner`), аргументы, `initializationOptions`, настройки, ответ `workspace/configuration`, диагностика сервера сама (`publishDiagnostics`) и по запросу при `diagnosticProvider`, вопросы только по объявленным возможностям, сниппеты текстом; идентификаторы, строка состояния, команды и тексты — свои, с именем сервера. TypeScript — тот же код, поведение прежнее.
3. **Жизнь сервера.** Запуск при первом документе его языков (и при появлении клиента, если такой документ уже открыт); перезапуск с растущей паузой, после пяти падений подряд — стоп до команды; программа, которую нельзя запустить, — сразу уведомление; снятие плагина — клиент и процесс уходят; закрытие проекта — процесс кончается; недоверенный проект — программа проекта не запускается, при доверии — запускается; молчащий сервер ввод не держит. Точка проверки разрешений шага 5 — `app::language_servers::clients::permitted` (раздел 4 `0077`).
4. **Тесты** — раздел 3.
5. **Место для грамматики.** `grammar` проверяется по форме реестром и по файлам — `core::check_grammar_files`; что нужно второй части — `0077`, раздел 5.
6. **Запись решения** `0077`.

## 3. Чем проверено

Новые тесты — 25, все проходят. Команды: `cargo nextest run -p webcyclone-editor --test documents languages`, `cargo test -p webcyclone-editor --lib plugin_languages`, `cargo test -p webcyclone-core --lib pl11_the_files_of_a_grammar`, `cargo nextest run -p webcyclone-app --test builtin git3_pl11`, `cargo test -p webcyclone-builtin-lsp`, `cargo nextest run -p webcyclone-app --test lsp described plugin_language json_server`.

| Требование или пункт | Чем проверено | Результат |
| --- | --- | --- |
| п. 1, PL-11: язык плагина по расширению и имени файла, комментарии, скобки и пары | `editor plugin_languages::tests::pl11_a_document_is_in_the_language_of_a_plugin`, `…pl11_the_brackets_and_the_pairs_are_the_ones_of_the_contribution`; `documents languages::pl11_ed2_comments_and_pairs_are_the_ones_of_the_language_of_the_plugin` (Comment Line, Block Comment, `[` закрывается, `(` нет, без плагина — простой текст; у редактора подсветчик `plugin-toml` без цветов и свёрток) | Проходят |
| п. 1: документ, открытый до плагина, получает язык и теряет его; слушатели языка плагина слышат | `documents languages::pl11_an_open_document_takes_the_language_of_a_plugin_that_comes_and_loses_it_when_it_goes` (новая версия, `closed`+`opened`, документы ядра, правки слышны, несохранённое остаётся), `…pl11_a_file_opened_later_is_in_the_language_of_the_plugin` (и плагин только с языком) | Проходят |
| п. 1, AR-3: язык файла службой у встроенных | `builtin git::diff::git3_pl11_a_side_is_in_the_language_that_the_core_gives` (неоткрытый, открытый, в индексе); `lsp navigation.rs` — 134 теста `lsp` этапа 2 | Проходят |
| п. 2, PL-11: клиент на вклад, программа, аргументы, чистое окружение процесса стороннего плагина (PL-12, PL-14), `initializationOptions`, настройки, `workspace/configuration`, `publishDiagnostics`, строка состояния | `lsp described::pl11_a_server_of_a_plugin_starts_with_its_first_document_and_says_its_diagnostics`; разделы настроек — `lsp described::tests::pl11_a_section_of_the_settings_is_found_by_its_key_or_its_path` | Проходят |
| п. 2: диагностика по запросу у `diagnosticProvider` | `described::pl11_a_server_that_can_be_asked_for_diagnostics_is_asked` | Проходит |
| п. 2: автодополнение, сниппеты текстом, только объявленное, форматирование | `described::pl11_completion_with_snippets_as_text_and_only_what_the_server_can`, `features::tests::pl11_a_snippet_is_its_text_without_tab_stops` | Проходят |
| п. 2: тексты и идентификаторы на экземпляр, два сервера | `described::pl11_two_servers_of_two_languages_in_one_project` (документы только своего языка, свои строки состояния, «Restart Language Server: Taplo») | Проходит |
| п. 2, SEC-3: закреплённая загрузка, `runner` | `described::sec3_a_server_from_a_pinned_download_is_fetched_when_the_user_says_so` (без загрузки — уведомление с узлом и кнопкой; после Download — `node <файл> --stdio`) | Проходит |
| п. 2: программа папки плагина | `described::pl11_a_program_of_the_folder_of_the_plugin` | Проходит |
| п. 2: JSON описания | `described::pl11_a_document_open_before_the_plugin_starts_the_server_and_bad_json_is_told`, `described::tests::pl11_the_client_has_an_id_of_its_own_and_takes_json_objects_only` | Проходят |
| п. 3: запуск при первом документе, не при регистрации; документ открыт раньше клиента | `described::pl11_a_server_of_a_plugin_starts_…` (до `Cargo.toml` процессов нет), `described::pl11_a_document_open_before_the_plugin_starts_…` | Проходят |
| п. 3, REL-1: перезапуск с пределом; программа, которой нет | `described::rel1_a_server_of_a_plugin_that_fails_is_started_again_until_it_fails_too_often` | Проходит |
| п. 3: снятие плагина, закрытие проекта | `described::pl11_the_server_goes_with_its_plugin`; настоящий процесс — `plugin_language::pl11_rel1_closing_the_project_ends_the_server_of_a_plugin` (дочерних процессов теста не остаётся) | Проходят |
| п. 3, SEC-2: недоверенный проект | `described::sec2_a_server_of_the_project_starts_only_in_a_trusted_project` (уведомление, после доверия — запуск) | Проходит |
| п. 3, AR-4: молчащий сервер не держит ввод | `described::ar4_a_server_of_a_plugin_that_does_not_answer_holds_no_typing` (20 правок ушли серверу сразу, ошибок у клиента нет, «not responding», вопрос снят ядром `call.timeout`) | Проходит |
| п. 3: точка разрешений шага 5 | `described::pl14_the_place_of_the_permission_of_the_program_refuses_before_the_start` | Проходит |
| п. 4, AR-1: всё вместе в приложении с настоящим процессом | `plugin_language::pl11_ar1_the_application_runs_the_server_of_a_language_of_a_plugin` (сервер — сценарий `sh`) | Проходит |
| п. 4: настоящий сервер JSON | `json_server::pl11_the_real_json_server_described_by_a_plugin_gives_diagnostics_and_completion` — раздел 5 | Проходит (сервер скачан в `target/tmp/json-server`) |
| п. 5: файлы грамматики в папке плагина | `core languages::tests::pl11_the_files_of_a_grammar_are_in_the_folder_of_the_plugin` (нет файла, каталог, ссылка наружу) | Проходит |
| TypeScript как был | 134 теста `webcyclone-app::lsp` этапа 2 без правок; замер `0034` не трогался | Проходят |
| Снимки в обеих темах без фокуса | Раздел 6 | Получены |
| Весь CI | `sh scripts/ci.sh` до и после слияния `main` — раздел 9 | «all steps passed» оба раза |

## 4. Мутации: что говорят новые тесты без правки

Скрипт мутаций (вне репозитория): правка — прогон названных тестов — восстановление из копии. Все пойманы; две пропущенные в первом проходе пойманы после усиления тестов (отмечено).

| Мутация | Какой тест падает и что говорит |
| --- | --- |
| `EditorTabs::follow_languages` не говорит слушателям | `languages::pl11_an_open_document…`: «as after a rename», left `[]` |
| Фильтр точки `languages` перевёрнут | Сначала пропущена (другие вклады того же плагина тоже вызывали пересмотр); после добавления плагина только с языком — `pl11_a_file_opened_later…` |
| Без новой версии при смене языка | Сначала пропущена (версию брал до набора); после правки — `pl11_an_open_document…`: «another version» |
| Скобки и пары вклада не передаются gpui-kit | `pl11_the_brackets_and_the_pairs…`: left `["(", "[", "{"]` |
| Строчный комментарий вклада потерян | `pl11_ed2_comments…`: `#[ [package] ]#` вместо `# [package]` |
| Нет своей фабрики подсветки (при открытии / при смене языка) | `pl11_ed2_comments…`: left `None`; `pl11_an_open_document…`: «the diagnostics are drawn over it» |
| Ссылка наружу папки принимается | `pl11_the_files_of_a_grammar…`: `folds.scm` |
| `git` без службы языка | `git3_pl11…`: «staged», `plaintext` вместо `toml` |
| Задача `look` ничего не смотрит | `described::pl11_a_document_open_before…` |
| `publishDiagnostics` описанного не слушается | `described::pl11_a_server_of_a_plugin_starts…` |
| Возможности сервера не сверяются | `described::pl11_completion…`: hover спрошен |
| Нет `initializationOptions` | `described::pl11_a_server_of_a_plugin_starts…` |
| Раздел настроек с точкой в ключе | `described::tests::pl11_a_section…`: «a key with a dot» |
| Доверие проекта не проверяется | `described::sec2…` |
| Программа, которой нет, перезапускается по кругу | `described::rel1…` |
| Точка разрешений не спрашивается | `described::pl14…` |
| Сниппеты не превращаются в текст | `described::pl11_completion…`: `version = "${1:0.1.0}"$0` |
| Описанный сервер спрашивается о диагностике всегда | `described::pl11_a_server_of_a_plugin_starts…`: «it does not say it can be asked» |
| Клиент не снимается со своим вкладом | `described::pl11_the_server_goes_with_its_plugin` |
| Тестовые документы — встроенный язык | `described::pl11_a_server_of_a_plugin_starts…` (`languageId`) |
| Папка плагина не прибавляется к программе | `described::pl11_a_program_of_the_folder…` |
| `runner` без файла загрузки | `described::sec3…`: left `["--stdio"]` |

| Описанный сервер не спрашивается о диагностике и при `diagnosticProvider` | `described::pl11_a_server_that_can_be_asked…`: «the client did not send textDocument/diagnostic» |
| «Not responding» через 30 тиков вместо 3 | `described::ar4…`: left «Taplo 0.10.0» |
| Клиент берёт документы всех языков | `described::pl11_two_servers…`: left `["toml", "yaml"]` |
| Приложение не завершает процессы закрытого проекта | `plugin_language::pl11_rel1_closing…`: «the server ends with the project: not in 30 s» |
| Сниппет настоящего сервера JSON не превращается в текст | `json_server::…`: left `"license": $1,` |
| Идентификатор клиента с точками | `described::tests::pl11_the_client_has_an_id…`: left `lsp-acme.toml.taplo` |
| Сервер стороннего плагина с окружением приложения | `described::pl11_a_server_of_a_plugin_starts…`: «… is removed» |

Итого 30 мутаций, все пойманы. Процессов `sh`/`cat` после прогонов с мутациями не осталось (`ps`).

## 5. Настоящий сервер JSON

Тест `lsp json_server::pl11_the_real_json_server_described_by_a_plugin_gives_diagnostics_and_completion`: сторонний плагин `acme.json` описывает `node <vscode-json-languageserver> --stdio` для `json` и `jsonc` со схемой в настройках; клиент делает приложение (`language_servers::follow`), службы ядра настоящие (процессы, проект на диске), документы в памяти. Сервер не скачивается тестом и не нужен `ci.sh`: без него тест пишет `SKIPPED` и проходит. Команда загрузки (22 тарбола прямо с registry.npmjs.org, sha512 каждого сверяется с `json-server.lock` пробы, итого 594 522 байта, все MIT):

```sh
mkdir -p target/tmp/json-server
python3 -I prototype/stage4/languages/lsp-described/fetch-json-server.py target/tmp/json-server
```

Другой каталог — переменная `JSON_SERVER`. Получено (машина под нагрузкой 25–35, рядом станции): диагностика «Incorrect type. Expected "string"» (схема) и ошибка разбора строки 4 — через 437 мс после открытия документа (запуск node и сервера включён); автодополнение `license` из схемы, сниппет `"license": $1,` вставляется как `"license": ,` — медиана 1,2 мс, худший 6,2 мс из 5; при снятии плагина клиент уходит.

## 6. Снимки

`crates/app/examples/plugin_languages` — приложение собирается `webcyclone_app::start` и не берёт фокус; сторонний плагин TOML без кода, его сервер — сценарий `sh` (здоровается и через секунду говорит, что у `version =` нет значения); Comment with Line Comment комментирует `edition`; кадры рисуются явно, снимок — `render_to_image`:

```sh
cargo build -p webcyclone-app --example plugin_languages
target/debug/examples/plugin_languages pictures <light|dark> <config> <project> docs/plans/stage-4/evidence
```

Файлы: `docs/plans/stage-4/evidence/plugin-language-light.png`, `plugin-language-dark.png` — `# edition = "2024"`, волнистая линия под `version`, Problems «Expected a value after `=` 3:1 example», в строке состояния «TOML Example 1.0». Процессы завершались сами (`DONE`, код 0); скрипт снимков завершил бы зависший по PID.

Первый снимок показал, что gpui-kit не рисует линии диагностики у текста без подсветчика (язык без грамматики, как и простой текст): у языков плагинов теперь свой подсветчик без цветов (`0077`, раздел 1).

## 7. Что нужно следующим шагам

- **Шаг 4 (жизненный цикл).** Звать `core::check_grammar_files(папка, плагин, язык)` для каждого вклада `language` с грамматикой при чтении `plugin.toml` до регистрации; дать приложению папку стороннего плагина — заменить `language_servers::no_folders()` в `application.rs` функцией хоста (`FolderOf`), иначе программа места `plugin` получает «cannot be started».
- **Шаг 5 (разрешения).** Одна точка — `app::language_servers::clients::permitted(registry, владелец, Asked)`: `Asked::Program` (программа, как в манифесте) — разрешение `processes`; `Asked::Download(url)` — `network` с узлом адреса.
- **Шаг 11 (окно Plugins).** Клиенты `lsp-…` — встроенные плагины в реестре: показывать под владельцем (backlog).
- **Вторая часть шага 9 (грамматика).** Место подключения и что нужно от редактора — `0077`, раздел 5: фабрика подсветки ставится в `Document::take_language`, имя языка в gpui-kit — `DocumentLanguage::editor`.

## 8. Новые зависимости

Нет: ни крейтов, ни правок `Cargo.toml`, `Cargo.lock`, `deny.toml`. `cargo deny check` — шаг `ci.sh`, прошёл (раздел 9). Сервер JSON для теста — пакеты npm вне Cargo, только в `target/tmp`, не в репозитории (все MIT).

## 9. Что не сделано и не проверено

**CI.** `sh scripts/ci.sh` до слияния `main` — «all steps passed», 2259 тестов прошли, 10 пропущены (nextest 176 с); после слияния `main` (с `s4-services`) — «all steps passed», 2299 прошли, 10 пропущены (nextest 166 с); `cargo deny check` — шаг CI, прошёл оба раза; сборки и clippy приложения без каждого встроенного плагина и без всех (AR-1) — прошли. Нестабильных тестов из backlog в этих прогонах не падало. Загрузка машины 22–37 (рядом станции).

- **Подсветка языков плагинов** — вторая часть шага (так в задании); подсветчик без цветов стоит на её месте.
- **Проверка разрешений** — точка есть и разрешает всё (шаг 5).
- **Папка стороннего плагина** неизвестна приложению до шага 4: программа места `plugin` в приложении сейчас не запускается («cannot be started»); проверена тестом с папкой, данной `follow`.
- `check_grammar_files` никто, кроме теста, пока не зовёт (зовёт читатель `plugin.toml` шага 4).
- Позиции табуляции сниппетов, символы проекта и форматирование выделенного у описанного сервера — backlog.
- Документ, переименованный из языка плагина во встроенный с грамматикой, раскрашивается после повторного открытия (`0077`): не проверено в окне, по коду.
- Windows и Linux — не проверено.
- Настоящий сервер — только JSON 1.3.4 (LSP 3.16); другие серверы не проверены.

## 10. Вопросы владельцу

1. Клиенты серверов — встроенные плагины `lsp-…` в реестре: в окне Plugins (шаг 11) показывать их отдельно или под плагином-владельцем, и чей учёт времени (PL-18) — клиента или владельца? Рекомендую: под владельцем, учёт — владельцу (backlog).
2. Загрузка сервера плагина — с вопросом пользователю (уведомление с кнопкой Download), как у TypeScript. Если разрешение `network` уже выдано при установке, качать без вопроса? Рекомендую оставить вопрос: загрузка — минуты и сеть.
3. Имя сервера в командах и строке состояния — английский текст ресурсов владельца (QA-4 первого релиза). Подойдёт до перевода интерфейса?
