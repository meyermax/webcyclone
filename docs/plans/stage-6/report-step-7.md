# Этап 6, шаг 7: откат в работе, разморозка и повтор

Дата: 2026-12-14. Ветка `s6-fallback`, начата на `main` (`bb166810`). Требования: AG-16, AG-15, AG-1, AG-5, PL-16, PL-18, AR-4, REL-1. Запись решения — `docs/decisions/0133-port-fallback.md`. Основа: решение 5 плана, `0125`, `0126`, `0131`, проба гостя (раздел 8).

## 1. Правки общих файлов

| Файл | Правка |
| --- | --- |
| `crates/plugin_host/src/instance.rs`, `lib.rs` | Первая смерть экземпляра плагина (`died`, отметка в `Death::set`), `RunningPlugin::died()` |
| `crates/plugin_host/src/lifecycle/lazy.rs` | `Version::module`; `after_error` в `waking!` и `delivered`; `fall_back` (один раз, `fell-back`, `restart`); сбой при загрузке модуля — откат в том же шаге; `Context::fell_back` (память на своём потоке, `saw`, рассылка); `refused_module` → `dropped_module` |
| `crates/plugin_host/src/lifecycle/port.rs` | Память отката `FellBack` (`<данные>/port-gates/<id>.fell-back.toml`), `judge` → `fell-back`, `Checked::write` стирает память, `fell_back_reason`, `write_turned_on` (модуль и метка человека), тексты отказов |
| `crates/plugin_host/src/lifecycle/{mod,project}.rs` | `FallBacks`, `ProjectPlugins::fall_backs()`, `FellBackOf` |
| `crates/plugin_host/tests/recording/{fallback.rs, rust_guest.rs, main.rs}` | Тесты отката; помощники шага 6 общие; запись ворот в тестах — настоящим `Checked::write` |
| `crates/app/src/control/plugins/gate.rs` | Ворота — общая функция `check`; `turn_on_by_person`; `reloaded` |
| `crates/app/src/port.rs`, `plugin.rs`, `application.rs`, `locales/en.toml` | Команда человека `app.port-activate-plugin`, уведомления `app.port-turned-on`, `app.port-not-turned-on`, `app.port-fell-back` (кнопка Show in Plugins), слежение за откатами |
| `crates/builtin/plugins/src/{actions,lib}.rs`, `locales/en.toml` | Действие Turn On the Rust Version (`plugins.turn-on-rust`, список Find Action, уведомление «не подходит»), команда `plugins.show-fell-back` и уведомление `plugins.no-fell-back`; вопрос разморозки говорит о Rust-версии |
| `crates/core/src/permissions.rs`, `crates/control_api/src/policy.rs` | Две команды — только человека (24 и 60 строк) |
| `crates/control_api/src/methods/plugins.rs`, `docs/agent/methods.md` | Текст `plugins.unfreeze`: Rust-версия выключается, исходники остаются, цепочка повтора. Форма метода не менялась — отметка та же, версия API та же |
| `crates/app/tests/application/{port_fallback.rs, port_gate.rs, keymap.rs, scenario.rs, main.rs}` | Тесты приложения; две команды без клавиш; ещё два теста `ways!` (пар стало 556) |
| `crates/app/src/control/{mod,plugins/mod}.rs` | `pub(crate)` модулей для общей функции ворот |
| `crates/control_api/src/port_task.rs`, страницы `docs/agent` переноса и рецепты, скилл | Не менялись (станция шага 9) |

## 2. Что сделано

1. **Откат.** Смерть экземпляра Rust-версии — паника, цикл под эпохой, память, стек, сбой загрузки — возвращает замороженный TypeScript в том же процессе: вызов получает свою ошибку с местом в `rust/src/`, вызовы в полёте — ту же, события доходят до TypeScript, следующий вызов отвечает TypeScript, который начал сначала. Мягкое истечение на `.await` — не откат (решение, раздел 1).
2. **Память отката** в каталоге данных рядом с записью ворот; `judge` по ней даёт `fell-back` при перечитывании, перезапуске и во всех открытых проектах (они перечитывают папку сразу после записи памяти); стирает её только успешное включение.
3. **Сообщения.** Человеку — одно уведомление на откат с причиной и кнопкой Show in Plugins (окно Plugins на плагине, окно Plugin на причине); агенту — `fell-back` и `reason` в `plugins.list`, `plugins.port-info`; окно — тексты шага 2.
4. **Разморозка и повтор.** `plugins.unfreeze` выключает Rust-версию (текст для агента и человека); цепочка методов проходит сколько угодно раз; отдельного выключателя нет (`0125`).
5. **Человек без агента** включает Rust-версию снова — Turn On the Rust Version в окне Plugins и Find Action, те же ворота, итог — уведомлением.

