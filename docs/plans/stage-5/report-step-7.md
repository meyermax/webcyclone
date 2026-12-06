# Этап 5, шаг 7: запись вызовов плагина

Дата: 2026-12-06. Ветка `s5-recording`, начата на `4f50433` (`main`). Требования: AG-9, AG-10, AG-6, SEC-1, PL-16, AR-1, AR-2, AR-4, UI-1, QA-1, QA-2. Решения — `docs/decisions/0095-recording.md`. Машина: Mac16,8, macOS 26.2, Rust 1.100.0; рядом работали другие станции.

## Вывод

Запись сделана в продукте там, где её советовала проба: в сгенерированной пересылке хоста, тем же циклом генератора, что проверка разрешений, — вход до проверки, ответ после, отказ тоже; вызов службы привязан к `calls.current` экземпляра. Сеанс начинается с перезагрузки плагина и входа `activate`, перезагрузка тем же кодом и новый экземпляр после ловушки — вход `reload` (`after` — что кончило прежний), смена кода и смена разрешений кончают запись. Показания часов WASI и зерно `wasi:random` в записи; источник часов у экземпляра подменяемый (`PluginHost::plugin_with_clock`) — для шага 8. AG-10: классы функций — данные рядом с WIT, сверяемые генератором; секреты, буфер, ввод человека в окно плагина (подсказка и форма) удерживаются, файл вне проекта — длина и HMAC с ключом установки, всё — везде, куда ушло, включая байты; пределы 256 КиБ и 4 МиБ. Человек включает запись из Find Action и окна Plugins, видит уведомление со Stop, пометку в строке окна и файл по концу; агент — методами `recording.start/stop/list`. Три примера SDK записаны настоящим хостом: за минуту работы (сценарии пробы) `acme.hello` — 13,5 КБ, `acme.todo` — 46 КБ, `acme.no-console` — 786 КБ (gzip 0,8 / 2,9 / 12,5 КБ). Выключенная запись: задержка команды и вызова службы против копии `main` неотличима в шуме (раздел 4); включённая добавляет 0,08–0,11 мкс к вызову службы; набор в окне без фокуса с записью `acme.no-console` — p99 7,6–8,0 мс против 7,4–8,3 мс без неё. Все новые тесты проверены возвратом ошибки: 31 мутация, все пойманы.

## 1. Правки контракта, ядра и общих файлов

| Что | Правка |
| --- | --- |
| Контракт (WIT) | `plugins.wit` (служба только встроенным): функции `start-recording`, `stop-recording`, поле `plugin-summary.recording`. Версия 0.4.0 не менялась (как на шаге 11 этапа 4), `CHANGELOG.md` — раздел «Добавлено в 0.4.0 на этапе 5». Выходы генератора и модуль-движок пересобраны (`update-plugin-api.sh`, `build-plugin-engine.sh`) |
| Данные рядом с WIT | `crates/plugin_api/recording-classes.txt` — класс AG-10 каждой из 98 функций; читает только генератор |
| Генератор | `bindgen/tests/bindings/bridge.rs` — запись в каждой функции службы и обработчика; новый `bindgen/tests/bindings/recording.rs` → `crates/plugin_host/src/recording/generated.rs`; тесты генератора в `bindgen/tests/bindings/main.rs` |
| Ядро | `core::ErrorCode`: `recording.invalid-name`, `.exists`, `.unwritable` (231 код); `PERMISSION_RULES` — две функции `BuiltInOnly` (68); `PERSON_ONLY_COMMANDS` — `plugins.record`, `plugins.stop-recording` (15); `NotConnected` — две функции |
| `control_api` | `Effect::Recording` — путь `plugins/<plugin>/recordings/`; `recording.start` — `Act(PluginCode)`; тексты и коды ошибок трёх методов; `errors::ABOUT` — три кода; `NOT_YET` — без шага 7; **`API_VERSION` 0.1.0 → 0.2.0** (смена вида `recording.start` — изменение формы по отметке); `methods.stamp`, `docs/agent/methods.md` — скриптом |
| `plugin_host` | Модуль `recording` (запись, формат, отметки, места, часы); `instance.rs` — состояние записи экземпляра, вход `activate`, `reload` после ловушки, часы; `lifecycle` — включение, конец, причины, события конца, наблюдатели не смотрят в `recordings/`; `PluginStatus.recording` |
| Приложение | `control/recording.rs` (обработчики), `recordings.rs` (уведомления), `plugin.rs` (три уведомления приложения), `plugins_service.rs`, `application.rs` (+9 строк), `locales/en.toml`, `lib.rs` (+1 строка); пример `benchmark_without_focus` — `--record <плагин>` |
| Встроенный плагин Plugins | Действия Record Plugin Calls, Stop Recording Plugin Calls; пометка в строке; тексты |
| Общие файлы | `Cargo.lock` — две строки (рёбра `serde_json` у `plugin_host`, `tempfile` у `bindgen`); `crates/app/src/application.rs` — +9 строк; `docs/backlog.md` — строки в конце. `Cargo.toml` корня, `deny.toml`, `scripts/ci.sh`, `architecture.rs` не тронуты |
| Справочник | `crates/plugin_api/GUIDE.md` — раздел «Запись вызовов плагина», строки правил двух функций |

