# Этап 5, шаг 4: чтение

Дата: 2026-12-06. Ветка `s5-reading`, начата на `d30af27` (`main`). Требования: AG-2, AG-6, AG-1, SEC-1, REL-1, REL-3, AR-1, AR-4, QA-1, QA-2. Запись решения — `docs/decisions/0096-control-reading.md`. Машина: Mac16,8, macOS 26.2, Rust 1.100.0; загрузка во время работы 15–25 (рядом станции шагов 5 и 8).

Нарушений правил этапа нет: продукт запускался только тестами (свои временные каталоги) и примером `control_reading` с `WEBCYCLONE_CONFIG_DIR=<scratchpad>/measure/config` на той же строке, списком аргументов из python (`measure.py`); каталоги, связка ключей и буфер обмена владельца не трогались (секреты в тестах и в примере — `secrets_in_memory`, буфер — тестовой платформы GPUI).

## 1. Правки контракта, ядра и общих файлов

| Файл | Правка |
| --- | --- |
| Контракт (WIT, `generated.rs`, модуль-движок) | Нет |
| `crates/core/src/error.rs` | Новый код `project.opening` (`ErrorCode::ProjectOpening`) в блоке кодов API после `project.ambiguous`: перечисление, `ALL` (231 → 232), `as_str` |
| `crates/app/src/application.rs` | Поле `pub(crate) plugins_service: PluginsService` у `Application` и строка в его сборке: служба окна Plugins проекта для `plugins.*` (нужна и шагу 5) |
| `crates/app/src/session.rs` | `pub(crate) fn is_restoring(window, cx)` — открываются ли ещё вкладки проекта прошлого запуска (REL-3) |
| `crates/app/src/control/channel.rs` (канал, шаг 3) | `ControlStartup::main_thread: Option<Arc<dyn MainThread<App>>>`; `Control::posts` — куда сервер шлёт задачи. В продукте `None` — как было |
| `crates/control_api/src/testing.rs` (шаг 3) | `Conn::to` не падает на `set_read_timeout`, если сервер уже закрыл отказанное подключение (macOS: `EINVAL`) — тест шага 3 на 1000 подключений падал в `ci.sh` под нагрузкой 3 раза из 6 (раздел 10) |
| `crates/control_api` (таблица шага 2) | Тексты и коды ошибок пяти своих методов; проверка диапазонов `limit`/`count` (`DiagnosticsListInput::limit`, `PluginsLogInput::count`); модули отказов (`documents::refusals`, `diagnostics::refusals`, `plugins::log_refusals`, `project::{closed, not_put_together, opening}`); `Example::answer()` и имена `<API_VERSION>`/`<CONTRACT_VERSION>` в примере `app.info`; объяснение `project.opening` в `errors::ABOUT`; пять методов убраны из `NOT_YET`. Схемы (типы входа и ответа) не менялись: `methods.stamp` и `API_VERSION` (0.2.0) те же |
| `crates/app/src/ctl.rs` | Справка `ctl` показывает пример через `Example::answer()` |
| `docs/agent/methods.md` | `sh scripts/update-plugin-api.sh`: пять методов |
| `crates/app/tests/application/main.rs`, `tests/restore/main.rs` | Строки `mod` |
| `Cargo.toml`, `Cargo.lock`, `crates/app/Cargo.toml`, `deny.toml`, `scripts/ci.sh`, `architecture.rs` | Не менялись |

Новое: `crates/app/src/control/{project,inside}.rs`, обработчики `documents.rs`, `diagnostics.rs`, `plugins/read.rs`; `crates/app/tests/control_calls/mod.rs` (основа тестов), `tests/application/{control_calls,reading}.rs`, `tests/restore/control.rs`; пример `crates/app/examples/control_reading`; запись решения, этот отчёт.

## 2. Что сделано

