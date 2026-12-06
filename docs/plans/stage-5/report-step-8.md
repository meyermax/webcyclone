# Этап 5, шаг 8: воспроизведение записей — тесты плагина

Дата: 2026-12-06. Ветка `s5-replay`, начата на `d30af27` (`main`), слит `main` `6670363` (шаги 5 и 4: `0097`, `0096`). Требования: AG-11, AG-3, AG-6, AG-9, AG-10, SEC-1, PL-16, AR-1, AR-2, AR-4, UI-1, QA-1, QA-2. Решения — `docs/decisions/0098-replay.md`. Машина: Mac16,8, macOS 26.2, Rust 1.100.0; рядом работали другие станции (нагрузка 4–28).

## Вывод

Запись воспроизводится против текущего кода плагина в продукте: новый экземпляр на отдельном хосте (`PluginHost::sibling`, те же пределы, свои потоки, бросается по концу теста) получает записанные входы, мост отвечает на каждый вызов службы из записи **до проверки разрешений и службы** — ни то ни другое не исполняется; часы, случайные байты и разрешения — записанные. Три примера SDK, записанные настоящим хостом за «минуту работы», воспроизводятся **по 100 раз без единого расхождения черновиком и замороженными**, 10 кругов подряд в отладочной сборке; в выпускной — `acme.hello` 2,4 / 1,2 мс (черновик / замороженный, p50), `acme.todo` 3,9 / 3,9 мс, `acme.no-console` (840 КБ, минута набора) 27 / 25 мс. Для этого записи не хватало одного: входы, шедшие одновременно (окно спросило список, пока команда ждала службу), при воспроизведении шли по одному и давали ложное `other-answer` в 7 из 10 прогонов; добавлено необязательное поле `during`, формат остался `webcyclone-recording/1`. Расхождения — один список в `control_api` (семь видов), у каждого место `recordings/<имя>.json:<строка>: calls[n] …, host[m] …`, ожидалось, получено, что делать; одно не прячет следующие, воспроизведение говорит, где и почему остановилось. Запись — недоверенный файл: другой версии, повреждённая, больше 8 МиБ, ссылка — отказ с кодом до исполнения. Метод `plugins.test` (`API_VERSION` 0.3.0), команда человека **Run Plugin Tests** с уведомлением. Долг шагов 6 и 7 закрыт: `recording.stop` агента — изменение агента, коммит — байты файла, откат убирает файл; запись, остановленная человеком, — его. Запись настоящего приложения воспроизводится методом через сокет, `ctl` и мост MCP одинаково (основа шага 4). Все новые тесты проверены возвратом ошибки: 28 мутаций, все пойманы (две — после усиления тестов).

## 1. Правки контракта, ядра и общих файлов