Новых зависимостей нет: `serde_json` (с `preserve_order`) и `tempfile` уже в дереве и в `[workspace.dependencies]`. `sh scripts/ci.sh`, шаг «dependency policy»: `advisories ok, bans ok, licenses ok, sources ok`.

## 2. Требования и пункты задания

Команды: `PH` — `cargo test -p webcyclone-plugin-host --locked`, `REC` — его тест `--test recording`, `BIND` — `cargo test -p webcyclone-plugin-api-bindgen --locked --test bindings`, `APP` — `cargo nextest run -p webcyclone-app`.

| Требование, пункт | Чем проверено | Итог |
| --- | --- | --- |
| 1. Запись в пересылке, вход до проверки, ответ после, отказ | `PH --lib recording::tests::ag9_every_function_of_the_contract_is_recorded` (каждая из 68 служб и 30 обработчиков в записи, отказов проверки ≥ 30, у каждой службы есть ответ); `REC entries::ag9_a_refused_call_is_recorded_with_its_error` (отказ `documents.read` — `permissions.not-granted`; ответ `documents.text`, у которого проверка забрала текст, — `null`, текста в файле нет) | Проходят |
| 1. Привязка к `calls.current` | Вход ставится в `serve` при начале вызова; `REC entries::*` — порядок входов; вызовы служб в записях трёх примеров — под своими входами | Проходят |
| 1. Выключенная запись — одна проверка | По устройству: `State::record`/`Bridge::record` — `Option`, аргументы — замыкание; числа — раздел 4 | Неотличимо от `main` (раздел 4) |
| 1. Набор в редакторе с записью (метод `0083`) | Раздел 4 | p99 7,6–8,0 мс с записью, 7,4–8,3 без (раздел 4) |
| 2. Полнота по WIT | Класс без функции и функция без класса останавливают генерацию: `BIND ag10_a_new_function_without_a_class_stops_the_generation`, `ag10_a_class_of_a_function_the_contract_does_not_have_stops_the_generation`, `ag10_a_class_that_keeps_something_out_names_what_and_where`; продукт: `PH --lib recording::functions::tests::ag9_ag10_every_function_of_the_bridge_has_a_class`; запись каждой функции — тест п. 1; свежесть — `BIND ar2_ag9_ag10_the_values_of_a_recording_match_the_wit_files` | Проходят |
| 3. Формат | `REC entries::ag9_a_recording_starts_with_a_new_instance_and_the_entry_activate` (заголовок, `activate`, строки), `ag9_a_reload_with_the_same_code_is_the_entry_reload`, `ag9_a_new_instance_after_a_trap_is_the_entry_reload_with_what_ended_the_one_before`, `ag9_a_change_of_the_code_ends_the_recording_and_keeps_it`, `ag9_a_change_of_what_the_plugin_may_do_ends_the_recording`, `ag9_absolute_paths_are_names_of_places`, `ag9_the_arguments_of_a_call_are_the_values_of_the_sdk`; чтение обратно в типы контракта — `PH --lib recording::tests::ag9_ag11_a_recording_reads_back_into_the_types_of_the_contract` (аргументы и ответ каждого вызова каждой функции читаются в типы и пишутся тем же JSON) | Проходят |
| 4. Часы и случайные байты | `PH --lib recording::tests::ag11_an_instance_reads_the_time_and_its_random_bytes_from_its_clock` (подменённый источник: `Date.now()`, `performance.now()`, `Math.random()` те же в двух экземплярах, другое зерно — другое число; без источника — время системы); `ag9_the_readings_of_the_clocks_and_the_seed_are_in_the_recording` (показание стенных часов в записи — ровно то, что плагин прочёл; зерно в заголовке; `Math.random` двух экземпляров записи совпадает) | Проходят |
| 5. AG-10 | `REC kept_out::*` (8 тестов): секрет везде, куда ушёл (уведомление, хранилище, сообщение исключения); секрет, заданный плагином; буфер обмена прочитанный и записанный; файл вне проекта — длина и HMAC ключом из каталога данных (ключа нет ни в записи, ни в папке настроек), строки заменены; ввод в подсказку плагина; текст длиннее 256 КиБ; запись больше 4 МиБ кончается сама (и из крупных значений, и из многих мелких вызовов — модульный `ag10_a_recording_of_many_small_calls_is_full_at_the_size_of_its_file`); попытки вынести секрет; копия секрета до записи. Модульные: `PH --lib recording::marks::tests::*` (классы, форма, длинный текст, HMAC по RFC 4231) | Проходят |
| 5. Чем пробовал вынести секрет | Ключ хранилища, путь `documents.read` вне проекта, байты `processes.write` с неюникодным байтом (base64), сообщение брошенного `ApiError` — **пойманы**. Обратный порядок, верхний регистр, секрет, разрезанный на две части, первые 4 знака, копия, сохранённая до записи, — **не пойманы**: тесты `ag10_ways_out_of_a_secret_are_tried`, `ag10_a_secret_is_withheld_wherever_it_goes`, `ag10_a_copy_of_a_secret_kept_before_the_recording_is_not_caught` утверждают это явно; `GUIDE.md`, раздел «Запись вызовов плагина», называет | Проходят |
| 6. Место, имя, не перезаписывать, фон | `PH --lib recording::file::tests::*` (имя как имя файла — каждая причина, `create_new` и `<имя>-2`, ключ, время); `REC entries::ag9_a_name_is_checked_and_a_recording_is_never_written_over`, `ag9_recordings_are_listed_and_are_not_a_change_of_the_plugin` (наблюдатель не перечитывает плагин), `ag9_a_plugin_of_the_project_keeps_its_recordings_in_its_folder`, `ag9_a_recording_ends_when_the_plugin_or_the_project_goes`; запись — на потоке `plugin recording` | Проходят |
| 6. Включение перезагружает плагин | `REC entries::ag9_a_recording_starts_with_a_new_instance_and_the_entry_activate` (перезагрузок больше, счётчик плагина начинается заново) | Проходит |
| 7. Методы | `APP recording::ag9_ag1_an_agent_records_a_plugin_with_the_methods` (старт, повтор — `already-on`, список с идущей записью без `ended`, стоп с именем, вызовами, байтами и `ended`, повторный стоп — `not-on`, встроенный — `plugin.built-in`, неизвестный — `plugin.not-found`, имя — `invalid-name`, занятое имя — `exists`); `ag1_ag7_a_method_has_a_handler_exactly_when_it_does_not_wait` (обработчики и `NOT_YET`); `cargo test -p webcyclone-control-api` (отметка форм с версией 0.2.0, коды в справочнике ошибок) | Проходят |
| 7. Человек | `APP recording::ag9_ui1_a_person_records_a_plugin_and_sees_it` (Find Action → уведомление со Stop и словами про агента → Stop без плагина → уведомление с файлом); `cargo test -p webcyclone-app --test builtin plugins::ag9_the_window_records_a_plugin_and_stops_it` (действия, список Record, пометка строки, Stop одного без списка, со списком при двух); `keymap`, `scenario` (группа 70), `startup` — пройдены | Проходят |
| 8. Три примера SDK настоящим хостом | `REC examples::*` — раздел 4 | Проходят |
| QA-1 | `sh scripts/ci.sh` после слияния `main` (не двигался с `4f50433`) — все шаги прошли, 2643 теста, 12 пропущено, `cargo deny` чист. Прогоны до него: шаг `format` дважды (новые тесты не отформатированы — `cargo fmt`), один раз шаг `tests` — `Operation not permitted` при записи объектного файла в `target` (разовый отказ агента защиты, `0046`), повтор без изменений прошёл | Проходит |
| QA-2 | Каждый новый тест проверен возвратом ошибки — раздел 5 | 31 из 31 |