- **Основа тестов «метод против работающего приложения»** — первым коммитом (`dd3e711`), раздел 3.
- **Пять методов чтения** (`0096`, разделы 2–4): `documents.list` (`Main`), `documents.text` (`Long`: снимок на главном потоке, настоящий путь и копия текста в задаче исполнителя), `diagnostics.list` (`Long`: на главном потоке только проект и параметры, стор читается одним взглядом в задаче исполнителя), `plugins.list` и `plugins.log` (`Main`, служба окна Plugins).
- **Что агент не читает**: документы вне корня проекта не называются и не отдаются, ссылка проекта наружу — по настоящему пути, диагностика о файлах вне проекта не выдаётся; секретов и буфера в ответах нет (тест).
- **Ждущий проект (REL-3)** строится, как при переходе человека, без перевода фокуса; пока его вкладки открываются заново, методы документов отвечают `project.opening` («call again in a moment»).
- **Отказы (AG-6)** — код, место, что случилось, что ожидалось, как исправить; ответ больше предела — с размером и тем, что делать.
- **Класс «пример называет устаревшую версию»** закрыт: пример пишет версии именами, `Example::answer()` подставляет; тест таблицы и тест «настоящий ответ каждого отвечающего метода — по схеме ответа».
- **Замеры AR-4** — пример `control_reading` (раздел 5).

## 3. Основа тестов для шага 5

`crates/app/tests/control_calls/mod.rs` (общая для бинарников `application` и `restore`), в `application` — `control_calls::api(&profile, &running)`:

| Что | Как |
| --- | --- |
| Канал приложения | `api(&profile, &running)` = `webcyclone_app::control::start` с `ControlStartup::main_thread` теста; `api_with(…, |startup| startup.safe_mode = true)` |
| Вызов | `api.call(метод, параметры)` — сокет; `api.by(Face::Ctl, …)` — одно лицо (`Socket`, `Ctl` — бинарник `webcyclone ctl` с `WEBCYCLONE_CONFIG_DIR` профиля, `Mcp` — `tools/call` моста 2026-07-28); `api.faces(…)` — три лица, ответы сравниваются, возвращается ответ сокета (только для чтения: действие трижды не повторять) |
| Ответ | `Result<Value, types::Error>`; ошибка MCP — её текст в `message`, код — из первой строки |
| Главный поток | Вызов идёт с потока теста-«клиента»; поток теста ждёт следующего события — задачи сервера или ответа — исполняет задачу в `cx.update`, затем `settle`. Ни сна, ни опроса; ответ приходит всегда (в худшем случае `call.timeout` сервера) |
| Шаг посреди вызова | `by_then(лицо, метод, параметры, || …)` — сразу после первой задачи главного потока; `by_before` — до неё |
| Методы, которые завершают потоки системы через задачи GPUI (очередь репозитория `agent_changes::finish`, хост плагинов) | `api(…).with_threads()`: `allow_parking`, ожидание в исполнителе (`block_test`) |
| Проверка схемой | `control_calls::schema_problems(&method.output_schema(), &answer)` |

Пример (`control_calls.rs`, второй тест основы):

```rust
#[gpui_kit::test]
fn ag1_ag4_a_method_a_thread_of_the_system_finishes_answers_with_threads(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(profile.settings(), "[editor]\nautosave = false\n").unwrap();
    let running = profile.start(cx);
    let config = webcyclone_core::Paths::new(profile.settings().parent().unwrap());
    running.cx.borrow().update(|cx| webcyclone_app::agent_changes::start(&config, true, cx));
    let api = api(&profile, &running).with_threads();
    api.call("changes.list", json!({})).expect("the history");
    std::fs::write(profile.settings(), "[editor]\nautosave = true\n").unwrap();
    let params = json!({"paths": ["settings.toml"], "message": "autosave"});
    let committed = api.call("changes.commit", params.clone()).expect("a commit");
    assert!(committed["change"].as_str().is_some_and(|change| !change.is_empty()));
    for face in Face::ALL {
        let refused = api.by(face, "changes.commit", params.clone()).unwrap_err();
        assert_eq!(refused.code, "changes.nothing", "{face:?}: {refused:?}");
    }
}
```

Шагу 5 ещё: `crate::control::project::of_call(cx, &call)` — проект вызова (строит ждущий); `Application::plugins_service` — служба окна Plugins (`reload`, `freeze`, `unfreeze` с её учётом сохранений человека); тест `reading::ag1_ag7_every_method_answers_as_its_schema_and_its_example_say` падает, пока у отвечающего метода нет настоящего вызова в нём — шаг 5 дописывает вызовы своих методов (строка `call("метод", параметры)`).

## 4. Требование или пункт задания → чем проверено

Команды — из корня рабочей копии. `cargo nextest run -p webcyclone-app --lib --test application --test restore -E 'test(/^reading::|^control_calls::|^control::|control::/)'` — 27 тестов, все проходят; `cargo nextest run -p webcyclone-control-api` — 58, все проходят.

