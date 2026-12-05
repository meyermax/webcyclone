# Этап 4, шаг 10: заморозка плагинов

Дата: 2026-12-05. Ветка `s4-freeze`, начата на `16c3d6a`. Машина: Mac16,8 (M4 Pro), macOS 26.2, Rust 1.100.0, wasi-sdk 34.0. Требования: PL-21, PL-2, PL-16, PL-17, AG-6, AR-4, SEC-1, SEC-2, REL-1, QA-2. Решение: `docs/decisions/0079-plugin-freeze.md`.

## 1. Правки контракта, ядра, движка и общих файлов

- **wasmtime 51.0.0 → 51.0.1** (отдельный коммит `6575d5e`, вне задачи — без него `ci.sh` не проходит ни на одной ветке): 2026-12-04 в базе RustSec опубликованы 13 уведомлений о wasmtime 51.0.0 (RUSTSEC-2026-0633…0648: порча памяти при экземпляре неэкспортированного модуля компонента, переполнение стека гостем при повторном входе с другого потока, паника хоста после деструктора ресурса и др.), шаг `cargo deny` упал с `advisories FAILED`; исправлено в патче 51.0.1 (`patched = ">= 51.0.1"`), API тот же, минимальная версия Rust та же (1.97). Правка: две строки корневого `Cargo.toml` (`wasmtime`, `wasmtime-wasi` — `=51.0.1`), `Cargo.lock` — 30 пакетов семейства wasmtime и cranelift (51.0.1, 0.138.1), других нет; `THIRD_PARTY_LICENSES.md` — 25 строк версий (`sh scripts/update-licenses.sh`). Модуль-движок и модуль преобразователя от wasmtime не зависят: байты те же. Вопрос владельцу 1.
- **Контракт (WIT `crates/plugin_api/wit`) не менялся.**
- **Мир движка** (`crates/plugin_engine/wit/engine.wit`, не контракт): подписи те же, изменены только описания `links`, `compile`, `load-bytecode`. **Движок** (`crates/plugin_engine/src/plugin.rs`): контейнер байткода — формат 2: после модулей — связи модулей, с которыми он собран, и JavaScript модулей; `load-bytecode` берёт связи из контейнера (раньше связи работали только для `load-source` и `compile`) и хранит JavaScript для мест исключений (`api-error.source` у байткода был пуст); `compile` даёт место синтаксической ошибке. Модуль пересобран `sh scripts/build-plugin-engine.sh`: `plugin-engine.wasm` SHA-256 `f1bdb076…`, отметка входов обновлена.
- **Ядро**: `core::ErrorCode` — `plugin.frozen-mismatch`, `.frozen-unsupported`, `.already-frozen`, `.not-frozen`, `.not-found`, `.freeze-failed`; `Registry::supports_api` — правило совместимости версии API, которым реестр принимает манифест (замороженный плагин проверяется им до регистрации). Новых служб нет.
- **API хоста**: `PluginHost::compile` получил параметр `links` (связи модулей); `PluginStatus` — поле `draft_differs`; `ReadManifest` — закрытое поле файла (места ошибок снимка — `frozen/plugin.toml`); `manifest::read_with_files`; `lifecycle::frozen` (публичный: `FROZEN`, `FROZEN_TOML`, `FORMAT`, `FreezeSeam`), `ProjectPlugins::freeze`, `unfreeze`, `ProcessPlugins::pretend_engine`, `between_frozen_files` (швы тестов), константы команд `FREEZE`, `UNFREEZE`, `UNFREEZE_CONFIRMED`, `PLUGINS_PLUGIN`.
- **Общие файлы**: `crates/app/tests/application/scenario.rs` — две группы `ways!` (два новых действия во всех местах: 418 пар места и действия при пределе 406); `crates/app/tests/application/third_party.rs` — тест; `keymap.rs` — Freeze Plugin и Unfreeze Plugin в `WITHOUT_SHORTCUT` (редкие действия Find Action и окна Plugins, в данных раскладок их нет); `startup.rs` — плагин `plugins` среди зарегистрированных и два его действия в сборке без встроенных плагинов (AR-1); `crates/plugin_api/GUIDE.md` — раздел «Черновик и замороженный плагин (PL-21)», строки кодов и «Кто что реализует»; `docs/backlog.md` — три строки. Кроме wasmtime выше, `Cargo.toml`, `Cargo.lock`, `crates/app/Cargo.toml`, `application.rs`, `architecture.rs`, `scripts/ci.sh`, `deny.toml` не менял.

