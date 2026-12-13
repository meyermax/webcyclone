# Этап 6, шаг 3: проект фиксации и задача агенту

Дата: 2026-12-14. Ветка `s6-port`, начата на `main` (`0e40cb9c`); в неё влит `s6-check` (`d700b456`, первый коммит шага 4б — сборщик приложения с набором хоста) ради теста сборки заготовок, а после коммита шага — `main` с шагом 4б целиком (`f0025871`): с ним `plugins.port-check` отвечает, и его строка задачи уже говорится. Требования: AG-12, AG-1, AG-4, AG-5, AG-6, AG-7, AG-18, AR-2, REL-1. Запись решения — `docs/decisions/0130-port-project-and-task.md`.

## 1. Правки общих файлов

| Файл | Правка | Почему |
| --- | --- | --- |
| `crates/plugin_api/bindgen/tests/bindings/sdk.rs`, `main.rs` | Генератор SDK пишет ещё один выход — таблицу обработчиков SDK для заготовки (`crates/plugin_host/src/port/handlers.rs`: имя контракта, метод `export default`, метод строителя, параметры и их типы, тип ответа, событие ли, первое предложение текста); тест свежести `ar2_ag12_the_handlers_of_the_start_of_a_port_match_the_wit_files` (его запускает `scripts/update-plugin-api.sh`, имя кончается на `match_the_wit_files`) | AR-2: заготовка не дублирует SDK строками |
| `crates/core/src/error.rs`, `crates/control_api/src/codes.rs` | Коды `port.not-ported`, `port.unwritable` с объяснениями; `ALL` 254 → 256 | `0130`, разделы 1 и 2 |
| `crates/core/src/permissions.rs`, `crates/control_api/src/policy.rs` | `plugins.port`, `app.port-plugin` — в `PERSON_ONLY_COMMANDS` (20 → 22) и в `CLOSED` с советом «call the method plugins.port» | `0125`, раздел 6 |
| `crates/control_api/src/not_yet.rs` | Запись шага 3 убрана (одна запись, ничего больше) | Метод отвечает |
| `crates/control_api/src/methods/plugins.rs` | `PortTask`: новое поле `uncovered`, описания `handlers` и `next`; текст и пример `plugins.port` не называют ждущих методов; ошибка `port.unwritable`; `since` 0.10.0; из описания ответа убрано «(AG-12)» (агенту номер требования не виден — тест `ag7_…`) | `0130`, разделы 3, 4; правило шага 2 |
| `crates/control_api/src/table.rs`, `methods.stamp` | API управления 0.10.0 — одна версия с шагом 4б (ответ оркестратора на вопрос 3 его отчёта); отметка 0.10.0 пересчитана от 0.9.0 и несёт форму `plugins.port` с `uncovered` | Форма `plugins.port` изменилась |
| `crates/plugin_host/src/lifecycle/frozen.rs` | `Snapshot::order` — модули в порядке `frozen.toml` | Модули задачи «по порядку, вход последним» |
| `crates/plugin_host/src/lifecycle/project.rs` | `ProjectPlugins::begin_port` и его исполнение в задаче проекта | `0130`, раздел 1 |
| `crates/plugin_host/src/recording/replay/read.rs` | `Recorded::handlers()` — какие обработчики зовёт запись | Непокрытые обработчики уже сейчас |
| `crates/app/src/control/plugins/act.rs` | `third_party`, `status_of`, `not_found`, `answer` — `pub(super)`; запись снимка заморозки вынесена в `snapshot_changed` (её зовут `plugins.freeze` и `plugins.port`) | Заморозка «тем же путём, что `plugins.freeze`» |
| `crates/builtin/agent/src/lib.rs` | Необязательный аргумент `prompt` команды `agent.start-claude-code`: первое сообщение сессии, сразу после папки сессии | `0130`, раздел 5 |
| `crates/builtin/plugins/src/{actions.rs,lib.rs}`, `locales/en.toml` | `Action::Port` | `0125`, раздел 6 |
| `crates/app/src/{plugin.rs,application.rs,lib.rs}`, `locales/en.toml` | Команда `app.port-plugin`, три уведомления, тема изменения агента | `0130`, раздел 5 |
| Тесты-списки приложения | `keymap` (`WITHOUT_SHORTCUT` 67 → 68), `scenario` (группа `ways!` 78: 544 пары), `acceptance` (строка отката и шаг сценария), `reading` (вызов метода), `review_a_fixes` (сценарий), `faces::THROUGH` | Новая команда Find Action и новый отвечающий метод |
| `docs/agent/methods.md`, `errors.md`, `closed.md` | Перегенерированы | — |