| Требование или пункт | Чем проверено | Итог |
| --- | --- | --- |
| П. 1: основа — приложение с проектом и каналом, вызов через настоящий сокет, `ctl`, мост MCP одной строкой, без сна и опроса | `control_calls::ag1_a_method_of_the_running_application_answers_through_the_three_faces` (`app.info`, `recording.list` — ответ и отказ — каждым лицом), `control_calls::ag1_ag4_a_method_a_thread_of_the_system_finishes_answers_with_threads` (`changes.list`, `changes.commit` с потоком очереди репозитория) | Проходят |
| П. 2, AG-2: обработчики по строке 4 раздела 6 отчёта шага 2 | `reading::ag2_ag1_the_open_documents_their_selection_and_their_texts_by_each_face`, `ag2_ag6_sec1_the_diagnostics_of_the_files_of_the_project`, `ag2_ag6_the_plugins_of_the_project_and_their_consoles` (встроенные первыми, затем по id; упавший плагин — `failed` с ошибкой) | Проходят |
| П. 2: `plugins.list` и запись шага 7 | Поля в схеме `Plugin` нет; идущая запись — в `recording.list` (запись без `ended`), сказано в тексте метода; вопрос владельцу 3 | — |
| П. 3, AR-4: главный поток на малом и большом, набор при чтении в цикле | Пример `control_reading` (`methods`, `typing`, `idle`), раздел 5 | Раздел 5 |
| П. 3: больше предела — отказ с советом | `reading::ar4_ag6_a_text_over_the_limit_is_refused_with_its_size` (17 МиБ: `control.answer-too-large`, размер, «disk»; 4 МиБ отдаётся), `ar4_ag2_many_diagnostics_are_cut_at_the_limit_and_at_the_size_of_the_answer` (30 000 → 10 000 и `truncated`; 24 МиБ сообщений → обрезка по размеру, ответ ≤ 16 МиБ), `control::plugins::read::tests::ag6_a_console_over_the_limit_of_the_answer_says_how_many_lines_fit` | Проходят |
| П. 4: один снимок, версия, единицы UTF-16 на кириллице и суррогатных парах, несохранённое как в редакторе | `reading::ag2_ag1_the_open_documents_…` (`👋`, `𝄞`, `мир`: выделение `0:8–1:2`; `version` выделения = `version` текста; после ввода — `modified: true`, новая версия, текст как в редакторе) | Проходит |
| П. 4: закрытие документа и проекта посреди вызова — ответ | `reading::ag2_rel1_a_document_or_a_project_closed_during_a_call_gives_an_answer` (документ закрыт после снимка — текст снимка; проект закрыт до задачи — `project.closed`) | Проходит |
| П. 5, REL-3: ждущий проект | `restore control::rel3_ag2_reading_a_waiting_project_puts_it_together_without_bringing_it_to_the_front` (первый вызов строит проект и отвечает `project.opening`, второй — его вкладки; проект впереди тот же, окон столько же, вопросов и диалогов нет) | Проходит |
| П. 6, SEC-1: вне корня, ссылка наружу, файл другого проекта в окне | `reading::ag6_sec1_documents_text_refuses_what_is_not_an_open_document_of_the_project`, `ag2_ag6_sec1_the_diagnostics_…`; юнит-тест `control::inside::tests::ag2_sec1_a_link_that_leads_out_of_the_project_is_outside` (файл- и каталог-ссылка, новый файл) | Проходят |
| П. 6: секрет и буфер обмена | `reading::sec1_ag5_no_answer_has_a_secret_or_the_clipboard` (плагин TypeScript читает секрет и буфер, пишет длины; в ответах пяти методов тремя лицами их нет) | Проходит |
| П. 6: недоверенный проект — как видит человек | `reading::ag2_sec1_an_untrusted_project_is_read_as_the_person_sees_it` (документы читаются; плагин проекта `untrusted-project`, журнал пуст) | Проходит |
| П. 7, AG-6: каждый отказ — код, место, что, ожидалось, как исправить; тест на каждый | Отказы `documents.text` (5 видов), `diagnostics.list` (5), `plugins.log` (4), `project.opening`, `project.closed`, `project.ambiguous` — каждым лицом в тестах выше; `ag6_ag7_every_code_of_the_control_api_is_in_the_reference_of_errors` (новый код объяснён) | Проходят |
| П. 8: `--safe-mode` | `reading::ag5_ag2_reading_works_in_safe_mode` (пять методов тремя лицами; глобальный плагин `safe-mode`) | Проходит |
| П. 8: два проекта | `reading::ag2_ag1_two_projects_of_one_process_are_not_mixed_up` | Проходит |
| П. 8: пустое | Нет документов (`{"documents": []}`), нет диагностики, плагин без журнала (встроенный, незагруженный, недоверенный) — в тестах выше | Проходят |
| П. 8: покой | `reading::ar4_the_methods_that_read_start_nothing_that_stays` (тексты обработчиков без подписок, таймеров, наблюдателей, потоков); процессор процесса в покое до и после серии чтений — раздел 5 | Проходит; раздел 5 |
| П. 8: пример — настоящий ответ по форме, класс версии | `reading::ag1_ag7_every_method_answers_as_its_schema_and_its_example_say` (12 отвечающих методов, в том числе `app.info`, `changes.*`, `recording.*`: настоящий ответ и пример — по схеме ответа таблицы; версии примера = версии ответа), `control_api` `table::ag1_ag7_an_example_names_the_versions_of_this_build` | Проходят |
| Правило задачи: только чтение | `reading::ag2_ar4_reading_changes_nothing_a_person_sees` (`Running::state()` сценария и статусы плагинов до и после серии чтений всеми лицами равны) | Проходит |
| П. 9: справочник | `NOT_YET` без шага 4; `sh scripts/update-plugin-api.sh`; `reference::ag1_ag7_the_reference_of_the_methods_and_the_stamp_match_the_table` | Проходит; `methods.stamp` не менялся |
| AR-1 | `crates/app/tests/policy/architecture.rs`, сборка и clippy без каждого встроенного плагина (`ci.sh`) | Проходят |
| QA-1 | `sh scripts/ci.sh` | Раздел 10 |