## 2. Что сделано

| Пункт задания | Что сделано |
| --- | --- |
| 1. Заморозка | `ProjectPlugins::freeze`: новый шаг работника плагина делает версию черновика из файлов как они есть (`Lazy::fresh_draft`; её ошибка — ответ, даже когда отвечает прежняя версия); манифест с диска сверяется с зарегистрированным; байткод (`compile` со связями) — до записи; `frozen/` пишется в скрытую `.frozen-new-…` и переименовывается (`lifecycle::frozen::write`); `frozen.toml`: `format`, `id`, `version`, `api-version`, `main`, `modules`, `fingerprint`, `[permissions]` |
| 2. Загрузка замороженного | Регистрация с манифестом снимка (`frozen::read`), код — `Lazy::make_frozen`: байткод из кэша `<каталог данных>/plugin-cache/bytecode/<id>/<движок>-<отпечаток>.wcbc` (`lifecycle::bytecode`), иначе — преобразование снимка и `compile` в работнике, запись в кэш; первый вызов ждёт в пределах своего срока; байткод, который движок отверг или QuickJS не прочитал, или экземпляр упал, — пересборка один раз; модули называются путями снимка (`frozen/src/scan.ts`), связи и тексты — в контейнере движка |
| 3. Закрепление | Правка исходников и `plugin.toml` не меняет ни поведения, ни вкладов; `LoadDecision` получает манифест снимка; сверка снимка с отпечатком и `frozen.toml` с манифестом снимка, формат и версия API — `plugin.frozen-mismatch` / `.frozen-unsupported`, плагин не регистрируется, в состоянии `Failed` и `frozen`, `fix` — «разморозить, затем заморозить снова» |
| 4. Разморозка | `ProjectPlugins::unfreeze`: `frozen/` переименовывается в скрытую папку и удаляется, байткод плагина уходит из кэша, плагин перечитывается; переход убирает прежнюю версию — черновик с ошибкой даёт ошибку, замороженная не отвечает. Кэш: один файл на плагин, удаление при разморозке и удалении папки, папки без использования 30 дней — при следующей записи |
| 5. Команды и состояние | Встроенный плагин хоста `plugins` в реестре каждого проекта: Freeze Plugin, Unfreeze Plugin (необязательный `plugin`; без него — список `plugins.to-freeze`/`to-unfreeze` или уведомление «нечего»), подтверждение ядра у Unfreeze, ответ — `plugins.unfreeze-confirmed`; уведомления об успехе; тексты — `crates/plugin_host/strings/plugins/en.toml`; `PluginStatus::frozen`, `draft_differs` |
| 6. Тесты | Раздел 3, раздел 4 |
| 7. Справочник и решение | `GUIDE.md`, раздел «Черновик и замороженный плагин (PL-21)»; `docs/decisions/0079-plugin-freeze.md` |

## 3. Чем проверено

Тесты хоста — `cargo nextest run -p webcyclone-plugin-host`, файл `crates/plugin_host/tests/lifecycle/freeze.rs` (настоящие папки плагинов на TypeScript во временных каталогах, наблюдатель системы, преобразователь, движок).