| Что | Правка |
| --- | --- |
| Контракт (WIT) | Нет. Модуль-движок не менялся (`plugin_engine/src/generated.rs` тот же) — `build-plugin-engine.sh` не нужен |
| Генератор моста | `bindgen/tests/bindings/bridge.rs`: хук `State::record` → `recording::Hook::{Off, Record, Answer}`; в каждой функции службы ветка «ответ из записи» до проверки и службы (синхронные — сразу, ожидающие — после ворот `during` и с ожиданием без конца для `cancelled`) |
| Генератор записи | `bindgen/tests/bindings/recording.rs`: `check_values` (аргументы и ответ записанного вызова — значения своих типов), `dispatch` (вызов обработчика `api::Handlers` аргументами записи), `Zero` во всех сборках. Выходы — `sh scripts/update-plugin-api.sh` |
| Ядро | `core::ErrorCode`: `recording.invalid`, `.other-version`, `.too-large`, `.outside`, `.too-many`, `replay.not-recorded` (237 кодов) |
| `control_api` | `plugins.test`: новая форма ответа (`code`, `replayed`, `not_shown`, у расхождения `call`, `host`, `line`, `fix`), единый `DifferenceKind` (7 видов), текст метода (как читать место, что значит вид), коды; `errors::ABOUT` — пять кодов; `NOT_YET` — без шага 8; **`API_VERSION` 0.2.0 → 0.3.0**; `methods.stamp`, `docs/agent/methods.md` — скриптом |
| `plugin_host` | Новые `recording/replay/` (`mod.rs` — ход, `player.rs` — сопоставление и расхождения, `read.rs` — чтение недоверенного файла, `lines.rs` — строки файла), `lifecycle/replays.rs` (`ProjectPlugins::test`); `instance.rs` — `Taping::{Off, Recording, Replaying}`, `Plugin::renew`, конец вызова в записи (`ended`), `Bridge::call` воспроизведения не спрашивает документы; `recording/mod.rs` — `Hook`, `Opened` перечислением, поле `during`; `places.rs` — `show`; `file.rs` — `existing_key`; `lib.rs` — `sibling`, `alarm`, `unchecked_handlers`, `renew` |
| Приложение | `control/plugins/test.rs` (обработчик), `control/recording.rs` (`recording.stop` через `agent_changes::change`), `plugin_tests.rs` (команда Run Plugin Tests), `plugin.rs` (команда, три уведомления), `plugins_service.rs` (остановка человеком — его сохранение), `locales/en.toml`, `lib.rs` (+1 строка) |
| Общие файлы | `crates/app/src/application.rs` — +1 строка; `docs/backlog.md` — 5 строк в конце. `Cargo.toml`, `Cargo.lock`, `crates/app/Cargo.toml`, `deny.toml`, `scripts/ci.sh`, `architecture.rs` не тронуты |
| Справочник автора | `crates/plugin_api/GUIDE.md`, раздел «Запись вызовов плагина»: поле `during`, абзац о воспроизведении |
| Тесты шага 7 | `tests/recording/main.rs`: команды `write`, `later`, `count-later` тестового плагина; `examples.rs` — общие помощники; `crates/app/tests/application/recording.rs` — помощники общие и гонка теста (см. раздел 7) |

Новых зависимостей нет; `cargo deny` — шаг «dependency policy» `ci.sh`.

## 2. Требования и пункты задания

Команды: `REC` — `cargo test -p webcyclone-plugin-host --locked --test recording -- replay::…`, `LIB` — `… --lib`, `APP` — `cargo nextest run -p webcyclone-app -E 'test(/replay::…/)'`.