## 5. Числа

Пример `crates/app/examples/control_reading` (выпускная сборка из `git archive` ветки в scratchpad со своим `CARGO_TARGET_DIR`; окно без фокуса, `-NSAppSleepDisabled YES`; `WEBCYCLONE_CONFIG_DIR` — каталог scratchpad; запуск — `measure.py` списком аргументов). Главный поток — продуктовый (задача GPUI), с часами вокруг каждой задачи сервера (`ControlStartup::main_thread`); агент — поток процесса на настоящем сокете, по одному запросу. Загрузка машины 11–27 (станции шагов 5 и 8, мои мутации).

**Время главного потока на вызов** (`methods`, 30 вызовов каждого; «весь вызов» — от записи запроса до прочтения ответа клиентом):

| Метод (размер) | Ответ, байт | Главный поток p50 / p99 / max, мс | Весь вызов p50 / p99, мс |
| --- | --- | --- | --- |
| `documents.list` (1004 открытых документа) | 80 416 | 0,120 / 0,155 / 0,155 | 1,08 / 1,39 |
| `documents.text` (малый, 100 строк) | 7 699 | 0,005 / 0,010 / 0,010 | 0,07 / 0,14 |
| `documents.text` (15 МиБ) | 16 375 057 | 0,019 / 0,024 / 0,024 | 47,4 / 55,9 |
| `documents.text` (30 МиБ — отказ `control.answer-too-large`) | 487 | 0,020 / 0,025 / 0,025 | 16,8 / 17,5 |
| `diagnostics.list` (малый, 3) | 699 | 0,009 / 0,031 / 0,031 | 0,14 / 0,42 |
| `diagnostics.list` (30 000 опубликованных, `limit` 10 000) | 1 927 918 | 0,021 / 0,028 / 0,028 | 23,2 / 50,9 |
| `plugins.list` (встроенные и один сторонний) | 2 930 | 0,012 / 0,047 / 0,047 | 0,14 / 0,34 |
| `plugins.log` (встроенный, пусто) | 67 | 0,004 / 0,029 / 0,029 | 0,08 / 0,67 |
| `plugins.log` (1000 строк, 1 МиБ — полный журнал) | 1 027 071 | 0,478 / 0,537 / 0,537 | 4,4 / 8,8 |

Худшее на главном потоке — 0,54 мс (копия полного журнала), кадр — 8,3 мс: ни один метод чтения не держит главный поток дольше кадра. Редактор не открывает файл больше 32 МиБ (`core::documents::disk::TEXT_LIMIT`): «документ в десятки мегабайт» — 15 и 30 МиБ.