| Требование или пункт | Проверка | Результат |
| --- | --- | --- |
| PL-21: заморозили — правка исходника и `plugin.toml` не меняет поведения и вкладов; разморозили — правки вступили | `freeze::pl21_a_frozen_plugin_does_not_see_edits_and_unfreezing_brings_them` | прошёл |
| PL-21: активация из байткода, плагин из двух файлов с `import` | `freeze::pl21_a_frozen_plugin_of_two_files_is_activated_from_the_bytecode_of_the_cache` (другое окно процесса, исходники удалены, файл кэша прочитан, а не переписан — тот же inode) | прошёл |
| PL-21: пересборка после «другого движка» | `freeze::pl21_the_bytecode_is_made_again_for_another_engine` (шов `pretend_engine`) | прошёл |
| PL-21: пересборка после потери кэша | `freeze::pl21_the_bytecode_is_made_again_when_the_cache_is_lost` | прошёл |
| PL-16, REL-1: испорченный файл кэша — пересборка, не падение | `freeze::pl16_rel1_a_broken_file_of_the_cache_of_bytecode_is_made_again` (байт изменён, обрезан, пуст); `bytecode::tests::pl16_a_file_of_the_cache_is_whole_and_of_its_engine_and_snapshot` | прошли |
| AG-6, PL-21: исключение замороженного называет файл и строку снимка | `freeze::ag6_pl21_an_exception_of_a_frozen_plugin_names_the_file_and_the_line_of_its_snapshot`: черновик — `src/scan.ts:5:13`, замороженный — `frozen/src/scan.ts:5:13`, та строка с `throw` | прошёл |
| PL-21: черновик с ошибкой не замораживается, сообщение с местом | `freeze::pl21_a_draft_with_an_error_is_not_frozen` (`typescript.syntax` и `plugin.exception` в `src/scan.ts`, `frozen/` не появилась) | прошёл |
| PL-21: снимок правили руками; формат и API, которых сборка не понимает | `freeze::pl21_a_snapshot_that_is_not_what_was_frozen_is_not_loaded` (правка модуля, `format = 2`, `api-version = "9.0.0"`, `version` в `frozen.toml`; затем разморозка) | прошёл |
| PL-21: оборванная заморозка (шов между файлами) | `freeze::pl21_a_freeze_that_stops_on_the_way_leaves_no_frozen_plugin` (ни между файлами, ни после обрыва нет `frozen/frozen.toml`; оставленная «упавшим процессом» скрытая папка не читается и убирается следующей заморозкой) | прошёл |
| SEC-2: замороженный плагин в недоверенном проекте не исполняется | `freeze::sec2_a_frozen_plugin_of_an_untrusted_project_does_not_run` | прошёл |
| PL-14, PL-21: запрошенное — из снимка | `freeze::pl14_pl21_a_frozen_plugin_asks_for_the_permissions_it_was_frozen_with` | прошёл |
| PL-21: разморозка с ошибкой в черновике — ошибка, замороженной версии нет | `freeze::pl21_unfrozen_with_an_error_in_its_draft_the_plugin_fails_and_the_frozen_version_is_gone` | прошёл |
| PL-21: команды Find Action, список, подтверждение, уведомления | `freeze::pl21_freeze_plugin_and_unfreeze_plugin_are_commands_of_find_action`; в приложении — `application third_party::pl21_a_plugin_frozen_from_find_action_runs_from_its_snapshot` (SEED 0, 1, 2, 3, 5, 8 — прошёл); сценарий приёмки `application scenario` — 64 теста прошли, оба действия во всех местах | прошли |
| SEC-1: модуль снимка — внутри `frozen/` | `frozen::tests::pl21_sec1_a_module_of_frozen_toml_stays_in_the_snapshot` | прошёл |
| Кэш не растёт | `bytecode::tests::pl21_the_cache_keeps_one_file_a_plugin_and_forgets`; разморозка убирает файл — в первом тесте таблицы | прошли |
| PL-17, QA-3: модуль-движок из своих исходников | `pl17_qa3_the_engine_module_is_built_from_the_current_sources`; шаг `ci.sh` пересобирает и сравнивает байты | раздел 9 |
| Прежнее не сломано | Все тесты `webcyclone-core` и `webcyclone-plugin-host` (617), байткод хоста (`host sources::*`, формат 2: смещения первого модуля прежние) | прошли |