| Пункт | Чем проверено | Итог |
| --- | --- | --- |
| 0. Режим моста «ответ из записи» | Генератор и `update-plugin-api.sh`; свежесть — `ar2_…match_the_wit_files`; мутация «мост не отвечает из записи» ловят `REC examples`, `nothing`, `untrusted::…by_hand` | Проходит |
| 1. Новый экземпляр, черновик и замороженный | `REC examples::ag11_qa2_{hello,todo,no_console}_replays_without_a_difference` (черновик, затем заморозка и снова) | 100 из 100 каждый |
| 1. Ничего не случается | `REC nothing::ag11_sec1_a_replay_calls_no_service_and_writes_nothing`: плагин пишет файл, читает и задаёт секрет, читает и пишет буфер, хранит, уведомляет, получает отказы проверки; после трёх воспроизведений хранилище, секреты, буфер, уведомления, журнал окон и подсказок, процессы, вызовы и перезагрузки живого плагина, файлы каталогов проекта и настроек (размер и время) — те же | Проходит |
| 1. Разрешения записанные | Там же: отказы `permissions.foreign-contribution`, `.unknown-file` в записи — те же ответы при воспроизведении | Проходит |
| 1. Вне главного потока и живого экземпляра | Хост `sibling`, поток `plugin tests`; `APP replay::ag11_ag3_ag4_…`: после `plugins.test` перезагрузок живого плагина не прибавилось, его уведомление то же; замер раздела 4 | Проходит |
| 2. Сравнение и места | `REC differences::*` — по тесту на вид: `other-arguments` (с номером строки файла, проверенным по тексту), `extra-call` (пустое значение и `replay.not-recorded`), `missing-call`, `out-of-order`, `other-answer` (место исключения в `found.error.source`), `stopped` (новый `call.timeout`, нехватка памяти); `answers::ag11_ag10_…` — `not-comparable`; одно не прячет следующее — `other_arguments…` (два входа) | Проходят |
| 2. Запись без входов (плагин не проснулся за запись — WebCyclone пишет пустой `calls`) | `REC answers::ag11_a_recording_without_calls_passes`; найдено тестом шага 4 `reading::ag1_ag7_every_method_answers_as_its_schema_and_its_example_say`, в который добавлен вызов `plugins.test` | Проходит |
| 2. `unanswered`, `cancelled`, `late` | `REC answers::ag11_unanswered_and_cancelled_are_replayed_as_they_ended`, `ag11_a_call_after_the_answer_is_of_its_call` | Проходят |
| 2. Одновременные входы (`during`) | `REC answers::ag11_calls_that_ran_at_once_replay_as_they_ran` (20 раз), пример `acme.todo` | Проходят |
| 3. Удержанное | `REC answers::ag11_ag10_…`: метка секрета → `not-comparable`, тест проходит; подставленное значение — сравнивается и ловит правку | Проходит |
| 3. Новый предел, ловушка, память | `REC differences::ag11_pl16_*` | Проходят |
| 3. Недоверенная запись | `REC untrusted::*` (7 тестов): другая версия формата и контракта, повреждённая (не JSON, значение не того типа — строка именно того вызова службы, чужая функция, служба как обработчик, `during` вперёд, без `activate`, чужой плагин), больше 8 МиБ, ссылка на файл и папка-ссылка, имя-путь, нет записей, неизвестное имя, больше 32; при каждом отказе живой плагин не вызывался | Проходят |
| 4. `plugins.test` | `APP replay::ag11_ag3_ag4_an_agent_records_tests_and_rolls_back`: проходит на том же коде, ничего не меняет (`changes.list` тот же), расхождение на изменённом коде с местом; `ag1_ag7_a_method_has_a_handler_exactly_when_it_does_not_wait`; `cargo test -p webcyclone-control-api` (отметка 0.3.0, коды) | Проходят |
| 4. Срок и отмена | `REC untrusted::ag11_rel1_the_replay_stops_at_its_deadline`, `…does_not_hang`; отмена в обработчике закрывает канал остановки — проверена только сроком (раздел 8) | Проходят |
| 5. Человек | `APP replay::ag11_ui1_a_person_runs_the_tests_of_the_plugins` (нет записей → прошли → правка → провалились с первым расхождением); `keymap`, `startup` — списки дополнены; `scenario` — в прогоне CI | Проходят |
| 6. Запись шага 7 через «три лица» | `APP replay::ag11_ag1_a_recording_of_the_application_replays_through_the_three_faces`: запись начата и остановлена через сокет приложения, `plugins.test` через сокет, `ctl` и мост MCP (`control_calls::Api::faces`, основа `0096`) — один ответ: проходит, после правки кода — то же расхождение, неизвестное имя — `recording.not-found` | Проходит |
| 7. Запись агента — изменение | `APP replay::ag11_ag3_ag4_…` (`change` в ответе, коммит — ровно файл записи, откат убирает его); `APP replay::ag4_a_recording_a_person_stops_is_theirs` (`changes.commit` агента по папке плагина: запись человека — в `found`, не в коммите агента; откат агента её не трогает) | Проходят |
| 8. Справочник | `NOT_YET` без шага 8, `docs/agent/methods.md` скриптом; текст метода — место и виды | Проходит |
| QA-1 | `sh scripts/ci.sh` — раздел 6 | Раздел 6 |
| QA-2 | Раздел 5 | 28 из 28 |

## 3. Форма расхождения: настоящие примеры

Из прогона `REC differences::ag11_an_extra_call` (плагин после записи зовёт `storage.get("global", "another")`):

```
kind: ExtraCall
place: "recordings/scenario.json:28: calls[2] command-handler.run acme.rec.go"
found: {"fn":"storage.get","args":{"store":"global","key":"another"}}
message: "the plugin calls storage.get, which it did not call here when it was recorded"
fix: "if the call is right, add it with its answer to calls[2].host, or record the scenario again; else find why the plugin makes it"
```