**Набор, пока агент читает в цикле без пауз** (`typing`: `benchmark_without_focus` `typing:2000:src/typing.ts`, 5000 строк TypeScript, кадр рисуется нарочно после нажатия, как замеры `0083`; агент по кругу: `documents.list`, `documents.text` этого файла, `diagnostics.list` с 30 000 и `limit` 10 000, `plugins.list`, `plugins.log` 1000 строк). От нажатия до конца его кадра, мс:

| Прогон | Один: p50 / p99 / max | С агентом: p50 / p99 / max | Вызовов агента за прогон | Их задачи на главном потоке p50 / p99 / max, мс |
| --- | --- | --- | --- | --- |
| 1 | 3,87 / 12,21 / 21,0 | 4,42 / 5,42 / 8,98 | 10 878 | 0,015 / 0,528 / 0,625 |
| 2 | 4,10 / 5,58 / 14,0 | 4,26 / 5,25 / 9,07 | 10 398 | 0,012 / 0,493 / 0,673 |

p50 с агентом выше на 0,2–0,6 мс (снимки, сокет, копии в фоне); p99 с агентом в обоих прогонах ≤ 5,5 мс, хвост «одного» — нагрузка машины (порог этапа 2 — p99 ≤ 8 мс, `0034`). Тысяча открытых вкладок делает набор медленным без всякого агента: при 1004 документах 2000 нажатий шли около 50 мс каждое (очередь до 30 с) и одни, и с агентом — свойство редактора, записано в `docs/backlog.md`; замер набора — с четырьмя открытыми документами.

**Покой** (`idle`: `ps -o time` процесса, разрешение 10 мс): за 60 с покоя до серии из 270 вызовов чтения — 0,02 с процессора, за 60 с после неё — 0,01 с (0,60 → 0,62 и 3,42 → 3,43 с). Чтения не оставляют ни работы, ни таймеров.

После замеров каталог сборки примера удалён (`rm -rf <scratchpad>/rel`, вместо `cargo clean --release`: сборка была в своём каталоге).

## 6. Новые тесты и проверка возвратом ошибки

Сценарий `mutations.py` в scratchpad: копия файла, правка, один тест (`cargo nextest`), файл восстанавливается с новым временем изменения; «поймано» — только если сборка прошла и тест упал. Ни одна мутация не трогала файлы, пока шла другая команда `cargo` в рабочей копии. **37 мутаций, пойманы все 37.** В первом прогоне две мутации не собрались или не нашли строку (№ 8 — трейт `Commands` не в области; № 24 — код уже `match`) — переписаны и пойманы; № 31 сначала не поймана: закрытый проект ловит проверка сервера (`closed`), и проверку самого обработчика тест не видел — добавлен тест обработчика без сервера `rel1_ag6_a_handler_refuses_a_project_that_closed_itself`, поймана. Неясные сообщения № 24 и № 31 («unwrap_err() on an Ok value: ()») переписаны и повторены; сообщение № 23 было «index out of bounds» — добавлено утверждение с текстом.