Не менялись: контракт (`*.wit`), его версия и `CHANGELOG.md`, модуль-движок, SDK и набор, `scripts/*`, `Cargo.lock`, `deny.toml`. Файлы станции шага 4б (`crates/core/src/rust_build*`, `crates/app/src/control/plugins/check.rs`, `crates/app/src/rust_compiler.rs`) не правил.

## 2. Что сделано

1. **Метод `plugins.port`** (`crates/app/src/control/plugins/port.rs`) вышел из `NOT_YET`: сторонний глобальный плагин; черновик замораживается в том же изменении агента тем же путём, что `plugins.freeze`, с теми же отказами (встроенный — `plugin.built-in`, плагин проекта — `control.project-plugin`, неизвестный — `plugin.not-found`, черновик с ошибкой — отказ заморозки с местом ошибки); затем хост пишет `rust/`; ответ — плагин после перечитывания папки (`port.state: project`), `change` и задача. Повторный вызов исходники не трогает, `TASK.md` пишет заново; если ничего не изменилось — `change` нет.
2. **Проект в папке плагина** (`crates/plugin_host/src/port/`): `rust/src/lib.rs` — только когда его нет, `rust/TASK.md` — каждый раз, больше ничего; `rust` или `rust/src` ссылка или файл — отказ `port.unwritable` до записи; запись — скрытый файл и переименование одной попыткой `writes::write` (повтор отказанной записи, `0114`); `lib.rs` — `rename_no_replace`. «Заморожен» хост смотрит по `frozen/frozen.toml` на диске, а не по зарегистрированной версии: сразу после заморозки версия ещё черновик, и перенос следом получал отказ (нашёл тест команды человека). Хост перечитывает папку сам (`Job::Refresh`).
3. **Заготовка** (`port/stub.rs`): обработчики только тех вкладов, которые объявляет манифест снимка; сигнатуры из таблицы, которую пишет генератор SDK; каждый отвечает `port.not-ported` (ошибка, не паника — почему, `0130`, раздел 2); комментарий: что делает обработчик, какие вклады до него доходят, метод `export default` модуля входа со строкой, для события — что делать, если TypeScript его не слушает. Собирается без предупреждений сборщиком приложения под песочницей.
4. **Задача** (`crates/control_api/src/port_task.rs`): одна функция `task` для ответа и первого сообщения сессии, `task_file` — тот же материал файлом `TASK.md` без абсолютных путей; правила (`RULES`, 11); непокрытые обработчики уже сейчас (новое поле `uncovered`). Части о следующих методах — таблица `AFTER` (раздел 10): строка попадает в текст, файл и `next`, когда её метод вышел из `NOT_YET`.
5. **Команда человека Port to Rust**: `Action::Port` окна Plugins и Find Action (`plugins.port`, список `plugins.choose-port`) → команда приложения `app.port-plugin` с id → тот же `crate::port::begin` без изменения агента → `agent.start-claude-code` с `prompt` = текст задачи; уведомление «перенос начат, задача в <путь>»; нет Claude Code — карточка плагина `agent` и то же уведомление; сборка без плагина `agent` — своё уведомление; отказ — уведомление с причиной хоста.
6. **Документация**: страницы `docs/agent` перегенерированы (метод виден, ждущие — нет), API 0.10.0, `since` 0.10.0.
7. **Слияние с `main`** (шаг 4б целиком): конфликты — `NOT_YET` (ни шаг 3, ни шаг 4 больше не ждут), `faces::THROUGH` и модули тестов приложения (обе строки), тест `control_api port` (оба метода отвечают), пример `plugins.port` (поле `busiest_code_microseconds` учёта, `next: ["plugins.port-check"]`), `methods.stamp` и `methods.md` — перегенерированы. Сначала поднял версию до 0.11.0 (0.10.0 уже в `main`), затем прочёл ответ оркестратора в `0129` — одна 0.10.0 для методов этапа — и вернул 0.10.0 отдельным коммитом.

## 3. Как это выглядит