## 4. Новые тесты: что они говорят без правки

Каждая мутация — подмена строки кода, сборка, прогон одного теста, возврат из копии (`scratchpad/mutations/run.py`, `engine.py`; движок — пересборкой скриптом и возвратом модуля и отметки из копий).

| Мутация | Тест | Что сказал |
| --- | --- | --- |
| Путь модуля `frozen.toml` не проверяется | `pl21_sec1_a_module_of_frozen_toml_stays_in_the_snapshot` | `../main.ts` |
| Заголовок кэша не сверяет SHA-256 байткода | `pl16_a_file_of_the_cache_is_whole…` | `cut short: left Some(…) right None` |
| Запись в кэш не убирает прежние файлы плагина | `pl21_the_cache_keeps_one_file_a_plugin_and_forgets` | `left: 2, right: 1` |
| Запись не убирает папки старше 30 дней | то же | `unused for a month` |
| Замороженный регистрируется с живым `plugin.toml` | `pl21_a_frozen_plugin_does_not_see_edits…` | `a command added to plugin.toml after the freeze is not registered` |
| То же | `pl14_pl21_a_frozen_plugin_asks_for_the_permissions…` | `the snapshot asks: [Some(Permissions { … secrets: true … })]` |
| Замороженный исполняется из черновика | `pl21_a_frozen_plugin_does_not_see_edits…` | `the snapshot answers: left ["… two"], right ["… one"]` |
| Кэш не читается, байткод всегда собирается | `pl21_a_frozen_plugin_of_two_files_is_activated…` | `read, not made again` (inode другой) |
| Шов движка ничего не меняет | `pl21_the_bytecode_is_made_again_for_another_engine` | `["f1bdb07635477155-5d178ae8e4a4a28e.wcbc"]` |
| Ключ кэша без движка | то же | `["same-5d178ae8e4a4a28e.wcbc"]` |
| После пересборки кэш не пишется | `pl21_the_bytecode_is_made_again_when_the_cache_is_lost` | `kept again: left 0, right 1` |
| Нет сверки суммы и нет пересборки после отказа | `pl16_rel1_a_broken_file_of_the_cache…` | `plugin.exception … SyntaxError: checksum error` |
| Нет сверки суммы, «QuickJS не прочитал» не считается поломкой кэша | то же | то же |
| Только нет сверки суммы (контроль) | то же | прошёл: пересборку даёт правило «байткод не прочитан» — две защиты |
| Модули не называются путями снимка | `ag6_pl21_an_exception…` | `left: "src/scan.ts", right: "frozen/src/scan.ts"` |
| Свежий шаг отдаёт прежнюю версию вместо ошибки черновика | `pl21_a_draft_with_an_error_is_not_frozen` | `a syntax error: ()` |
| Отпечаток снимка не сверяется | `pl21_a_snapshot_that_is_not_what_was_frozen…` | `acme.edited is not plugin.frozen-mismatch: Some(PluginStatus { … })` |
| Снимок пишется прямо в `frozen/` | `pl21_a_freeze_that_stops_on_the_way…` | `[("frozen.toml", true), ("plugin.toml", true), ("strings/en.toml", true)]` |
| Замороженный проектный плагин читается в недоверенном проекте | `sec2_a_frozen_plugin_of_an_untrusted_project…` | `acme.local-frozen is not untrusted: Some(PluginStatus { … })` |
| Unfreeze с аргументом не спрашивает | `pl21_freeze_plugin_and_unfreeze_plugin_are_commands…` | `left: [], right: ["confirm plugins.confirm-unfreeze name=Test -> plugins.unfreeze-confirmed plugin=acme.commanded"]` |
| Переход «заморожен → черновик» не убирает прежнюю версию | `pl21_unfrozen_with_an_error_in_its_draft…` | `acme.thawed is not failed: Some(PluginStatus { … })` |
| Движок: связи не попадают в контейнер | `pl21_a_frozen_plugin_of_two_files_is_activated…` | `acme.cached is not frozen: Some(PluginStatus { state: Failed(…) … })` |
| Движок: `load-bytecode` не хранит JavaScript | `ag6_pl21_an_exception…` | `a place in the snapshot` |
| Команда Freeze ничего не делает | `application third_party::pl21_a_plugin_frozen_from_find_action…` | `not done in time: [PluginStatus { … frozen: false … }]` |