| № | Возвращённая ошибка | Тест | Что сказал |
| --- | --- | --- | --- |
| 1 | `documents.list` называет документ вне корня | `ag6_sec1_documents_text_…` | список с `/var/…/elsewhere.ts` |
| 2 | активный редактор с файлом вне корня назван | то же | «the editor in front shows the file outside: …» |
| 3 | `modified` всегда `false` | `ag2_ag1_the_open_documents_…` | `left: Bool(false)` |
| 4 | `documents.text` не смотрит настоящий путь | `ag6_sec1_…` | «src/link.ts: Ok(… 'outside' …)» |
| 5 | `documents.text` не смотрит имя вне корня | то же | отказ пойман вторым слоем — по настоящему пути: слова не те («outside of the root» ждали) |
| 6 | предел ответа оставлен серверу | `ar4_ag6_a_text_over_the_limit_…` | совет сервера «ask for less…» без «disk» |
| 7 | `version` ответа не версия текста | `ag2_ag1_the_open_documents_…` | `left == right` с версией 2 и 3 |
| 8 | `documents.text` открывает другой документ | `ag2_ar4_reading_changes_nothing_…` | `State` до и после разные |
| 9 | ждущий проект не строится | `restore control::rel3_…` | `project.not-open … could not be put together` |
| 10 | `project.opening` не проверяется | то же | «unwrap_err() on Ok: {documents: []}» |
| 11 | `session::is_restoring` всегда `false` | то же | то же |
| 12 | диагностика файла вне проекта выдаётся | `ag2_ag6_sec1_the_diagnostics_…` | файлы с `/var/…/secret.ts` |
| 13 | диагностика за ссылкой наружу выдаётся | то же | файлы с `src/link.ts` |
| 14 | фильтр важности наоборот | то же | остался один `hint` |
| 15 | `limit` не применяется | то же | `{"limit":2}`: четыре |
| 16 | размер ответа не считается | `ar4_ag2_many_diagnostics_…` | `control.answer-too-large` сервера (24 915 878 байт) |
| 17 | `truncated` не ставится | `ag2_ag6_sec1_the_diagnostics_…` | `{"limit":2}`: `truncated: false` |
| 18 | `path` вне корня принимается | то же | «unwrap_err() on Ok: {files: []}» |
| 19 | `limit` 0 принимается | то же | «… Ok: {files: [], truncated: true}» |
| 20 | `count` 1001 принимается | `ag2_ag6_the_plugins_of_the_project_…` | «… Ok: {plugin: git, lines: []}» |
| 21 | журнал другого плагина | то же | `plugin.not-found` вместо пустого журнала |
| 22 | упавший плагин без ошибки | то же | «code: {… state: failed …}» |
| 23 | встроенные плагины не называются | то же | «the built-in plugins first: …» |
| 24 | предел ответа `plugins.log` не считается | юнит `control::plugins::read::tests::ag6_…` | «1000 lines of 1 KiB of control characters make an answer of 6 MiB, over 4 MiB» |
| 25 | пример называет версию числом | `control_api` `table::ag1_ag7_an_example_names_the_versions_…` | «app.info: api_version is "0.1.0", the build has 0.2.0» |
| 26 | `Example::answer` не подставляет | `reading::ag1_ag7_every_method_answers_…` | «the example names api_version "<API_VERSION>", the application "0.2.0"» |
| 27 | канал не берёт главный поток теста | `control_calls::ag1_a_method_of_the_running_…` | `call.timeout` «the main thread … did not take the call within 10 s» |
| 28 | ссылка наружу считается внутри | юнит `control::inside::tests::ag2_sec1_…` | `out/secret.ts`: `left: true` |
| 29 | длина JSON не знает управляющих знаков | юнит `control::inside::tests::ar4_…` | `"\0\u{1}\u{1f}\u{7f}"`: 6 вместо 21 |
| 30 | обработчик заводит таймер | `ar4_the_methods_that_read_start_nothing_…` | «src/control/diagnostics.rs has `timer(`» |
| 31 | закрытый проект подменяется первым открытым | `rel1_ag6_a_handler_refuses_a_project_that_closed_itself` | «documents.list answered for a project that is not open: it read another one» |
| 32 | проекты путаются: берётся первый | `ag2_ag1_two_projects_…` | `left: [src/main.ts]` |
| 33 | недоверенный проект: плагин `running` | `ag2_sec1_an_untrusted_project_…` | `left: "running"` |
| 34 | `--safe-mode`: плагин `sleeping` | `ag5_ag2_reading_works_in_safe_mode` | список плагинов без `safe-mode` |
| 35 | основа ждёт без исполнителя (`with_threads` не действует) | `control_calls::ag1_ag4_…_with_threads` | `call.timeout` «did not answer within 30 s» |
| 36 | основа не даёт исполниться начатому задачей | `ag2_ag1_the_open_documents_…` | `call.timeout` `documents.text` 5 с |
| 37 | основа делает `before` после задачи | `ag2_rel1_a_document_or_a_project_closed_…` | «unwrap_err() on Ok: {documents: []}» |

Не проверено возвратом ошибки: что копия текста `documents.text` идёт не на главном потоке (функционально то же; видно только в числах раздела 5); `Pending::reply` вместо ожидания задачи GPUI сервером (без него тесты GPUI ловят будящий поток только иногда); ветка «каталог ждущего проекта открыт в другом окне» (`same_directory_elsewhere`) — не покрыта тестом.

## 7. Самопроверка: чем пробовал обойти