Заготовка `acme.hello` (настоящий вывод теста `examples port::ag12_the_project_of_a_port_is_begun_from_each_example`, `--no-capture`):

```rust
//! The version in Rust of the plugin `acme.hello`, ported from the snapshot of its TypeScript in `frozen/`.
//!
//! WebCyclone wrote this start when the port began: a function for each handler the contributions of
//! `frozen/plugin.toml` reach, each answering `port.not-ported` until it does what the TypeScript does. The task is
//! `rust/TASK.md`. Write only files `.rs` into `rust/src/`: WebCyclone writes the rest of the build.

use webcyclone_plugin_sdk::{Handlers, Plugin, api, api::errors::ApiError};

struct Hello;

impl Plugin for Hello {
    /// The top level of the modules of the TypeScript, in the order they run: `frozen/src/main.ts`. It gives the
    /// handlers the host may call.
    async fn activate() -> Result<Handlers, ApiError> {
        Ok(Handlers::new()
            .command_run(command_run)
            .settings_changed(settings_changed))
    }
}

webcyclone_plugin_sdk::export!(Hello);

/// Runs a command of this plugin. Reached by command acme.hello.greet.
///
/// Port it from `commandHandler.run` of the default export of `frozen/src/main.ts`, at line 49.
async fn command_run(_command: String, _args: Vec<api::commands::Argument>) -> Result<(), ApiError> {
    Err(not_ported("command-handler.run"))
}

/// Event: the value of a setting of this plugin changed. Reached by setting acme.hello.name.
///
/// Port it from `settingsHandler.changed` of the default export of the entry module `frozen/src/main.ts`. An event:
/// when the default export of the TypeScript has no such method, the plugin did not listen — remove this function and
/// its line in `activate`.
async fn settings_changed(_key: String, _value: api::values::Value) -> Result<(), ApiError> {
    Err(not_ported("settings-handler.changed"))
}

/// What a handler answers until it is ported: `port.not-ported`. Remove this function when none calls it.
fn not_ported(handler: &str) -> ApiError {
    webcyclone_plugin_sdk::error(
        "port.not-ported",
        format!("the handler {handler} of the version in Rust is not ported yet"),
        "port it from the snapshot of the TypeScript, as its comment in rust/src/lib.rs says",
    )
}
```

У `acme.todo` — 7 обработчиков (`command_run`, `settings_changed`, `tool_window_list_items`, `tool_window_event`, `document_event`, `project_event`, `search`) со строками 232, 352, 268, 278, 285, 324, 359 модуля `frozen/src/main.ts`; у `acme.no-console` — 5. Строки сверены с файлом глазами.

Первое сообщение сессии (текст задачи, `acme.counter` теста приложения, без записей; до слияния с шагом 4б, когда ни проверка, ни включение не отвечали):

> Port the plugin Acme Counter (acme.counter) to Rust: write `rust/src/` of its folder /…/plugins/acme.counter so that the version in Rust does what the TypeScript of its snapshot `frozen/` does, which no recording shows yet: record its scenarios first with `recording.start` and `recording.stop`, since a version in Rust is turned on only when it replays every recording of the plugin. The task in full — the modules, the handlers, the recordings, the rules — is /…/plugins/acme.counter/rust/TASK.md; `rust/src/lib.rs` has a function for each handler, which answers `port.not-ported` until it is ported. This WebCyclone cannot compile a port or turn it on yet: write the sources, which a later version checks.

После слияния последнее предложение заменено строкой `AFTER[0]`: «Check the sources with `plugins.port-check`: it compiles them as the build of the version in Rust does and answers each message of the compiler with its place in `rust/src/`; correct them until `passed` is true.», `next` — `["plugins.port-check"]`.

`TASK.md` — заголовок, тот же текст (папка — «of its folder», задача — «this file»), разделы «What to port» (снимок, манифест, модули по порядку), «The handlers» (таблица: обработчик, метод TypeScript, какие вклады, какие записи зовут; затем непокрытые и что с ними делать), «The recordings» (файл и число входов или почему воспроизведение его не прочтёт), «The rules», «When the sources are written».

## 4. Требование или пункт задания → чем проверено