## 3. Формат: настоящая запись `acme.hello`

Первые входы записи минуты работы `acme.hello` (`cargo test -p webcyclone-plugin-host --test recording examples`, файл `target/tmp/acme.hello.minute.json`):

```json
{
  "format": "webcyclone-recording/1",
  "api": "0.4.0",
  "plugin": "acme.hello",
  "version": "1.0.0",
  "name": "minute",
  "project": ".tmpryLOkO",
  "ended": "2026-12-06T10:11:00Z",
  "granted": [],
  "seed": "cbb2ef678b7f8e1d10c97b739e6ac9f4bbeeab847f038a4774afeaf19c53d59b",
  "calls": [
    {
      "call": "activate",
      "time": [["monotonic",3544500]],
      "host": [],
      "answer": {"ok":null}
    },
    {
      "call": "command-handler.run",
      "args": {"command":"acme.hello.greet","args":[]},
      "host": [
        {"fn":"settings.get","args":{"key":"acme.hello.name"},"answer":{"ok":{"tag":"text","val":"world"}}},
        {"fn":"storage.get","args":{"store":"global","key":"greetings"},"answer":{"ok":null}},
        {"fn":"storage.set","args":{"store":"global","key":"greetings","value":"1"},"answer":{"ok":null}},
        {"fn":"notifications.show","args":{"notification":"acme.hello.greeting","arguments":[{"name":"name","value":"world"},{"name":"count","value":"1"}]},"answer":{"ok":null}}
      ],
      "answer": {"ok":null}
    }
  ]
}
```