| Попытка | Итог |
| --- | --- |
| `documents.text` с `../outside.ts`, с нулевым байтом | `project.outside-root`, `project.invalid-path` (тест) |
| Файл вне проекта, открытый в окне по абсолютному пути (как файл другого проекта) | Не назван в `documents.list`, активный редактор с ним не назван; `documents.text` — `project.outside-root` (тест) |
| Ссылка-файл в проекте на файл вне (`src/link.ts`) | Назван по имени, текст — `project.outside-root` по настоящему пути (тест); тот же файл по абсолютному пути редактор открывает как уже открытый `src/link.ts` |
| Каталог-ссылка наружу (`out/secret.ts`), новый файл в нём | Вне по настоящему пути (юнит-тест) |
| Абсолютный путь файла проекта | Тот же документ, имя относительное (тест) |
| Документ второго проекта процесса через `project` первого; без `project` при двух | `documents.not-open`; `project.ambiguous` (тест) |
| `diagnostics.list` с `path` вне корня, относительным и абсолютным; диагностика, опубликованная о файле вне и о ссылке наружу | `project.outside-root`; не выдана (тест) |
| `limit` 0 и 10001, `count` 0 и 1001, `severity: "fatal"`, `plugins.log` без `plugin` | `control.invalid-params` (тест) |
| Плагин читает секрет и буфер обмена, пишет только длины | В ответах пяти методов тремя лицами их нет (тест) |
| Серия чтений всеми лицами | Состояние приложения (`State` сценария) и статусы плагинов те же (тест) |
| Закрыть документ посреди `documents.text`; закрыть проект после того, как сервер взял вызов; вызвать обработчик для закрытого проекта мимо сервера | Ответ — снимок момента вызова; `project.closed`; `project.closed` (тесты) |
| Ждущий проект прошлого запуска | Строится, окно впереди то же, окон столько же, вопросов нет; первый ответ — `project.opening` (тест) |
| Жёсткая ссылка в проекте на файл вне его | **Не ловится**: у жёсткой ссылки нет «настоящего пути» вне проекта, это файл проекта; так же решает ядро для плагинов — граница |
| Тот же документ другим регистром имени на macOS (`SRC/main.ts`) | **Не проверено** тестом; стор ищет по точному имени (по коду) — `documents.not-open` |

## 8. Что нужно шагам 5, 9 и 10

- **Шаг 5.** Основа — раздел 3. Свои методы — строкой в `reading::ag1_ag7_every_method_answers_as_its_schema_and_its_example_say` (иначе он падает с «answers and is not called here»). Проект вызова — `control::project::of_call`; служба окна Plugins — `Application::plugins_service`. Если метод шага 5 кладёт версию в пример — именами `<API_VERSION>`/`<CONTRACT_VERSION>`. Методы через `agent_changes::finish` и хост плагинов — `with_threads()`.
- **Шаг 9.** Страница ошибок: новый код `project.opening` (в `errors::ABOUT`). Тексты пяти методов уже в таблице (единицы позиций, пределы, что не обещано); `docs/agent/` может сослаться на них. Если владелец примет поле чтения большого документа частями или `recording` в `plugins.list` — младшая цифра `API_VERSION`.
- **Шаг 10.** Агент приёмки читает ждущий проект прошлого запуска со второго вызова (`project.opening` → повтор). Замер набора при чтении в цикле — пример `control_reading typing` (раздел 5), с экраном не нужен.

## 9. Зависимости и `cargo deny`