Новые тесты: `cargo test -p webcyclone-plugin-host --test examples port::` (6), `--lib port::stub::` (3); `cargo test -p webcyclone-control-api --test port` (+2: всего 7); `cargo test -p webcyclone-plugin-api-bindgen --test bindings ar2_ag12_the_handlers_of_the_start` (1); `cargo test -p webcyclone-app --test application port_project::` (2), `agent::ag12_` (2); `--test builtin plugins::ag12_port_…` (1). Все проходят; тесты сборки — с тулчейном (раздел 6).

| Требование или пункт | Тест | Что держит |
| --- | --- | --- |
| П. 1, AG-12: проект создаётся из каждого примера SDK | `plugin_host examples port::ag12_the_project_of_a_port_is_begun_from_each_example` | `acme.hello`, `acme.todo`, `acme.no-console`: в `rust/` ровно `src/lib.rs` и `TASK.md`, `rust` — каталог; обработчики — ровно те, до которых доходят вклады; у каждого строка `activate`, функция, ответ `port.not-ported`, место метода TypeScript; модули — вход последним; состояние — `project` |
| П. 2, AG-12, AG-13: заготовка собирается настоящим сборщиком | `plugin_host examples port::ag12_ag13_the_builder_of_the_application_compiles_the_start_of_each_example_and_it_answers_not_ported`; `…ag12_ag13_a_start_with_every_handler_of_the_sdk_compiles` | Сборщик приложения (`rust_build::build`) под песочницей с набором хоста, тулчейн `WEBCYCLONE_TEST_RUST_TOOLCHAIN`: три примера и заготовка со всеми 30 обработчиками SDK собираются **без единого сообщения** компилятора; модуль `acme.hello` исполняется в хосте вместо TypeScript (шов шага 5), команда дважды отвечает `port.not-ported`, экземпляр жив (`errors` = 2, без ловушки). Без тулчейна — строка `SKIPPED` и проход |
| П. 2: сигнатуры — из SDK, не строками | `bindgen ar2_ag12_the_handlers_of_the_start_of_a_port_match_the_wit_files`; `plugin_host port::stub::tests::ag12_every_handler_a_contribution_reaches_is_one_of_the_sdk` | Таблица — вывод генератора SDK; каждое имя, до которого доходит вклад или возможность языка, есть в таблице |
| П. 2: место в TypeScript | `port::stub::tests::ag12_the_line_of_a_method_is_the_one_of_its_function_in_its_object`, `…ag12_the_type_of_a_plugin_is_named_after_its_id` | Строка функции в блоке объекта, не чужого; строка ключа без функции; нет ключа — нет строки |
| П. 1: повторный вызов не затирает | `plugin_host examples port::ag12_a_port_again_keeps_the_sources_and_writes_the_task_anew`; `app port_project::ag1_ag12_ag4_…` (последняя часть) | `lib.rs` и модуль агента остаются, `TASK.md` новый, скрытых файлов нет; удалённый `lib.rs` пишется снова; через API — `written: []`, `change` нет, история та же |
| П. 1: `rust/` — каталог, не ссылка; только снимок | `plugin_host examples port::ag12_a_draft_and_a_rust_that_is_no_folder_of_its_own_are_refused` | Черновик — `plugin.not-frozen`, ничего не написано; `rust` — ссылка: `port.unwritable`, в чужой каталог не написано; `rust/src` — файл: `port.unwritable`, `TASK.md` нет |
| П. 3: задача называет снимок и записи | `plugin_host examples port::ag12_the_task_names_the_recordings_and_the_handlers_none_calls`; `control_api port::ag12_the_task_names_the_snapshot_the_recordings_and_the_handlers_none_calls` | Запись `acme.hello` сценарием: имя, файл, 3 входа, `command-handler.run`, непокрыт `settings-handler.changed`; запись, которую воспроизведение не прочтёт, названа с причиной. Текст и поля ответа (абсолютные пути), `TASK.md` (пути от папки, ни одного абсолютного пути), таблица обработчиков, правила (каждое — одна строка без путей к исходникам, `text_problem`) |
| П. 3, AG-1, AG-7: текст не называет ждущий метод; части для 4б и 6 | `control_api port::ag1_ag12_the_task_names_a_method_that_comes_after_only_once_it_answers`; прежний `port::ag1_ag7_no_face_and_no_text_names_a_method_that_waits` | Сейчас: ни текст, ни `TASK.md`, ни `next` не называют ждущих; `next` — отвечающие из `AFTER` по порядку. Если бы отвечали все — каждая строка на месте; если ни один — «cannot compile a port or turn it on yet» |
| П. 1, AG-1, AG-4: черновик замораживается; метод в трёх лицах | `app port_project::ag1_ag12_ag4_a_plugin_ported_by_each_face_gets_its_task_and_rolls_back` | Сокет, `ctl`, мост MCP: каждый переносит черновик — одно изменение своего агента («began the port of the plugin acme.counter to Rust»), ответ: заморожен, `project`, задача целиком; следующее лицо откатывает — снова черновик, `rust/` и `frozen/` нет, состояние `none` |
| Метод виден агенту в трёх лицах, ждущие — нет | прежние `app control ag1_every_face_lists_exactly_the_methods_with_a_handler` (идёт по отвечающим) и `ag1_ag12_a_method_that_waits_for_its_handler_is_unknown_on_every_face` (по ждущим: после слияния с шагом 4б — `port-activate`, `port-info`); `app faces::ag1_qa1_…` (`THROUGH`) | `plugins.port` — в списке каждого лица, ждущие — неизвестны везде |
| Встроенному плагину отказ | `app port_project::ag12_ag6_a_port_is_refused_to_a_built_in_an_unknown_and_a_broken_plugin` | `git` — `plugin.built-in`, `acme.none` — `plugin.not-found`, черновик с синтаксической ошибкой — тот же отказ, что `plugins.freeze`, с местом; история и файлы не изменились |
| П. 4: команда человека в Find Action и окне Plugins | `app builtin plugins::ag12_port_to_rust_runs_the_command_of_the_application_with_the_plugin`, `plugins::ui4_without_a_plugin_an_action_lists_the_plugins_it_fits`; `app application scenario::…` (группа 78), `keymap::ui1_…` | Кнопка после Freeze, команда и список; с плагином и с выбранной строкой зовёт `app.port-plugin` с id; список Find Action — замороженный и регистрированный черновик, не упавший, не выключенный, не ждущий; действие проходит сценарий «каждое действие меняет состояние» |
| П. 4: открывает сессию с задачей | `app agent::ag12_ag18_port_to_rust_of_a_person_starts_claude_code_with_the_task` | Программа вместо Claude Code получила `--plugin-dir <папка> <текст задачи> --add-dir`: первое сообщение после папки сессии, аргумент человека, который берёт несколько значений, его не съел; уведомление с путём `TASK.md`; плагин заморожен, `project`; изменения агента нет |
| П. 4: нет Claude Code — проект создан, человек видит задачу | `app agent::ag12_ag18_without_claude_code_the_person_sees_where_the_task_is` | `claude` не нашёлся (оболочка, код 127): карточка `agent.not-found` и уведомление с путём; задача — среди аргументов; команда приложения со встроенным `git` — уведомление с причиной, ничего не написано |
| AG-5: команды только человека | `control_api policy` (строки `CLOSED` ⇔ `PERSON_ONLY_COMMANDS`), `review_a_fixes::ag5_every_method_that_acts_makes_code_run_as_the_agent` | Агент и сторонний плагин не зовут `plugins.port` и `app.port-plugin`; код, который метод запускает, — агента |
| AG-4: откат | `app acceptance::ag4_any_change_of_an_agent_rolls_back_with_one_command`, `…ag4_qa1_every_method_that_acts_has_its_row_in_the_rollback` | Перенос замороженного плагина, у которого исходники Rust уже есть (их кладёт в приспособление шаг 4б): исходники не тронуты, изменение — `TASK.md`, одна команда отката его убирает, файлы как до вызова. Откат переноса черновика (снимок и `rust/` уходят) — тест трёх лиц выше |