## 3. Требование → чем проверено

Тулчейн: `WEBCYCLONE_TEST_RUST_TOOLCHAIN=/Users/max/personal/webcyclone.tools/rust/toolchains/rust-1.100.0-aarch64-apple-darwin`. Хост — `plugin_host --test recording fallback::…`, приложение — `app --test application port_fallback::…`.

| Требование брифа | Тест |
| --- | --- |
| Паника, зацикливание и память дают откат без перезапуска и уведомление — на образцовых модулях | Хост `ag16_pl16_pl18_a_panic_a_loop_memory_and_the_stack_fall_back_and_a_soft_limit_does_not` (`faults`: паника, цикл, память, стек — каждый откат со своим кодом, рассылка один раз; мягкое ожидание — не откат); `ag16_a_version_in_rust_that_panics_falls_back_to_its_typescript_without_a_restart` (`acme_todo_panics` по записи ворот) |
| На настоящем пути: честный сценарий паники на входе, которого нет в записях | Приложение `ag16_ag15_acme_todo_falls_back_in_its_work_and_a_person_turns_it_on_again`: исходник паникует на `acme.todo.read` с путём `boom.ts`, которого записи не читают; ворота пропускают (`active`), вызов с `boom.ts` — `plugin.trap`, следующий — TypeScript; `plugins.list`/`port-info` — `fell-back`, `reason.source.path` = `rust/src/lib.rs` (модуль сборщика приложения); уведомление один раз, Show in Plugins выделяет строку; окно — «failed and its TypeScript runs again» |
| После перезапуска упавшая версия не включается; после нового успешного включения — включается | Хост `ag16_a_version…`: новый процесс над той же папкой и данными — TypeScript; запись ворот заново — память стёрта, модуль снова; приложение — человек включает исправленный исходник, память стёрта |
| Разморозка, правка, заморозка, фиксация — одной цепочкой методов по сокету и каждым лицом | Приложение `ag15_ag1_unfreeze_edit_freeze_port_check_and_turn_on_again_by_each_face`: три круга (сокет, `ctl`, MCP): разморозка — `stale`, правка TypeScript, заморозка — другой снимок, `plugins.port` — исходники не тронуты (`written: []`), `port-check` проходит, `port-activate` — `active` |
| Откат не трогает другие плагины и не роняет вызовы соседей; повторный сбой TS-версии после отката — обычная ошибка | Хост `ag16_pl16_pl18_…`: `acme.other` отвечает после каждого отката; TypeScript `acme.faults`, бросающий исключение после отката, — ошибка вызова, плагин работает дальше, откатов больше не слышно |
| Вызовы в полёте и очередь событий | Хост: ожидание в полёте кончается `plugin.trap` вместе с паникой, услышан один откат; правка документа сразу после сбоя видна в списке TypeScript |
| Команды человека для цепочки без агента | Приложение `ag16_ag15_…` (Turn On the Rust Version); Find Action и окно — сценарий `scenario::ui1_ui4_…` (каждое действие из палитры и меняет что-то своё: без откатившихся Show in Plugins говорит уведомлением) |
| Списки | `keymap::ui1_…` (две команды без клавиш), `scenario` (пары и группы), `policy ag5_…`, `acceptance ag5_widening_…` (строки только человека) |

## 4. Мутации

Скрипт меняет одно место, гоняет тесты слоя (хост — `fallback::`, приложение — `port_fallback::` на настоящем тулчейне), восстанавливает файл из копии с новым временем.

| № | Что сломано | Итог |
| --- | --- | --- |
| F1 | ошибка команды не ведёт к откату (`waking!`) | поймана |
| F2 | ошибка события не ведёт к откату (`delivered`) | **выжила**: ни один образцовый модуль не падает в обработчике события |
| F3 | снятие модуля не «один раз» | поймана (два отката у вызова в полёте и паники) |
| F4 | `judge` не смотрит память отката | поймана (перечитывание и новый процесс включили модуль) |
| F5 | новая запись ворот не стирает память | поймана |
| F6 | экземпляр не отмечает первую смерть | поймана |
| F7 | память отката не ждут (`drop` будущего `writes::write`) | **выжила, равносильна при удачной записи**: первая попытка `writes::write` делается сразу, на этом потоке (`writes/again.rs`), будущее — только для повторов после отказа системы |
| F8 | после записи памяти другие проекты не перечитывают папку | **выжила**: тест с двумя проектами одного процесса не написан |
| F9 | откат по любой ошибке, а не по смерти экземпляра | поймана (мягкое ожидание откатило бы) |
| F10 | сбой модуля при загрузке — ошибка плагина вместо отката | поймана (`ag16_a_version…`) |
| A1 | кнопка человека не пишет модуль и метку | поймана |
| A2 | уведомление об откате не показывается | поймана |
| A3 | Show in Plugins не выделяет плагин | поймана |