## 5. Числа

`cargo run --release -p webcyclone-plugin-host --example freeze -- <scratch>` (`crates/plugin_host/examples/freeze.rs`): плагин из пяти файлов TypeScript (вход импортирует четыре модуля; в каждом — интерфейс, класс и 12 функций, около 90–100 строк), каждый повтор — свой процесс хоста с тёплыми кэшами wasmtime (движок и преобразователь), 20 повторов. Время — от начала команды до её конца: первая команда будит плагин. Итоговый код (wasmtime 51.0.1), три прогона подряд при нагрузке 22–28 (рядом работали другие станции):

| Что | Медиана | Худший | Лучший |
| --- | --- | --- | --- |
| Первая активация черновика (чтение, преобразование, загрузка, команда) | 3,55–3,64 мс | 3,90–4,43 мс | 3,30–3,33 мс |
| Заморозка черновика, который работает (чтение папки, снимок, байткод, кэш, `frozen/`) | 6,79–6,83 мс | 7,41–9,46 мс | 6,03–6,29 мс |
| Первая активация замороженного, байткод в кэше | 1,12–1,16 мс | 1,22–1,35 мс | 0,90–0,97 мс |
| Первая активация замороженного без кэша (преобразование снимка, `compile`, запись кэша, загрузка) | 3,32–3,43 мс | 3,53–4,10 мс | 2,96–3,11 мс |

Первый прогон (wasmtime 51.0.0, нагрузка 33–95): медианы 8,16 / 19,54 / 2,88 / 7,25 мс, худшие 29 / 161 / 29 / 56 мс — под такой нагрузкой поток вытесняется. Замороженный плагин с кэшем активируется в 3 раза быстрее черновика: преобразования нет, байткод не разбирается заново. Порог ТЗ — 50 мс активации, 1 с правки.

## 6. Что нужно следующим шагам

- **Шаг 5 (разрешения)**: замороженный плагин приходит в `LoadDecision` с манифестом снимка — делать ничего не нужно; выданное хранится, как у черновика.
- **Шаг 11 (окно Plugins)**: `PluginStatus::frozen`, `draft_differs`, `version` (у замороженного — версия снимка); команды `plugins.freeze`/`plugins.unfreeze` с аргументом `plugin` (Unfreeze спросит сам); Reload и Disable можно добавить в тот же встроенный плагин `plugins` (`lifecycle/commands.rs`). Каждое новое действие — в сценарий приёмки: при пределе групп `ways!` тест сам попросит ещё имя.
- **Шаг 12 (примеры)**: тест хоста на каждом примере в двух состояниях — `ProjectPlugins::freeze`, образцы в `crates/plugin_host/tests/lifecycle/freeze.rs` (`Another` — второе окно процесса, где замороженный грузится из кэша).
- **Шаг 13 (замеры)**: `crates/plugin_host/examples/freeze.rs`.

## 7. Новые зависимости и `cargo deny`

Новых пакетов и рёбер нет: `toml` и `sha2` у хоста уже были, `tempfile` — в dev. Версии: wasmtime и cranelift — патч 51.0.1 / 0.138.1 (раздел 1), лицензии те же (Apache-2.0 WITH LLVM-exception). `cargo deny --locked check` до обновления — `advisories FAILED, bans ok, licenses ok, sources ok` (13 уведомлений wasmtime 51.0.0), после — `advisories ok, bans ok, licenses ok, sources ok`.

## 8. Что не сделано и не проверено