Новых пакетов нет (`Cargo.toml`, `Cargo.lock` не менялись). `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok (шаг «dependency policy» `ci.sh`).

## 10. CI

| Прогон | Итог |
| --- | --- |
| 1 (основа) | Упал `webcyclone-app::application agent_changes::ag4_a_freeze_of_the_person_is_theirs` (шаг 6; гонка: тест ждёт `status.frozen`, а не сообщения службы о сохранении человека), загрузка 17. Отдельно 3 из 3 проходят. В `docs/backlog.md` не был — строка добавлена |
| 2 (основа) | Упал `webcyclone-plugin-host::recording examples::ag9_qa2_no_console_a_minute_is_recorded` (шаг 7, «only the last call may be in flight»), загрузка 20–25. Отдельно 3 из 3. Строка в `docs/backlog.md` добавлена. Коммит основы `dd3e711` сделан после этих двух прогонов: всё, кроме двух чужих нестабильных тестов, прошло, полного зелёного прогона на нём одном нет — он покрыт прогоном 5 |
| 3 | Упал `webcyclone-control-api channel_tests::messages::rel1_a_thousand_connections_…` (шаг 3): `set_read_timeout` → `EINVAL` на подключении, которое сервер уже отказал и закрыл; так же 2 раза из 4 отдельно под нагрузкой. Исправлено в помощнике `control_api::testing::Conn::to` (раздел 1), затем 5 из 5 |
| 4 | Шаг «format» — мой несформатированный пример |
| 5 | **Все шаги прошли: 2812 тестов, 15 пропущено**; `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok; сборка и clippy без каждого встроенного плагина и без всех (AR-1) — прошли. Коммит `7b318fa` |
| 6 | `git merge main` — «Already up to date» (новых записей решений после `0095` нет). Упали `recording::ag9_ui1_a_person_records_a_plugin_and_sees_it` (шаг 7; отдельно 3 из 3) и `agent_changes::ar4_ag4_commits_and_statuses_wake_no_watcher_and_the_process_rests` (шаг 6, компонентный: настоящий наблюдатель FSEvents не увидел правку в срок `eventually`; отдельно 1 из 3 падает и при загрузке 3; приложения и канала тест не трогает) |
| 7 | Снова тот же тест шага 6 — строка в `docs/backlog.md` |
| 8 (финальный) | **Все шаги прошли: 2813 тестов, 15 пропущено**; `cargo deny --locked check` — advisories ok, bans ok, licenses ok, sources ok; сборка и clippy без каждого встроенного плагина и без всех (AR-1) — прошли |

## 11. Что не сделано и не проверено

- **Чтение большого документа частями** схема `documents.text` не даёт: текст больше 16 МиБ (редактор открывает до 32 МиБ) отказывается с размером; сохранённый агент читает с диска, несохранённый — нет. Предложение — вопрос 2.
- **Идущая запись в `plugins.list`** не названа: поля нет в схеме; есть в `recording.list` (вопрос 3).
- **`documents.list` без страницы**: 1 МиБ ответа — около 8000 документов с длинными путями; больше — отказ сервера без своего совета (не проверено: 1004 документа — 80 КиБ).
- Ветка «каталог ждущего проекта открыт в другом окне под другим именем» — по коду, тестом **не проверена**.
- Что третий-сторонний код ждущего проекта не исполняется, пока окно не нарисует первый кадр, — по коду (`first_frame` по `on_next_frame`); тестовая платформа рисует все окна, на настоящем macOS-окне-вкладке **не проверено**.
- Покой проверен процессором процесса (`ps`, 10 мс) и текстом обработчиков; пробуждения потока сервера после чтений изнутри процесса **не мерил** (у приложения нет доступа к `Running::wakeups`).
- Числа сняты под нагрузкой 11–27 от соседних станций; замер с экраном (`scripts/benchmark.sh`) не запускался — запрещён правилами.
- Регистр имени на macOS и жёсткие ссылки — раздел 7.
- Живой агент через MCP на методах чтения не проверялся (мост проверен тестами трёх лиц).

## 12. Вопросы владельцу

| Вопрос | Рекомендация |
| --- | --- |
| 1. REL-3: метод чтения строит ждущий проект без перевода фокуса (как вы рекомендовали). Цена: запускаются встроенные плагины проекта (языковые серверы его вкладок, git), регистрируются сторонние; вопросов нет — о разрешениях только уведомление в окне того проекта. Пока вкладки открываются, методы документов отвечают новым кодом `project.opening` («call again in a moment») | Принять |
| 2. Читать большой несохранённый документ частями: необязательное поле `lines: {start, count}` у `documents.text` (младшая цифра `API_VERSION`, 0.3.0) | Отложить до заданий приёмки: если задание потребует — добавить на шаге 9; сохранённый документ агент читает с диска |
| 3. Поле `recording` у `plugins.list` (идущая запись) | Не добавлять: `recording.list` уже даёт запись без `ended`; иначе — в той же младшей цифре, что вопрос 2 |
| 4. `documents.list` не называет документы вне корня проекта (файл другого проекта, открытый в окне), а не только не отдаёт их текст | Принять: путь чужого файла — тоже сведение о нём |
| 5. Новый код ошибки `project.opening` в ядре (`ErrorCode`, 232 кода) | Принять |