| Поле | Что |
| --- | --- |
| `format`, `api` | Версия формата и контракта |
| `plugin`, `version`, `name` | Плагин, его версия из манифеста, имя записи (= имя файла) |
| `project` | Имя каталога проекта, не путь |
| `ended` | Конец, UTC, RFC 3339 |
| `granted` | Выданное строками `core::Permission`; места — именами (`files.read:~/notes`) |
| `seed` | 32 байта, которые `wasi:random` повторяет каждому экземпляру записи, hex |
| `calls[].call` | Функция обработчика, `activate` или `reload` (с `after`, если прежний экземпляр кончила ловушка или предел) |
| `args` | Аргументы по именам параметров SDK |
| `time` | Показания часов WASI кодом этого вызова: `wall` — мкс с 1970, `monotonic` — нс |
| `host[]` | Вызовы служб по порядку, по одному на строку: `fn`, `args`, `answer`; `concurrent` — начат, пока другая ждущая служба вызова не ответила; `late` — сделан кодом вызова после его ответа |
| `answer` | `{ "ok" }`, `{ "error" }`, `{ "cancelled": true }` (ядро перестало ждать), `{ "unanswered": true }` (шёл, когда запись кончилась) |
| Метки | `⟨secret N⟩`, `⟨clipboard N⟩`, `⟨typed N⟩`, `⟨outside N: L characters, hmac H⟩`, `⟨outside N, line K⟩`, `⟨text N: L characters, hmac H⟩`, `⟨bytes with secret N⟩` |
| Пути | `$PROJECT`, `$PLUGIN`, `$DATA`, `~` |