- В тестах приложения наблюдатель диска выключен: признак «черновик отличается» в окне приложения пересчитывается только при перечитывании плагина; с наблюдателем он проверен тестами хоста. Окно Plugins (шаг 11) его покажет.
- Заморозить замороженный плагин нельзя — сначала разморозить (backlog: «Freeze Again»).
- Два открытых проекта с разными замороженными плагинами одного идентификатора пересобирают байткод друг другу (backlog).
- `fsync` снимка не делается: файл, обрезанный сбоем питания, ловит сверка отпечатка (`plugin.frozen-mismatch`), но сбой питания не проверялся — не проверено.
- Признак `draft_differs` не замечает смены разрешения `import` без правки текста модуля (backlog).
- Диск машины: после сборки `--release` для замеров свободно 18 ГиБ (было 55 в начале шага); `target` рабочей копии не чистил (правило этапа).
- Не проверено: Windows и Linux; кэш на чужом диске (только права и отказ агента защиты — повтор записи); две сборки приложения с разными движками одновременно на одном каталоге данных (будут пересобирать байткод друг другу — по построению, не проверено).

## 9. CI и слияние

- До слияния: первый `sh scripts/ci.sh` упал на Clippy (`filter(..).next_back()` в новом тесте приложения) — исправлено; второй — на двух тестах приложения, перечисляющих действия и плагины (`keymap::ui1_every_action_of_the_registry_has_a_shortcut_on_every_platform`, `startup::ar1_*`) — новые действия вписаны (раздел 1); третий — на `cargo deny` (уведомления wasmtime 51.0.0, раздел 1); после обновления до 51.0.1 — `ci.sh: all steps passed`, шаг тестов 424 с, `2328 tests run: 2328 passed, 10 skipped`, модуль-движок собран из своих исходников (`f1bdb076…`), `cargo deny` — ok, шаги AR-1 прошли; нагрузка 38–43. Коммиты `6575d5e` (wasmtime) и `d41f135` (заморозка).
- `git merge main` (влиты «Языки плагинов», `0077`): конфликт только в таблице «Кто что реализует» `GUIDE.md` — оставлены строки шага 9 из `main` и строка шага 10. После слияния — `ci.sh: all steps passed`, шаг тестов 198 с, `2352 tests run: 2352 passed, 10 skipped`, модуль-движок — те же байты, `cargo deny` — ok. Коммит `9fe21a6`.
- Нестабильных тестов из `docs/backlog.md` в прогонах не падало.
- Мутации раздела 4 прогнаны до слияния, на wasmtime 51.0.0; правки после них (обновление wasmtime, сообщения ожиданий) поведение кода заморозки не меняли — тесты прошли во всех прогонах `ci.sh` выше.

## 10. Вопросы владельцу

1. **wasmtime 51.0.1 вместо 51.0.0** (раздел 1): патч безопасности, без него `cargo deny` и `ci.sh` красные на всех ветках с 2026-12-04. Рекомендую принять и влить коммит `6575d5e` первым; если `main` обновит wasmtime сам на ту же версию, слияние совпадёт строка в строку.
2. **Заморозка исполняет черновик**, если он ещё не был загружен (как его пробуждение): иначе нельзя проверить, что он «загружается без ошибок». Рекомендую принять.
3. **Встроенный плагин хоста `plugins`** в реестре каждого проекта — два действия Find Action (и две группы сценарного теста). Рекомендую принять; окно Plugins добавит туда свои команды.
4. **Замороженный не замораживается заново**: разморозить, затем заморозить. Рекомендую принять; «Freeze Again» — backlog.
5. **Без `fsync`** снимка и кэша (замер `0073`: 8–19 мс на файл): половинный файл после сбоя питания не исполнится — его ловит отпечаток, пользователь видит `plugin.frozen-mismatch` с советом разморозить. Рекомендую принять.
6. **Байткод из кэша, на котором движок отказал или экземпляр упал, собирается заново один раз**: код верхнего уровня плагина может исполниться дважды, только если подделан файл кэша с верным заголовком. Рекомендую принять.