## 5. Мутации

Сценарий `mutate.py` (scratchpad станции): файл читается в память, одна правка по уникальному якорю, один тест, файл возвращается из копии и получает новое время изменения.

| № | Слой | Правка | Тест, который упал |
| --- | --- | --- | --- |
| M1 | таблица SDK = вывод генератора | тип `args` команды → `Vec<String>` в `port/handlers.rs` | `bindgen ar2_ag12_the_handlers_of_the_start_of_a_port_match_the_wit_files` |
| M2 | настройка доходит до `settings-handler.changed` | `Setting` → ничего | `examples port::ag12_the_project_of_a_port_is_begun_from_each_example` |
| M3 | окно списка доходит до своего события | без `tool-window-handler.event` | то же |
| M4 | ошибка, не паника | тело обработчика заготовки — `panic!` (с `not_ported`, чтобы не было предупреждения) | `examples port::ag12_ag13_the_builder_…`: команда модуля ответила `plugin.trap`, а не `port.not-ported` |
| M5 | заготовка без предупреждений | параметры без `_` | то же: сообщения компилятора `unused variable` |
| M6 | заготовка собирается | `api` не импортируется | `examples port::ag12_ag13_a_start_with_every_handler_…` |
| M7 | место метода — в блоке своего объекта, на его уровне | без проверки глубины | `port::stub::tests::ag12_the_line_of_a_method_…` (во втором круге: в первом тест не имел вызова того же имени внутри метода — выжила; добавлен случай `event(1)` в теле `listItems`) |
| M8 | `lib.rs`, который есть, не затирается | `rename_no_replace` → `rename` | `examples port::ag12_a_port_again_keeps_the_sources_…` (во втором круге: в первом мутация убирала проверку «`lib.rs` нет», и её держал `rename_no_replace` — второй слой; проверка была лишней и убрана, остался один слой) |
| M9 | ссылка `rust` — отказ | проверка ссылки выключена | `examples port::ag12_a_draft_and_a_rust_that_is_no_folder_…` |
| M10 | что зовёт запись | обработчики записей всегда пусты | `examples port::ag12_the_task_names_the_recordings_…` |
| M11 | перенос только из снимка | проверка `frozen.toml` выключена | `examples port::ag12_a_draft_and_a_rust_that_is_no_folder_…` |
| M12 | строки `AFTER` — только отвечающих методов | фильтр всегда «да» | `control_api port::ag1_ag12_the_task_names_a_method_that_comes_after_…` |
| M13 | `TASK.md` без путей машины | файл с абсолютной папкой | `control_api port::ag12_the_task_names_the_snapshot_…` |
| M14 | непокрытые обработчики | все обработчики непокрыты | то же |
| M15 | черновик замораживается | заморозка пропущена | `app port_project::ag1_ag12_ag4_…` (отказ `plugin.not-frozen`) |
| M16 | `TASK.md` входит в изменение | без него | то же: после отката `rust/` остался |
| M17 | первое сообщение сессии | `prompt` не передаётся | `app agent::ag12_ag18_port_to_rust_of_a_person_…` |
| M18 | сообщение — до аргументов человека | после них | то же: `--add-dir` съел бы его |
| M19 | кому подходит Port to Rust | всем, кроме выключенного | `app builtin plugins::ui4_without_a_plugin_…` |
| M20 | кнопка зовёт команду приложения | зовёт `app.plugin-permissions` | `app builtin plugins::ag12_port_to_rust_runs_the_command_…` |
| M21 | команда человека замораживает черновик | не замораживает | `app agent::ag12_ag18_port_to_rust_of_a_person_…` |
| M22 | `plugins.port` — только человек | вычеркнут из `PERSON_ONLY_COMMANDS` (имя заменено) | `control_api policy::ag5_every_command_only_a_person_runs_has_its_row_and_no_other_does` (во втором круге: в первом длина массива в типе не сошлась, не собралось) |