## 4. Числа

Нагрузка машины в замерах — 15–40 (рядом работали другие станции): числа — порядок, не порог.

**Выключенная запись против `main`.** Одна и та же программа (scratchpad, `bench-src/main.rs`) на копии `main` (`git archive main`) и на копии ветки, выпускная сборка, по очереди: команда туда и обратно (3000 раз) и вызов службы из кода плагина (1000 `documents.openDocuments()` в команде минус пустая команда, 500 раз). Два прогона по три круга, нагрузка ≈ 38:

| | Команда p50 | Команда p99 | Вызов службы |
| --- | --- | --- | --- |
| `main` | 19,0–24,5 мкс | 183–378 мкс | 322–692 нс |
| Ветка, запись выключена | 12,5–23,9 мкс | 133–442 мкс | 299–661 нс |

Разница меньше разброса кругов одной сборки. По устройству выключенная запись — проверка `Option` в состоянии экземпляра (служба) и в плагине (обработчик), аргументы не строятся.

**Включённая запись.** `cargo test --release -p webcyclone-plugin-host --lib recording::tests::measure -- --ignored --nocapture`, по 30 записей на круг (4 МиБ — предел одной), нагрузка ≈ 29:

| | Команда p50 | Команда p99 | Вызов службы |
| --- | --- | --- | --- |
| Без записи | 31,0 / 25,6 мкс | 116,5 / 103,6 мкс | 278 / 260 нс |
| С записью | 26,5 / 29,3 мкс | 110,2 / 123,4 мкс | 354 / 365 нс |

Цена — около 0,1 мкс на вызов службы (JSON аргументов и ответа, замок записи); команда — в шуме. Проба на обёртке мерила 0,6–0,8 мкс.

**Набор в редакторе** (метод `0083`: `crates/app/examples/benchmark_without_focus`, окно без фокуса, `-NSAppSleepDisabled YES`, каталог `config-examples` файлов `webcyclone-app-benchmark --fixture`, `package-00/medium.ts` — 5000 строк; новый ключ примера `--record <плагин>` включает запись после регистрации плагина и печатает файл в конце). `acme.no-console` отвечает на каждое нажатие разметкой и диагностикой всего файла: **около 40 КБ записи на нажатие**, предел 4 МиБ — после ~90 нажатий. Поэтому прогоны по 90 нажатий, по очереди без записи и с ней, нагрузка 23–30:

| | p50 | p95 | p99 (≈ наибольшее из 90) |
| --- | --- | --- | --- |
| Без записи | 4,31 / 4,42 / 4,68 мс | 4,67 / 4,72 / 5,42 мс | 7,43 / 7,97 / 8,31 мс |
| С записью | 4,60 / 4,27 / 4,69 мс | 4,92 / 4,65 / 6,10 мс | 7,96 / 7,57 / 13,55 мс |

В первых двух прогонах с записью она шла все 90 нажатий (91 вход, 3,57 МБ); в третьем заполнилась и кончилась посреди набора — в нём наибольшее 13,55 мс (под нагрузкой 30; поток записи пишет 4 МиБ рядом). Прогоны по 500 нажатий: без записи p99 4,36 и 4,49 мс, с записью 4,46 мс — запись кончилась на 94-м событии (3,74 МБ), дальше набор шёл без неё. Время нажатия — до кадра редактора: плагин отвечает асинхронно (AR-4), запись — на его потоках.

**Размеры за минуту работы** (сценарии пробы, `REC examples -- --nocapture`, отладочная сборка):