за ним — `other-answer` того же входа (`found` — `{"error":{"code":"replay.not-recorded",…}}`: плагин не поймал ошибку лишнего вызова) и `missing-call` каждого записанного вызова, которого он уже не сделал.

Ответ метода (`APP replay::ag11_ag3_ag4_…`, плагин считает `count += 10` вместо `+= 1`), сокращённо:

```json
{"plugin":"acme.counter","passed":false,"code":"draft","recordings":[{"name":"count","passed":false,"calls":3,"replayed":3,
 "differences":[{"kind":"other-arguments","place":"recordings/count.json:<строка>: calls[1] command-handler.run acme.counter.go, host[0] notifications.show",
  "call":1,"host":0,"line":<строка>,"expected":{"notification":"acme.counter.counted","arguments":[{"name":"count","value":"1"}]},
  "found":{"notification":"acme.counter.counted","arguments":[{"name":"count","value":"10"}]},
  "message":"the plugin calls notifications.show with other arguments",
  "fix":"if the new arguments are right, write them into calls[1].host[0].args, or record the scenario again; else change the plugin"}, …]}]}
```

Тест сверяет, что строка `line` файла — именно этот вызов службы. Уведомление человеку: «Plugin tests failed: Acme Counter 0 of 1. The first difference: Acme Counter, recordings/<имя>.json:…: calls[1] command-handler.run acme.counter.go, host[0] notifications.show: the plugin calls notifications.show with other arguments».

## 4. Числа

| Что | Получено | Чем |
| --- | --- | --- |
| Воспроизведение, выпуск, p50 (черновик / замороженный) | `acme.hello` (22 входа, 13,5 КБ) 2,4 / 1,2 мс; `acme.todo` (66, 47 КБ) 3,9 / 3,9 мс; `acme.no-console` (308, 840 КБ — минута набора) 27 / 25 мс; p99 — 17 / 16, 16 / 21, 172 / 37 мс (первое воспроизведение каждого вызова включает движок нового хоста из кэша) | `cargo test --release … replay::examples -- --test-threads 1 --nocapture`, по 100 раз, нагрузка 15–18. Проба: 1,2 / 8 / 54 мс |
| То же, отладка | 3 / 11 / 81 мс p50 | `REC examples` |
| Главный поток не опаздывает | Поток, который просыпается каждую миллисекунду: без воспроизведения p99 опоздания 0,51–0,57 мс, наибольшее 0,53–0,87 мс; во время 20 воспроизведений `acme.no-console` подряд — 0,52–0,57 и 0,53–0,76 мс (три круга). Главный поток приложения только находит проект и отдаёт `Pending`: воспроизведение идёт на потоке `plugin tests` и потоках хоста `sibling` | `cargo test --release … measure_the_lateness… -- --ignored --nocapture` |
| Без ворот `during` | `acme.todo` — ложное `other-answer` в 7 из 10 прогонов теста (по 30 воспроизведений) | Петля прогонов до правки |
| С воротами | 0 расхождений: 10 кругов × 3 примера × 2 × 30 воспроизведений, затем 5 кругов после последней правки хода | Петли прогонов `REC replay::` |

## 5. Тесты и проверка возвратом ошибки

Каждая мутация — правка кода, прогон тестов, которые должны её поймать, возврат файла из копии с новым временем изменения (`scratchpad/mut/run.py`, `mutations.json`). Пойманы все 28; две с первого раза не ловились — тесты усилены, мутации прогнаны снова.