**Пойманы все 22**, три — со второго круга (M7, M8, M22, выше почему). Ни одна засчитанная мутация не сломала сборку. Мутации шли до слияния с `main` (на коммите шага); правки слияния — версия, пример, списки тестов — мутациями не проверялись. Мутации тестов сборки шли на настоящем тулчейне (`WEBCYCLONE_TEST_RUST_TOOLCHAIN`), сборщиком приложения под песочницей.

Не мутировались, и почему:

- Отказ записи системой и её повтор (`writes::write`) — общий слой ядра, держат его тесты `0114`; шва `writes::refuse` для `rust/` тест не ставит (раздел 8).
- Уведомления `app.port-begun-without-agent` и `app.port-not-begun`: второе проверено тестом (`git`), первое тестом не покрыто (раздел 8).
- Ожидание перечитывания папки в ответе метода (`port != None`): без него ответ иногда опережал бы хост — гонка, которую одна мутация показывает не всегда.

## 6. CI

`WEBCYCLONE_TEST_RUST_TOOLCHAIN=<общий тулчейн машины> CARGO_INCREMENTAL=0 sh scripts/ci.sh`, отсоединённо, без `--benchmark`. Тесты сборки шли на настоящем тулчейне (шаг установки в `ci.sh` не запускался — переменная задана). Нагрузка машины во время прогонов — 9–18 (соседняя станция).