| Пример | Байт | gzip | Входов | Вызовов служб | Больше всего |
| --- | --- | --- | --- | --- | --- |
| `acme.hello` | 13 535 | 784 | 22 | 80 | `notifications.show`, `settings.get`, `storage.set` |
| `acme.todo` | 45 898 (46 758 в другом прогоне) | 2 948 | 66 | 197 | `settings.get`, `status-bar.update`, `documents.language-of` |
| `acme.no-console` | 785 532 (824 813) | 12 527 | 303 | 900 | `decorations.set` 442 КБ, `diagnostics.publish` 243 КБ |

Число событий набора, дошедших до плагина, зависит от прогона — отсюда разница размеров. Проба: 13 / 54 / 874 КБ.

**Предел.** Запись из 17 команд по 250 000 знаков — 4 316 537 Б файла; из 62 команд по 1000 мелких вызовов — 4 010 276 Б (тесты `ag10_a_long_text_is_a_mark_and_a_full_recording_ends_on_its_own`, `ag10_a_recording_of_many_small_calls_is_full_at_the_size_of_its_file`). Счётчик предела оценивает файл: значения, имена функций и ключи строк.

## 5. Тесты и проверка возвратом ошибки

Каждая мутация вносит ошибку, запускает тесты, которые должны её поймать, и возвращает файл с новым временем изменения (скрипт в scratchpad, `mut/run.py`). Все 31 пойманы с понятным сообщением; шесть с первого раза ловились, но с неясным сообщением или вовсе не ловились — тесты и сообщения исправлены и эти мутации прогнаны снова.

| Мутация | Тест | Что он говорит |
| --- | --- | --- |
| Пересылка не пишет `documents.text` | `ag9_every_function_of_the_contract_is_recorded` | `AG-9: not recorded: ["documents.text"]` |
| Пересылка не пишет `command-handler.run` | то же | `AG-9: not recorded: ["command-handler.run"]` |
| Строка класса `secrets.delete` убрана | `ar2_ag9_ag10_the_values_of_a_recording_match_the_wit_files` | `AG-10: functions of the contract without a class … ["secrets.delete"]` |
| Сверка классов выключена | `ag10_a_new_function_without_a_class_stops_the_generation` | `AG-10: secrets.peek has no class in crates/plugin_api/recording-classes.txt` (сначала — паника `no entry found for key`; генератор теперь говорит прямо) |
| Замена во всей записи выключена | `ag10_a_secret_is_withheld_wherever_it_goes` | `the secret is in the recording: …` |
| Ввод в подсказку не удерживается | `ag10_what_a_person_types_into_a_window_of_the_plugin_is_withheld` | текст записи с `correct-horse` |
| Длинный текст не отмечается | `ag10_a_long_text_is_a_mark_and_a_full_recording_ends_on_its_own` | место утверждения о метке |
| Запись не бывает полной | то же | `the recording did not end` |
| Байты не проверяются на удержанное | `ag10_ways_out_of_a_secret_are_tried` | `right: "⟨bytes with secret 1⟩"` |
| Файл вне проекта не отмечается | `ag10_a_file_outside_of_the_project_is_a_length_and_a_keyed_fingerprint` | `private note in: …` |
| Смена кода не кончает запись | `ag9_a_change_of_the_code_ends_the_recording_and_keeps_it` | `no recording ended in 30 s` (сначала — `neither a result nor an error` ожидания ядра) |
| Нет `reload` после ловушки | `ag9_a_new_instance_after_a_trap_is_the_entry_reload_with_what_ended_the_one_before` | разница списков входов |
| Нет входа `activate` | `ag9_a_recording_starts_with_a_new_instance_and_the_entry_activate` | разница списков входов |
| Файл записи перезаписывается | `ag9_a_recording_is_never_written_over` | `the recording that is there is kept` |
| Имя с точкой принято | `ag9_the_name_of_a_recording_is_a_name_of_a_file` | `"../plugin": …` |
| Наблюдатель глобальных плагинов смотрит в `recordings/` | `ag9_recordings_are_listed_and_are_not_a_change_of_the_plugin` | `the folder of the plugin is not read again` |
| Наблюдатель проекта смотрит в `recordings/` | `ag9_a_plugin_of_the_project_keeps_its_recordings_in_its_folder` | то же |
| Подменённые часы не ставятся | `ag11_an_instance_reads_the_time_and_its_random_bytes_from_its_clock` | `the time of the clock, not of the system: …` |
| Зерно записи не повторяется | `ag9_the_readings_of_the_clocks_and_the_seed_are_in_the_recording` | `the seed of the recording, repeated` |
| Показания часов не пишутся | то же | `the wall clock` |
| Отказ проверки не пишется | `ag9_a_refused_call_is_recorded_with_its_error` | `right: "permissions.not-granted"` |
| Пути не заменяются именами мест | `ag9_absolute_paths_are_names_of_places` | `the path of this machine is in the recording` (сначала не ловилось: в записях тестов не было абсолютных путей — тест добавлен) |
| Stop без плагина не находит единственный | `ag9_the_window_records_a_plugin_and_stops_it` | `the one being recorded` |
| Нет пометки в строке окна | то же | место утверждения о строке |
| Уведомление не показывается | `ag9_ui1_a_person_records_a_plugin_and_sees_it` | `not done in time: told` |
| API не отказывает встроенному | `ag9_ag1_an_agent_records_a_plugin_with_the_methods` | `right: "plugin.built-in"` |
| Смена разрешений не кончает запись | `ag9_a_change_of_what_the_plugin_may_do_ends_the_recording` | `no recording ended in 30 s` |
| Поля формы не удерживаются | `ag10_a_form_names_the_typed_arguments_of_its_button` | место утверждения |
| `null` не читается обратно | `ag9_ag11_a_recording_reads_back_into_the_types_of_the_contract` | `"documents.active: answer: null"` и др. |
| HMAC с ошибкой | `ag10_the_fingerprint_is_hmac_sha256` | `right: "5bdcc146…"` |
| Предел не считает ключи и имена строк файла | `ag10_a_recording_of_many_small_calls_is_full_at_the_size_of_its_file` | `the recording of 200 commands of 1000 calls is not full` |