Итого: 13, поймано 10, выжили 3 (F2, F7 — равносильна, F8).

## 5. CI

`CARGO_INCREMENTAL=0 WEBCYCLONE_TEST_RUST_TOOLCHAIN=… sh scripts/ci.sh` на ветке. Первый прогон упал на `control_api agent_docs::ag5_ag7_the_page_of_what_is_closed_matches_the_rules`: страница `docs/agent/closed.md` не была перегенерирована после двух новых строк «только человек»; `update-plugin-api.sh` её дописал. Второй прогон: **все шаги прошли, 3343 из 3343**, 19 пропущенных — свои пропуски сборок, строк SKIPPED нет.

## 6. Числа

Отладочная сборка, рядом работали другие станции.

| Что | Число |
| --- | --- |
| Хост: от вызова, который упал, до ответа TypeScript (паника `acme_todo_panics`, затем открытие документа, правка и команда) | 11,3 мс |
| Приложение: от вызова через сокет, который упал (`boom.ts`), до ответа TypeScript на следующий вызов через сокет | 80,4 мс |
| Проба гостя (для сравнения): первый ответ TypeScript после отката | 4,0–7,4 мс |

## 7. Не сделано и не проверено

- **Откат на пути событий** (`delivered`) тестом не проверен: ни один образцовый модуль не падает в обработчике события (мутация F2 выжила). Код тот же `after_error`, что у команд.
- **Сбой модуля при загрузке** отдельным тестом не проверен; мутация F10 ловится тестом `ag16_a_version…` (перечитывание после отката).
- **Другие открытые проекты**: перечитывание папки после записи памяти (`saw`) тестом не проверено (мутация F8).
- Мутации L1, A5, A8 шага 6 детерминированного теста не получили: модуль, который воспроизведение приняло, а загрузка отвергла, сделать нечем; гонка «прежняя версия уходит первой» без шва не воспроизводится.
- Окно приложения вживую не запускалось.

## 8. Что сказать станции шага 9 (страница переноса, текст задачи)

Готовый текст:

> If the version in Rust fails in its work — a panic, a loop or memory past the limits of a call — WebCyclone goes back to the frozen TypeScript by itself, without a restart: the call that failed gets its error with the place in `rust/src/`, the next call is answered by the TypeScript, which starts anew, as after a reload. `plugins.list` and `plugins.port-info` say `fell-back` and the reason; the version in Rust is not turned on again by itself, not even after a restart. Fix the sources — an exception of the TypeScript is an `Err`, never a panic — and turn it on again with `plugins.port-activate`. To change the plugin itself, `plugins.unfreeze` gives the TypeScript draft back and turns the version in Rust off; its sources stay, and after `plugins.freeze` the same chain — `plugins.port`, `plugins.port-check`, `plugins.port-activate` — turns it on again.

## 9. Вопросы оркестратору и владельцу

| № | Кому | Вопрос | Варианты | Сделано по рекомендации |
| --- | --- | --- | --- | --- |
| 1 | Оркестратору | Где звучит код `port.fell-back` | а) **только в справочнике ошибок и как случай состояния**: вызов получает свою ошибку, причина — ошибка вызова (`0125`), уведомление человеку — своим текстом; б) вернуть его вызову, на котором случился откат (место паники ушло бы в текст) | а |
| 2 | Оркестратору | Мягкое истечение на `.await` | а) **не откат** (экземпляр жив, у TypeScript то же); б) откат | а |
| 3 | Оркестратору | Show in Plugins при нескольких откатившихся | а) **первый по строкам окна**; б) список выбора | а |
| 4 | Оркестратору | Проверка сборки человеком | а) **нет отдельной кнопки**: ошибки компилятора — в уведомлении Turn On the Rust Version; б) кнопка Check the Rust Version | а |