| Прогон | Состояние | Чем кончился | Что сделано |
| --- | --- | --- | --- |
| Полный `nextest --no-fail-fast` до правки списков | шаг до тестов приложения | 3240 из 3322: упали 77 групп `scenario` (544 пары — нужна группа 78), `keymap` (нет строки `plugins.port`), `acceptance` (нет строки отката), `faces::THROUGH`, `reading`, `review_a_fixes` (метод не вызван) | Списки дополнены (раздел 1) |
| 1 | шаг с тестами приложения | `agent::ag12_ag18_without_claude_code_…`: «not the task is written and Claude Code started in 120 s». **Моя ошибка**: ждал запуска сыгранной оболочки через `Faces::until`, который просыпается только от статусов и уведомлений; отдельно тест проходил | Ожидание — опросом с `settle` и сроком; 5 из 5 под `--stress-count 5`, тесты `port_project` — 3 из 3 |
| 2 | то же | Тесты 3331 из 3331; остановился на «clippy of the app without the built-in plugin plugins (AR-1)»: **моя ошибка** — строка `mod port_project;` встала между `#[cfg(feature = "builtin-plugins")]` и `mod port_threshold;`, и `port_threshold` потерял свой `cfg` | `cfg` вернул; clippy без плагина `plugins` прошёл; коммит шага |
| — | слияние `main` (шаг 4б целиком) | Конфликты (раздел 2, п. 7) | Разрешены, `update-plugin-api.sh` |
| 3 | слияние, API 0.11.0 | Остановлен мной на шаге тестов: прочёл ответ оркестратора — одна версия 0.10.0 для методов этапа | Версия 0.10.0, отметка пересчитана от 0.9.0, отдельный коммит |
| 4 | слияние, API 0.10.0 | `acceptance::ag4_any_change_of_an_agent_rolls_back_with_one_command`: «no folder of the sources is left» — шаг 4б кладёт `rust/src/lib.rs` в приспособление этого теста, а мой шаг ждал, что `rust/` уйдёт целиком | Шаг теста: исходники остаются нетронутыми, откат убирает `TASK.md`; затем `nextest --workspace --no-fail-fast` — 3333 из 3333 |
| 5 | слияние, API 0.10.0 | **Все шаги прошли**: тесты 3333 из 3333 (373 с, 19 пропущены как всегда), модули преобразователя TypeScript, движка, грамматик и модули Rust тестов пересобраны и сверены побайтно, тесты документации, политика зависимостей и лицензий, сборки и clippy приложения без каждого встроенного плагина и без всех | — |

Не запускались: `--benchmark` (тесты в настоящих окнах и замер) — как обычно для станции.

## 7. Числа

| Что | Число | Как получено |
| --- | --- | --- |
| Сборка заготовки примера сборщиком приложения под песочницей, холодная копия | 2,58–2,64 с (`acme.hello`, `acme.todo`, `acme.no-console`) | `Built::took`, тест сборки, отладочная сборка тестов, нагрузка машины 11–18 |
| Модуль заготовки | 255–258 КБ | Тот же тест |
| Заготовка со всеми 30 обработчиками SDK | тест целиком 3,0–4,0 с (раскладка набора и холодная сборка) | `nextest`, два прогона |

## 8. Не сделано и не проверено