| Мутация | Тест | Что он говорит |
| --- | --- | --- |
| Мост воспроизведения не отвечает из записи (`Hook::Off`) | `examples::hello`, `nothing`, `untrusted::…by_hand` | `assertion left == right` с расхождениями |
| Ворота не держат | `answers::ag11_calls_that_ran_at_once…` | расхождение `count after a wait`: `0` вместо `1` |
| Запись без `during` | то же | `left: Null, right: [[1, 0]]` |
| Аргументы всегда равны | `differences::ag11_other_arguments…` | разница списков видов |
| Нет `extra-call` / `missing-call` / `out-of-order` | `ag11_an_extra_call` / `ag11_a_missing_call`, `ag11_a_call_after…` / `ag11_a_call_out_of_order` | разница списков видов |
| Ответ входа не сравнивается | `ag11_another_answer` | разница списков видов |
| Нет остановки на `call.timeout`/ловушке | `ag11_pl16_*` | разница списков видов |
| Строки вызовов служб не находятся | `ag11_other_arguments…` | `a line` |
| Удержанное всегда сравнимо | `answers::ag11_ag10_…`, `nothing` | разница видов |
| Вход не обрывается на `cancelled` | `answers::ag11_unanswered_and_cancelled…` | **сначала не ловилась**: обрываемый вход был последним, ожидание предела ничего не меняло; добавлен вход после него — теперь `stopped … call.timeout` |
| Нет поздних `missing-call` по концу | `ag11_a_call_after…` | разница видов |
| Любой формат | `untrusted::…another_version` | `refused`: `Ok` вместо отказа |
| Значения не проверяются по типам | `untrusted::…damaged…` | то же |
| Предел файла ×4 (`LONGEST_FILE`) | `untrusted::ag11_a_huge…` | **сначала не ловилась**: проверок две, и тест брал размер из той же константы; размер в тесте — число 8 МиБ + 1 |
| Ссылки читаются | `untrusted::…link…` | `left: "recording.invalid", right: "recording.outside"` |
| Нет предела 32 записей | `untrusted::ag11_no_recording…` | `recording.not-found` вместо `too-many` |
| Срок не останавливает | `untrusted::ag11_rel1_the_replay_stops…` | `the replay did not end 30 s after its deadline` |
| Нет защиты от несогласованной записи | `untrusted::…does_not_agree…` | `stopped` по сроку |
| Любая младшая версия контракта | `LIB ag11_a_recording_of_the_same_minor…` | `assertion failed` |
| `recording.stop` без `change` | `APP replay::ag11_ag3_ag4_…` | `the change of the agent` |
| Нет уведомления Run Plugin Tests | `APP replay::ag11_ui1_…` | `not done in time: no recordings` |
| Остановка человеком — не его сохранение | `APP replay::ag4_…` | `paths` коммита агента с файлом записи |
| Ответ метода без расхождений | `APP replay::ag11_ag3_ag4_…` | разница длины списка |
| Метод всегда `passed: true` | `APP replay::ag11_ag1_…three_faces` | `left: true`, ответ трёх лиц |
| Пустая запись отвергается | `REC answers::ag11_a_recording_without_calls_passes` | `recording.invalid` |
| `Places::show` без границ имени | `LIB ag9_paths_are_names_of_places` | `/w/home/me/projectED` |

Не покрыто отдельным тестом с мутацией: метка конца вызова в записи (`ended` из `serve`) — она убирает гонку «ответ ещё не дошёл до записи», которую видно только под нагрузкой; её защищают примеры (`during` вида `[[k, len]]` давал ложные расхождения в 2 из 10 прогонов `acme.no-console`).

## 6. QA-1