Тесты, перенесённые из пробы: запись каждой функции, классы AG-10 (3), байты, секрет везде, секрет плагина, буфер, файл вне проекта, отказ — в записи (в пробе — «не в записи ниже проверки»), ответ, обрезанный проверкой, верхний уровень модуля — `activate`, абсолютные пути, перезагрузка — `reload`, три примера. Тесты воспроизведения и сравнения пробы (`divergences.rs`, `awkward.rs` с `passes`) — шагу 8: воспроизведения на этом шаге нет.

## 6. Что нужно следующим шагам

| Шаг | Что готово | Чего не хватает |
| --- | --- | --- |
| 8. Воспроизведение | Формат и его чтение: `FromJson` каждого типа контракта и `read_back` в `recording/generated.rs`, тест чтения обратно; таблица `FUNCTIONS` (обработчик ли, `async`, параметры по порядку, класс); `PluginHost::plugin_with_clock` и `recording::Clock` — источник часов и байтов экземпляра; `recording::list`, `recording_file`; `reload` с `after`; `unanswered` и `cancelled` в ответах | **Режим моста «ответ из записи, без проверок и служб»**: в генераторе моста (`bridge.rs`) хук сейчас `self.record(name, args) -> Option<Begun>`; для воспроизведения он возвращает перечисление `Record(Begun) / Answer(Json)`, и ветка `Answer` читает ответ типом функции (`FromJson`) и возвращает его до проверки и службы — около 20 строк генератора, по ветке на вид функции (синхронная, `async` с ошибкой, без ошибки, без ответа). Вызов обработчика с аргументами записи — `dispatch`, как в пробе (`codegen.rs`, `write_dispatch`): генератор записи пишет его рядом с `read_back`. Отдельный `PluginHost` с теми же пределами (проба, вопрос 5). Правило `Ordered`, остановка на новом `call.timeout`, расхождения раздела 5 пробы. Ответ `unanswered` воспроизводить как вызов без сравнения ответа |
| 8. Метод `plugins.test` | `recording.list` отдаёт имена; `recording.not-found`, `recording.none` в ядре | Чтение файла по имени через `recording_file` |
| 6. Репозиторий | `Effect::Recording` — путь `plugins/<plugin>/recordings/`; `recording.stop` отвечает `change: None` | Коммит файла записи как изменение агента, если запись начал агент; запись, кончившаяся сама, пишет файл без метода (backlog) |
| 9. Документация | `GUIDE.md`, раздел «Запись вызовов плагина»; тексты методов `recording.*` в `docs/agent/methods.md`; коды в `errors::ABOUT` | Страница для агента «как превратить запись в тест» с этим примером `acme.hello`; метки и что не ловится |
| 10. Приёмка | Проверка утечек в записи — тесты `kept_out` | Независимая проверка обхода AG-10: другие пути выноса (`commands.execute` чужой команды с секретом в аргументах, хранилище проекта) |
| Этап 6 | Формат без QuickJS (кроме текстов `plugin.exception`) | Раздел 8 отчёта пробы: сбой по классу, мягкий `activate`, `Math.random` не сравним |