- **Строка метода TypeScript — эвристика**: ключ объекта и функция в его блоке в модуле входа. `export default` из другого модуля, вычисленные ключи, фигурные скобки в строках и комментариях между ключом и функцией дают строку ключа или модуль без строки. Неверная строка возможна, тестом не исключена.
- **Лишние события**: заготовка даёт `settings_changed` каждому плагину с настройкой и `tool_window_event` каждому окну дерева, списка, таблицы, даже если TypeScript их не слушает (`acme.hello` — настройка без `settingsHandler`). Агент удаляет их по комментарию и правилу; ворота шага 6 назовут их непокрытыми. Узнать методы `export default` без исполнения кода нельзя (вопрос 2).
- **Гонка `lib.rs`** (агент пишет `lib.rs` в ту же миллисекунду, что перенос): закрыта `rename_no_replace` — его держит тест повторного переноса (мутация M8, `lib.rs` уже есть), — но одновременная запись тестом не воспроизводилась.
- **Отказ записи системой** (`0114`) для `rust/` не проверен тестом со швом `writes::refuse`: путь тот же `writes::write`, что у записей и папки сессии.
- **Сборка без плагина `agent`** (уведомление `app.port-begun-without-agent`) тестом не проверена: в тестах приложения плагин `agent` всегда есть; путь — одна ветка `Err` от `execute_by_person`.
- **Окно Plugins глазами** не смотрел: кнопка — одна строка `Action::ALL`, значок терминала; картинок не снимал.
- **Сессия Claude Code с настоящей программой** не запускалась: проверено, что программа получает текст аргументом после `--plugin-dir`, а что Claude Code 2.1.327 берёт его первым сообщением — по `claude --help` (`Usage: claude [options] [command] [prompt]`), не запуском.
- Linux, Windows, Intel — нет.

## 9. Вопросы оркестратору и владельцу

Каждый сделан по рекомендации.

| № | Вопрос | Варианты | Рекомендация |
| --- | --- | --- | --- |
| 1 | Форма `PortTask` (`0125`) изменена: **поле `uncovered`** | а) поле, в одной версии 0.10.0 с шагом 4б (сделано); б) только словами в тексте и `TASK.md`, форма `0125` без изменения | **а**: агенту не нужно разбирать текст, поле то же, что `uncovered` ответа `plugins.port-activate` |
| 2 | Какие обработчики в заготовке | а) до которых доходят вклады манифеста, с событиями (сделано); б) только обязательные (`activation::needs`), события — в комментарии; в) методы `export default`, которые отвечает движок, — загрузить снимок в отдельном экземпляре (исполняет верхний уровень плагина со службами) | **а**: агент видит каждую сигнатуру, которая может понадобиться; лишнее событие удаляется по комментарию |
| 3 | Код ответа непереносённого обработчика | а) `port.not-ported`, код ядра с объяснением (сделано); б) свой код плагина `<id>.not-ported`; в) паника `todo!()` | **а** (`0130`, раздел 2) |
| 4 | Где живёт команда человека | а) `Action::Port` встроенного `plugins` → команда приложения `app.port-plugin` с обязательным аргументом (сделано, контракт не тронут); б) функция `port` службы `plugins` контракта (0.4.1 «дополнено», пересборка движка, привязок SDK и набора) | **а** |
| 5 | Первое сообщение сессии | а) аргумент `prompt` команды `agent.start-claude-code`, сразу после `--plugin-dir` (сделано); б) в конце аргументов; в) через `--` | **а**: позиционный аргумент после опции с одним значением не съест опция человека; `--` в Claude Code не проверял |
| 6 | Новые коды | `port.not-ported`, `port.unwritable` — дополнение к списку `0125` | Принять |
| 7 | Строки `AFTER` для шагов 4б и 6 написаны здесь, их слова — мои | а) так: шаг, убравший свою запись `NOT_YET`, получает строку сам и при желании правит её слова; б) шаги дописывают свои строки сами | **а** |

## 10. Что нужно следующим шагам

| Шаг | Что | Где |
| --- | --- | --- |
| 4б (`plugins.port-check`, влит) | Сделано слиянием: запись `NOT_YET` шага 4 убрана в `main`, строка «Check the sources with `plugins.port-check`…» уже в тексте задачи, `TASK.md` и `next`; её слова можно поправить там же. Текст `plugins.port` говорит «`next` names the methods that check…», правки не нужно | `crates/control_api/src/port_task.rs`, `AFTER[0]` |
| 6 (`plugins.port-activate`) | То же, `AFTER[1]`. Непокрытые обработчики уже считает `Recorded::handlers()` и `port::Facts::uncovered()` — для `port.uncovered-handlers` взять методы модуля (`Handlers::methods()`), а не заготовки | `port_task.rs`, `crates/plugin_host/src/port/mod.rs` |
| 6 | Модуль заготовки загружается и отвечает `port.not-ported` — пример «модуль, который ворота не пропускают» без сборки сломанной версии | тест `ag12_ag13_the_builder_…` |
| 9 (рецепт переноса) | Задача и правила — `port_task::RULES`, `task_file`; заготовка — `plugin_host::port::stub::lib_rs` | — |