- Прогон `ci.sh` до слияния: шаги до «tests» прошли; в «tests» упали три теста `agent_changes::*` шага 6: два — `Operation not permitted` при записи файла (разовый отказ агента защиты, `0046`), один — `ag4_a_freeze_of_the_person_is_theirs` (замороженные файлы в коммите агента); все три отдельно прошли.
- Перед первым коммитом (`896b8dc`): второй прогон — сценарию этапа 1 не хватало одной группы `ways!` (новая команда, 520 пар) — добавлена; третий — все шаги до «tests» прошли, в «tests» 2622 из 2623, упал `plugin-host::lifecycle freeze::pl21_the_bytecode_is_made_again_when_the_cache_is_lost` (`kept again: 0`, кэш байткода — мой код его не трогает; отдельно прошёл); шаги после «tests» прогнаны отдельно тем же `ci.sh` без первых пяти — все прошли (после того как модуль тестов `replay` закрыт признаком `builtin-plugins`, как `recording`).
- После слияния `main` (`6670363`, шаги 4 и 5): тест шага 4 `reading::ag1_ag7_every_method_answers_as_its_schema_and_its_example_say` требует вызова каждого отвечающего метода — добавлен вызов `plugins.test`, и он нашёл настоящую ошибку: запись плагина, который за запись не проснулся, пустая, а чтение её отвергало (исправлено, тест хоста добавлен). Последний прогон `sh scripts/ci.sh` — **все шаги прошли, 2885 тестов, 16 пропущено**, `cargo deny` чист.
- Плавающие тесты, которые я видел: `recording::ag9_ui1_a_person_records_a_plugin_and_sees_it` шага 7 — 2 из 25 прогонов: тест смотрел файл записи, когда пометка окна уже снята, а поток ещё пишет файл; ожидание исправлено (раздел 1). Ещё 2 раза под нагрузкой 15–28 тот же тест падал на `call.timeout` команды записываемого плагина (5 с ожидания новой версии); в 25 прогонах при нагрузке ~5 со снимком потоков не повторилось — причину не нашёл.

## 7. Что нужно следующим шагам

| Шаг | Что готово | Чего не хватает |
| --- | --- | --- |
| 9. Документация | `plugins.test` в `methods.md` с местом и видами; `GUIDE.md` — формат с `during` и абзац о воспроизведении; коды в `errors::ABOUT` | Страница для агента «как превратить запись в тест»: подставить значение на место метки, поправить `expected`, вписать новый вызов — на примере `acme.hello`; таблица видов расхождений с примерами; что тест не исполняет код окон и не видит вызовов, сделанных после ответа (QuickJS) |
| 10. Приёмка | Метод через три лица, команда, изменение агента | Независимая проверка обхода: записи руками против ворот `during`, против `places` (метка `$PROJECT` в данных), против размера ответа метода |
| Этап 6 (AG-14) | Формат и сравнение не знают QuickJS: функции и значения — из WIT, ошибки движка — по коду, исключение — по коду и текстам; ход по `during` — по номерам вызовов служб; `Replays` принимает любой `Code` | «Rust-версия активна, только когда проходит все записи»: `Tested::passed` на `Code` Rust-гостя; сравнение «сбой по классу» (`plugin.exception` против `plugin.trap`), мягкий `activate`, `Math.random` — раздел 8 пробы; вызовы `late` у Rust-гостя будут чаще |

## 8. Что не сделано и не проверено

- Отмена `plugins.test` агентом (`rpc.cancel`) — не проверена тестом; путь тот же, что у срока (канал остановки), срок проверен.
- Плагин проекта через `plugins.test` — разрешён, не проверен тестом приложения.
- Процессы, терминал, языковой сервер плагина при воспроизведении — функции отвечают из записи тем же кодом генератора, настоящим плагином не проверялись.
- Плавающее `call.timeout` теста шага 7 под нагрузкой — причина не найдена (раздел 6).
- Числа — под нагрузкой соседних станций.

## 9. Вопросы владельцу

| № | Вопрос | Рекомендация |
| --- | --- | --- |
| 1 | Поле `during` в записи — правка формата без новой версии (необязательное поле; старые записи идут строго по одному) | Принять |
| 2 | `not-comparable` не валит тест: расхождение во входе, где плагин получил метку, не считается ошибкой плагина | Принять; агент проверяет такой вход, подставив значение |
| 3 | Run Plugin Tests не в `PERSON_ONLY_COMMANDS` | Принять: ничего не меняет и не выдаёт, агенту открыт метод |
| 4 | `recording.stop` агента без `git` отвечает ошибкой репозитория, запись продолжается | Принять сейчас (как остальные методы действия); backlog — останавливать и тогда |
| 5 | Тест замороженного плагина воспроизводит снимок, не черновик | Принять; параметр «черновик» — backlog |
| 6 | Пределы при воспроизведении — живые, по стенным часам: под нагрузкой — ложный `stopped` | Принять как границу; режим пределов по времени процессора — backlog |