## 7. Что не сделано и не проверено

- Воспроизведение, сравнение, `plugins.test` — шаг 8, не делались.
- Запись при завершении приложения: файл пишется на потоке при закрытии проекта; успевает ли он до конца процесса — не проверено (backlog).
- Запись процессов, терминала, загрузок, языкового сервера плагина настоящим плагином — не проверялась (их функции записываются тестом всех функций с пустыми аргументами).
- Вызов службы, сделанный микрозадачей QuickJS внутри чужого вызова, приписывается тому вызову: не измерено, как часто.
- Коммит записи в репозиторий конфигурации (`change` ответа `recording.stop`) — шаг 6.
- Пример ответа `app.info` в таблице называет `api_version` `0.1.0` (метод шага 3; backlog).
- Отказ API плагину проекта (`control.project-plugin`) тестом приложения не покрыт; покрыт отказ встроенному и неизвестному.
- Числа — при нагрузке соседних станций.

## 8. Вопросы владельцу

| № | Вопрос | Рекомендация |
| --- | --- | --- |
| 1 | Вопрос 4 `0091` — где лежат записи — ответа нет; сделано по рекомендации: `recordings/` в папке плагина (одно место кода — `recordings_folder`) | Принять |
| 2 | Поля формы, которые человек заполняет в окне плагина, удерживаются как ввод в подсказку (`⟨typed N⟩`) — шире буквы вопроса 6 `0091` | Принять: тот же ввод человека в окно плагина |
| 3 | `API_VERSION` 0.2.0: `recording.start` — вид `PluginCode` вместо `Recording` (он перезагружает плагин и файлов не пишет; тест таблицы требует `change` у метода, который пишет конфигурацию) | Принять; при слиянии со станциями, которые тоже поднимут версию, — следующая младшая цифра |
| 4 | Агенту — запись только глобального плагина (`control.project-plugin`), человеку — любого | Принять: файл записи плагина проекта лёг бы в репозиторий проекта |
| 5 | Копия секрета, сохранённая плагином до записи, и производные значения не ловятся | Принять как границу (справочник называет); удержание ответов хранилища плагина с разрешением `secrets` — в backlog |

## 9. Итог

- Коммиты: `615c11c` (запись, тесты, справочник, запись решения), второй — оценка предела по размеру файла с тестом, ключ `--record` примера замера, отчёт.
- Процессов, запущенных мной, не осталось (`ps` после замеров); выпускной каталог сборки замеров (5,5 ГБ в scratchpad) удалён.
- Скрипты замера и мутаций — в scratchpad сеанса (`bench-src/main.rs`, `mut/run.py`, `mut/mutations.json`), в репозиторий не входят.
