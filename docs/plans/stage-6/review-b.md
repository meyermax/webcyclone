# Независимая проверка Б: документация переноса глазами агента

Этап 6, шаг 10. Проверяла агент, у которого есть только каталог `docs/agent/` (копия в `/private/tmp/wc-review-b/docs/`) и снимок плагина `acme.todo` (копия папки примера). Исходники WebCyclone, `docs/decisions`, `docs/plans`, приложение и его данные я не открывала. Заготовок `rust/src/lib.rs` и `rust/TASK.md` у меня не было.

Прочитано целиком: `README.md`, `port.md`, `rust-sdk.md`, `rust-api.md`, `recipes/port-to-rust.md` (и `recipes/port-to-rust/rust/src/lib.rs`), `recipes/record-and-test.md`, `closed.md`. Из `methods.md`: `plugins.freeze`, `plugins.unfreeze`, `plugins.test`, `plugins.port`, `plugins.port-check`, `plugins.port-activate` (с описанием полей ответа), `plugins.port-info`, `recording.start`, `recording.stop`, `recording.list`, `commands.execute`, а также списки ошибок методов из плана. Из `errors.md`: введение и области `call`, `plugin`, `port`, `recording`, `replay`. Чтобы проверить ссылки из `rust-api.md`, открыла `points/clipboard.md` и `points/secrets.md`.

Перенос лежит в **`/private/tmp/wc-review-b/acme.todo/rust/src/`** (`lib.rs`, `js.rs`, `marks.rs`, `lines.rs`, `scan.rs`). Прошу оркестратора собрать его сборщиком продукта и дописать итог в раздел «Сборка» в конце. Пункты 1–2 записаны до сборки, сама я сборщик не запускала.

---

## 1. Находки, от самых важных

### Н1. Гейт проверяет только, что вызван каждый обработчик, а не каждая ветка, и страницы об этом молчат. Ветку `changed`, ради которой `acme.todo` и переносят, гейт не требует

**Где:** `port.md`, шаг 1 и шаг 6; `errors.md`, `port.uncovered-handlers`; `methods.md`, `plugins.port`, поле `task.handlers` («each one is called by a recording, an event too»).

**Что не так.** `uncovered` считает обработчики (`document-handler.event`), а не виды событий и не ветки. У `acme.todo` обработчик `document-handler.event` считается покрытым, если записано одно событие `opened`. При этом ветки `changed` (`follow` и `merge` из `lines.ts` — самый тонкий код с арифметикой строк в UTF-16), `closed` и `lost` могут ни разу не попасть в запись, и версия в Rust с ошибкой в них включится. Агент сам вызвать `changed` не может: в `acme.todo` нет команды, которая правит документ, и, по `port.md`, документ меняет только такая команда или человек, когда печатает. Об этом сказано мимоходом, а вывод «значит, нужен человек, иначе главная ветка не проверена» страницы не делают.

**Что агент сделает неправильно.** Увидит `uncovered: []` и `active: true` и решит, что перенос проверен. Первая же правка человеком в большом файле пойдёт через непроверенный код. Если там паника, плагин вернётся к TypeScript (`fell-back`), а если ошибка в арифметике — список пометок молча разойдётся с текстом.

**Как поправить** (`port.md`, в конце шага 1):

> A recording covers a handler, not its branches: one `opened` event covers `document-handler.event`, whatever the plugin does on `changed`, `closed` or `lost`. The gate turns the version in Rust on when every handler is reached, so record every kind of event and every branch of the TypeScript the plugin's work depends on — and above all the code the port is for. A branch only a person reaches (a document they type into, Enter on a row of a tool window, code actions) needs them: start the recording, ask them, stop it after.

### Н2. Что станет с буфером обмена и секретами после переноса, на страницах переноса не сказано, хотя по общему правилу перенос их отнимает

**Где:** `port.md`, `rust-sdk.md`, `rust-api.md` (разделы `api::clipboard`, `api::secrets`), `methods.md` (`plugins.port-activate`), рецепт. Правило есть только в `README.md` («a plugin whose code you changed loses them until the person answers again») и в `closed.md` («A plugin whose code you changed — `plugins.create`, `changes.commit` of its files, a rollback to your code — loses the clipboard and the secrets»).

**Что не так.** Шаг 4 `port.md` велит коммитить каждую правку `rust/src/` через `changes.commit` с `plugin`. По `closed.md` это коммит файлов плагина, то есть плагин теряет буфер и секреты, пока человек не ответит снова. Версия в Rust — это код, который написал агент. Ни одна страница переноса этих двух фактов не связывает. Во время воспроизведения буфер и секреты подставляются заглушками, и расхождение по ним — `not-comparable`, «fails nothing». Поэтому гейт пройдёт, а в работе плагин получит `permissions.not-granted`. Кроме того, `closed.md`, раздел «A call an agent started», не перечисляет `plugins.port` и `plugins.port-activate`, хотя второй загружает код заново. Непонятно, работает ли `activate` версии в Rust как вызов агента, то есть без буфера и секретов.

**Что агент сделает неправильно.** Перенесёт плагин, который работает с буфером или секретами, увидит `active: true` и не скажет человеку, что тому нужно ответить на вопрос о разрешениях заново. Человек увидит, что плагин сломался после «ускорения».

**Как поправить.** В `port.md` после раздела «What the replay compares» (и тот же абзац — в `rust-api.md` перед `api::clipboard`):

> **The clipboard and the secrets.** The sources in Rust are your code: a commit of `rust/src/` and the version in Rust you turn on make the plugin lose the clipboard and the secrets the person allowed, as any code you change does — `plugins.list` says `asking: true` and its calls get `permissions.not-granted` until the person answers again. A replay does not show it: what the plugin got of them is a placeholder (`not-comparable`). When the plugin uses either, tell the person after `plugins.port-activate` that it asks again and what for.

Если на деле правило для Rust другое, его нужно написать здесь же, явно.

### Н3. Для состояния `stale` три страницы дают три разных рецепта, и рецепт из `port.md` после разморозки не работает

**Где:**
- `port.md`, таблица «The state of the port», строка `stale`: «Turn it on again with `plugins.port-activate`: `rust/src/` stays».
- `errors.md`, `port.stale`: «port the plugin again — the sources in `rust/src/` stay as the start —, then check them and turn the version in Rust on».
- `methods.md`, `plugins.unfreeze`: «`port.state` is `stale` —; … freeze the plugin again, then `plugins.port` and `plugins.port-activate`».

**Что не так.** Состояние `stale` бывает по трём причинам: правили `rust/src/`, снимок другой (разморозили, поменяли, заморозили) или поменялась версия контракта. По `port.md` агент после `plugins.unfreeze` вызовет `plugins.port-activate` и получит `plugin.not-frozen`, потому что активация требует замороженного плагина. Рецепт из `errors.md` работает во всех трёх случаях (`plugins.port` сам замораживает черновик), но о нём агент узнает, только встретив код ошибки.

**Как поправить** (строка `stale` в `port.md`):

> | `stale` | Its version in Rust was checked against what the plugin is no more: the TypeScript runs, `reason` says what changed. Sources in `rust/src/` edited: `plugins.port-check`, then `plugins.port-activate`. Another snapshot, the plugin unfrozen, or another version of the contract: `plugins.port` (it freezes a draft and gives the task anew; `rust/src/` stays), correct the sources where the replay says, then `plugins.port-activate`. When unsure, the second way always works. |

И в `plugins.unfreeze` убрать отдельный шаг «freeze the plugin again», потому что `plugins.port` замораживает сам. Либо написать «`plugins.port` (it freezes the draft)».

### Н4. По `errors.md` паника в Rust выглядит как ошибка WebCyclone, а какой код получит цикл без `.await`, страницы говорят по-разному

**Где:** `errors.md`, `plugin.trap`: «if the plugin did nothing unusual, report it: it is a mistake of WebCyclone». `port.md`, таблица различий: «`other-answer`, found `plugin.trap` with a place in `rust/src/` — A panic». `rust-sdk.md`: «Code that does not reach an `.await` is stopped by the host with a trap». `port.md`, последняя строка той же таблицы: «`stopped` with `call.timeout` — A loop that never reaches an `.await`».

**Что не так.** В версии в Rust `plugin.trap` — почти всегда паника собственного кода (`unwrap`, выход индекса за границы). Агент, который открыл `errors.md` по коду (как велит README: «act on `code` and `fix`»), прочитает «сообщите о баге WebCyclone». Для бесконечного цикла `rust-sdk.md` обещает trap, а `port.md` — `call.timeout`, и агент не поймёт, какой код что значит.

**Как поправить.** В `errors.md`, `plugin.trap` дописать:

> In a version in Rust it is usually a panic of its own code — an `unwrap`, an `expect`, an index or a slice out of bounds, a `RefCell` borrowed twice —: `source` is the place in `rust/src/`; return an `Err` there, as the TypeScript threw.

В `rust-sdk.md` («What differs from TypeScript») и в `port.md` назвать один код для кода, который не доходит до `.await`, и одно последствие: кончается экземпляр или нет, `stopped` или `fell-back`.

### Н5. Отказ `plugins.port-activate` приходит неизвестно по какому каналу: ответом с `refused` или ошибкой

**Где:** `methods.md`, `plugins.port-activate`. Описание: «Otherwise `active` is false, `refused` says why …: `port.build-failed`, `port.build-stopped`, `port.uncovered-handlers`, `port.replay-differs`, `plugin.module-refused`», в схеме ещё `port.stale`. Те же пять кодов стоят в строке «Errors:» этого метода. С `plugins.port-check` похоже: ответ `build.passed: false`, а `port.build-failed` — в «Errors:».

**Что агент сделает неправильно.** Напишет обработку только одного канала. Если обрабатывает ошибки, то при `active: false` решит, что всё прошло, раз ошибки нет. Если читает `refused`, то упустит случай, когда тот же код пришёл ошибкой JSON-RPC.

**Как поправить** (в описании метода):

> A refusal of the gate is an answer, not an error: `active` is false and `refused` has the code. An error of JSON-RPC means the gate did not run: the plugin, its recordings, the computer (`plugin.not-frozen`, `port.no-project`, `recording.*`, `port.toolchain-missing`, `port.no-sandbox`).

После этого убрать коды гейта из «Errors:» или пометить их «in `refused`». То же для `plugins.port-check`: сказать, когда `port.build-failed` приходит ошибкой, если такое вообще бывает.

### Н6. `plugin.module-refused` советует «перенести заново», но модуль собирает другой метод

**Где:** `errors.md`, `plugin.module-refused`: «Fix: port the plugin again: the module is built anew from the sources in `rust/src/`».

**Что не так.** Модуль собирает `plugins.port-activate`. `plugins.port` «keeps the sources and writes only `rust/TASK.md` anew». Агент вызовет `plugins.port`, получит ту же задачу, модуль не пересоберётся, и агент зациклится.

**Как поправить:**

> Fix: turn the version in Rust on again with `plugins.port-activate`: it builds the module anew from `rust/src/` and replays the recordings.

### Н7. Заготовка `rust/src/lib.rs` и `rust/TASK.md` нигде не показаны

**Где:** `port.md`, шаг 4; рецепт, раздел 3. Файл `recipes/port-to-rust/rust/src/lib.rs` — это готовый перенос, а не заготовка.

**Что не так.** Шаг 4 описывает заготовку словами: «a function for each handler, … the method of `export default` it is ported from and the line where it is», «answers `port.not-ported`». Но как она выглядит, не видно: имена функций, есть ли каркас `struct`/`impl Plugin`/`export!`, что стоит в строке `activate`, что за комментарий. Рецепт не показывает ни `rust/TASK.md`, ни файл после `plugins.port`, хотя `port.not-ported` в `errors.md` ссылается на «the comment above it».

**Чего мне не хватило без заготовки и `TASK.md`** (по тому, что обещают страницы):
- точного списка `handlers` — я вывела 7 из манифеста по таблице `rust-sdk.md` и сверить не могу;
- `uncovered`;
- порядка `modules`;
- номеров строк методов;
- каркаса с `export!`;
- формы ответа `port.not-ported`;
- полного текста правил. Правила есть в `port.md`, но в примере `plugins.port` из `methods.md` они другие (две укороченные строки).

**Как поправить.** В рецепт, раздел 3, после ответа `plugins.port` вставить файл `rust/src/lib.rs`, который записала IDE, целиком (он маленький) и начало `rust/TASK.md`. Пример ответа `plugins.port` в `methods.md` заменить настоящим, как в рецепте.

### Н8. `rust-sdk.md` и `rust-api.md` расходятся в сигнатуре `documents::read`, а правило для параметров нигде не записано

**Где:** `rust-sdk.md`, «From TypeScript to Rust»: «`documents.read(path)` is `api::documents::read(&path).await`». `rust-api.md`: `pub async fn read(path: String)`.

**Что не так.** Код по `rust-sdk.md` не скомпилируется (или наоборот). Из сигнатур в `rust-api.md` видно правило: асинхронные функции берут `String`, синхронные — `&str` и `&[T]`. Но правило нигде не написано.

**Как поправить.** В `rust-sdk.md` написать `api::documents::read(path.clone()).await` или `read(path)`. В `rust-api.md`, раздел «How the names and the values are in Rust», добавить:

> A function that is `async` takes its strings and lists owned (`String`, `Vec<T>`); one that answers at once borrows them (`&str`, `&[T]`, `Option<&T>`).

### Н9. Непонятно, кто удаляет из заготовки событие, которое TypeScript не слушает

**Где:** рецепт, раздел 3: «the TypeScript does not listen to it, so the port removes it from its sources». `port.md`, шаг 4: «An event … is removed with its line in `activate`» (в страдательном залоге). `methods.md`, `task.handlers`: «an event the TypeScript does not listen to is removed from the sources».

**Что не так.** «The port removes it» можно понять так, что это делает `plugins.port`. Агент оставит функцию, при воспроизведении записи она ответит `port.not-ported` там, где TypeScript ничего не ответил (`other-answer`), и агент будет искать ошибку не там. Только по готовому `lib.rs` рецепта видно, что удалял агент.

**Как поправить.** Везде действительный залог: «you remove that function and its line in `activate`». В рецепте: «…so we remove it from the sources: the TypeScript does not listen. `uncovered` still counts the event: the recording changed the setting.»

### Н10. Когда человек просит изменить поведение, старую запись нечем убрать, а «record again» ведёт к отказу гейта

**Где:** `record-and-test.md` («If the new behaviour is the right one, record again (or change the recording where `fix` says)»); `methods.md`, `plugins.test`; `port.md`, «Back to TypeScript, and a port again» («record again what changed»).

**Что не так.** Метода удаления записи нет, `recording.exists` запрещает перезапись. Новая запись ляжет рядом со старой, старая будет отличаться от нового поведения, и `plugins.port-activate` откажет с `port.replay-differs` по старой. Страницы не говорят, что старую запись надо удалить, и не говорят как: файл `recordings/<name>.json` своими средствами, затем `changes.commit`?

**Как поправить** (`port.md`, «Back to TypeScript…», и `record-and-test.md`, конец раздела 4):

> A recording whose behaviour is no longer right fails every later test and every port: remove its file `recordings/<name>.json` from the folder of the plugin and call `changes.commit` with `plugin`, or edit it where each `fix` says; then record the new behaviour under a new name.

Если удалять нельзя, нужен метод.

### Н11. Для `fell-back` исправление описано только для паники, а записать упавший случай страницы не просят

**Где:** `port.md`, «Back to TypeScript…»; `errors.md`, `port.fell-back` («make the failure an error the handler returns instead of a panic»).

**Что не так.**
- Причиной бывают также предел времени и предел памяти. Для них «error instead of a panic» не годится: нужны `.await` между частями работы или меньше памяти.
- Случай, на котором версия в Rust упала в работе, скорее всего не записан, иначе гейт его поймал бы. Если исправить исходники и сразу вызвать `plugins.port-activate`, гейт исправление не проверит.
- Не сказано, какое состояние после правки `rust/src/` в `fell-back`: `stale` или по-прежнему `fell-back`.

**Как поправить** (`port.md`):

> The failed call was not in a recording, or the gate would have refused: record it — `recording.start`, repeat what the person did (the TypeScript serves it now), `recording.stop` — so the replay checks the correction. Then by `reason.code`: `plugin.trap` — return an `Err` where the panic was; `call.timeout` — do the work in parts between calls of services; `plugin.out-of-memory` — keep less. `plugins.port-check`, `plugins.port-activate`.

### Н12. Как вызвать события проекта и событие окна, не сказано

**Где:** `port.md`, шаг 1.

**Что не так.**
- Для документов способ назван (`editor.open-file`, `editor.save-all`, `editor.close-tab`). Для событий проекта (`files-changed`) — нет. Агент должен сам создать, изменить или удалить файл проекта своими инструментами; ни одна страница этого не говорит.
- Событие окна `activated` (Enter или двойной щелчок по строке) вызывает только человек: `tool-windows.content` «presses nothing», а `port.md` в пример приводит лишь code actions. Агент узнает об этом из `uncovered` после `plugins.port` и потеряет круг.

**Как поправить** (`port.md`, шаг 1, после фразы о документах):

> The events of the project come as files change on the disk: create, change and delete a file of the project with your own tools while you record. The events of a tool window — a row activated with Enter or a double click, a check box — and code actions only a person makes: ask them while the recording runs.

### Н13. Могут ли вызовы одного экземпляра чередоваться на `.await`, непонятно

**Где:** `README.md` («its instance runs one call at a time»); `port.md` и `plugins.test` («calls that ran at once start where they started»); правило `port.md` «hold no borrow of it across an `.await`»; таблица различий («a `RefCell` borrowed twice»).

**Что не так.** Если экземпляр выполняет один вызов за раз, заём через `.await` безопасен и правило ни к чему. Если вызовы чередуются на `.await`, как в событийном цикле JS, то фраза в README неверна. От ответа зависит, как писать состояние: флаг `looking` в `acme.todo` нужен именно на случай чередования. Я написала код, верный в обоих случаях, но по страницам не узнала, какой случай настоящий.

**Как поправить** (`rust-sdk.md`, «How the calls run»): одной фразой назвать модель, например:

> While a handler waits at an `.await`, the host may start another call of the same instance, as the engine of JavaScript does: a borrow held across the `.await` is then borrowed twice and panics.

### Н14. Неясно, сколько раз за вызов можно читать время

**Где:** `port.md` («read the time where the TypeScript reads `Date.now()`»); `record-and-test.md`, формат записи («`time` (the clock the code read)» — одно поле на вызов).

**Что не так.** В `acme.todo` вызов читает `Date.now()` до двух раз (`Later.add`). Если у вызова одно время, порядок и число чтений не важны. Если время отдаётся последовательностью, важны. Страницы друг другу не соответствуют.

**Как поправить.** В формате записи написать, что такое `time`: одно значение на вызов или по значению на каждое чтение. В `port.md` написать, что следует из этого для Rust.

### Н15. Пример ответа `plugins.freeze` показывает, что плагин не заморожен

**Где:** `methods.md`, `plugins.freeze`, пример: `"frozen": false`, `"port": {"state": "none"}`.

**Что не так.** Агент, который сверяет ответ с примером, решит, что поле `frozen` сразу после заморозки ещё `false`, или что заморозка не удалась.

**Как поправить:** `"frozen": true`.

### Н16. Фраза о порте, который начал человек, читается неоднозначно

**Где:** `port.md`, «Which plugin…», третий пункт: «read `rust/TASK.md` … and go on from step 3 — after step 1 when the task says that no recording calls a handler it needs».

**Как поправить:**

> …read `rust/TASK.md` of the folder of the plugin and go on from step 3. When its `uncovered` is not empty, record those handlers first (step 1), then call `plugins.port` again.

### Н17. Рецепт переноса не коммитит `rust/src/`, хотя `port.md` велит

**Где:** рецепт, разделы 4–5; `port.md`, шаг 4 («Commit your edits … each then rolls back alone»).

**Что агент сделает неправильно.** Повторит рецепт без коммитов. Правки останутся нераздельными: откатить одну без остальных уже не получится.

**Как поправить.** После каждого блока `rust/src/lib.rs` в рецепте вызывать `changes.commit` с `plugin` и показывать ответ. Здесь же уместна фраза из Н2 о буфере и секретах.

### Н18. На страницах есть служебные метки и обращения к сопровождающим

**Где:**
- `port.md`: `<!-- made: after -->`, `<!-- made: rules -->`, `<!-- made: codes -->`, `<!-- end -->`;
- рецепт: `<!-- person: allow the compiler of Rust -->`;
- в начале `rust-sdk.md`, `rust-api.md`, `methods.md`, `errors.md`, `closed.md`: «Generated…/Made from the SDK…; do not edit»;
- в `rust-sdk.md` повторное вступление из документации крейта: «The SDK of the version of a third-party plugin in Rust.» и следом абзац, который повторяет предыдущий.

**Что не так.** Через ресурс MCP или `docs.get` агент видит эти комментарии как текст. «Do not edit» обращено к тем, кто пишет страницы, а не к агенту. Внутренних номеров требований (PL-…) и имён решений на страницах документации нет. Они есть в самом примере `acme.todo`, который агент увидит в `frozen/`: в комментариях `plugin.toml` стоит PL-3 и PL-14, в `README.md` — PL-…, `docs/decisions/0090`, `crates/app/tests/...`. Это пути, которых у агента нет.

**Как поправить.** Убирать метки при выдаче страницы. «Do not edit» оставить только в исходнике страницы. Из примера убрать PL-номера и пути в `crates/` и `docs/decisions/`.

### Н19. Мелкие расхождения
- `port.state` `project` значит «перенос начат», а код `port.no-project` — «нет `rust/`». Оба имени путаются с проектом и с `control.project-plugin`. Текст ошибки всё объясняет, но в `fix` не назван метод: лучше «call `plugins.port` first». То же с «check them again» в `port.build-failed` и `port.build-stopped`: назвать `plugins.port-check`.
- `plugins.port-activate`: «differences … at most a few per recording» (плюс `not_shown`), а `plugins.test`: «One difference does not hide the next». Стоит сказать, что `not_shown` бывает и здесь.
- `port.md` требует «keep a `Vec` in the order of insertion where the TypeScript has a `Map`». Нужно оговорить: «where the order is seen — iterated, passed to a service». Иначе агент пишет поиск за O(n) там, где порядок ни на что не влияет; я взяла `BTreeMap`, где он не виден.
- В таблице различий нет `toLowerCase` и `to_lowercase`: версии Unicode и особые случаи могут различаться. От этого зависит `matches()` в `acme.todo`. Не сказано, разрешён ли `HashMap` со случайным зерном (WASI random): упомянуты только файлы и сокеты, а «what it makes of random numbers is not compared». Я на всякий случай взяла `BTreeMap`.
- Не сказано, что пишет `recording.start`, если версия в Rust `active`: код Rust или TypeScript.

Что сделано хорошо, одной строкой: `port.not-ported`, `port.replay-differs`, `port.toolchain-missing` и `port.no-sandbox` понятны без других страниц; пример ошибки компилятора с `hints` и `replacement` в рецепте и пример расхождения в `record-and-test.md` ясно показывают, как читать ответ; таблица «Differences you will meet» в `port.md` — самое полезное место для переноса.

---

## 2. Перенос и план вызовов

### 2.1. Что написано

`acme.todo/rust/src/`:
- `lib.rs` — `main.ts`: состояние в `thread_local!`, `Later`, `words`, `mark`, `mark_lines`, `keep`, `show`, `look_at_everything`, `start_looking`, `open`, `result` и 7 обработчиков: `command_run`, `tool_window_list_items`, `tool_window_event`, `document_event`, `project_event`, `settings_changed`, `search`. Ни одно событие не удалено: TypeScript слушает все, до которых доходят вклады манифеста.
- `marks.rs` — `marks.ts`: регулярные выражения `\b(?:…)\b` и `/\s*(\*\/|-->)?\s*$/` сделаны вручную на единицах UTF-16, `\b` и `\w` — только ASCII, как без флага `u`.
- `lines.rs` — `lines.ts`: `follow`, `merge` и `splice` с обрезкой индексов, как в JS.
- `scan.rs` — `scan.ts`.
- `js.rs` — что даёт сам JavaScript: `trim` и `\s` с набором пробелов ECMAScript, `split(/\r\n|\r|\n/)`, `slice`, `indexOf`, `Number(text)`, `Date.now()`, сортировка строк по UTF-16.

Как я понимала правила:
- Службы вызываются в том же порядке. Аргументы вычисляются в том же порядке: `words()` (`settings.get`) идёт после `documents.text` и до `markLines`; `documents.text` идёт раньше `languageOf` с коротким замыканием `&&`.
- Ошибки служб пробрасываются через `?`. Ошибка самого плагина `acme.todo.unknown-command` повторена слово в слово.
- Ни одного `unwrap`, `expect` или индекса, который может выйти за границы.
- Ни один заём состояния не держится через `.await`.
- `Date.now()` читается там же, где в TypeScript: при `started !== undefined` и после `commands.execute`.
- `Set` путей у `Later` хранится как `Vec` в порядке добавления: по нему идут вызовы служб. `found`, `copies` и `texts` хранятся в `BTreeMap`: их порядок не наблюдается, потому что ключи либо сортируются в `all()`, либо только ищутся.

### 2.2. Подготовка

| # | Вызов | Параметры | Жду | При отказе |
|---|---|---|---|---|
| 0 | `app.info` | — | корни проектов, `contract_version`, `trusted` | `control.not-running` — попросить человека запустить WebCyclone. `project.opening` — повторить позже. |
| 1 | `plugins.list` | — | `acme.todo`: `origin: "global"`, `state`, `frozen`, `permissions`, `port.state` | `origin: "project"` — переносить нельзя (`control.project-plugin`), это нужно сказать человеку. `waits-for-permissions` или `asking: true` — попросить человека разрешить чтение файлов проекта. `waits-for-window` — подождать или попросить показать окно. `disabled` — попросить включить. |
| 2 | Файлы проекта своими средствами | `src/a.ts` с `// TODO a` и `/* FIXME b */`, `-->`-строка в `.html`, `data.json` (не код), `node_modules/x.ts`, `.hidden/y.ts` | — | Страницы не говорят, можно ли агенту менять проект ради записи. Пишу файлы, которые потом удалю. |

### 2.3. Запись сценариев

Все вызовы — в одну запись. Можно и в несколько, но гейт смотрит все.

| # | Вызов | Параметры | Жду | Отказы и что делаю |
|---|---|---|---|---|
| 3 | `recording.start` | `{"plugin":"acme.todo","name":"todo-all"}` | `{plugin, recording}`. Плагин загружается заново: `activate` → `startLooking` → `commands.execute(acme.todo.refresh)`, это вызов `command-handler.run` | `plugin.not-found` — взять id из `plugins.list`. `plugin.not-now` — по `fix`: разрешения, окно, выключен (что делать, решает человек). `recording.already-on` — `recording.stop`, затем снова. `recording.exists` и `recording.invalid-name` — другое имя. `control.project-plugin` — стоп. `plugin.built-in` — не тот id. |
| 4 | `status-bar.items` | `{"plugin":"acme.todo"}` | `TODO: N`, то есть первый просмотр закончился | `plugin.not-found`, `plugin.built-in` — id. Если текст ещё «TODO», повторить через мгновение (`commands.execute` не даёт дождаться команды). |
| 5 | `tool-windows.content` | `{"window":"acme.todo.list"}` | `tool-windows.hidden` (окно закрыто, `open-at-start = false`) | `tool-windows.hidden` — шаг 6. `plugin.loading` — повторить. `call.timeout` — повторить и смотреть `plugins.log`. |
| 6 | `commands.execute` | `{"command":"acme.todo.toggle"}` | `{command, milliseconds}`; окно показано, фокус не двигается (вызов агента) | `plugin.not-now` — как в шаге 1. `commands.unknown` — плагин не зарегистрирован. `call.too-many` — позже. |
| 7 | `tool-windows.content` | `{"window":"acme.todo.list"}` | строки `id: "<line>:<path>"`, `label`, `detail: "<path>:<line+1>"`; это вызов `tool-window-handler.list-items` | Как в шаге 5. |
| 8 | `search.results` | `{"source":"acme.todo.marks","text":"todo"}` | результаты с `target` вида `location`; это вызов `search-handler.search` | `search.unknown` — id источника из манифеста. `plugin.loading` — повторить. |
| 9 | `commands.execute` | `{"command":"editor.open-file","arguments":{"path":"src/a.ts"}}` | событие `opened` → `read_later` → команда `acme.todo.read`. Это `document-handler.event` и `command-handler.run` | `commands.invalid-arguments` — имена параметров по `commands.list`. |
| 10 | Попросить человека | «Впишите в `src/a.ts` строку `// TODO typed`, удалите одну строку выше пометки и нажмите Enter на строке окна TODO» | события `changed` (ветка `follow`/`merge`) и `tool-window-handler.event` `activated` → `editor.open-file` из кода плагина. Это вызов человека, поэтому без `dialogs.not-asked` | Агент без человека это не вызовет (Н1, Н12). Если человека нет, `tool-window-handler.event` останется в `uncovered` и гейт не пустит. |
| 11 | `commands.execute` | `{"command":"editor.save-all"}`, затем `{"command":"editor.close-tab"}` | `saved`, `closed` → `later_add(LOOK_AGAIN)` → `acme.todo.look-again` | `dialogs.not-asked` от `editor.close-tab` — есть несохранённое: сначала `editor.save-all`. |
| 12 | Файлы проекта своими средствами | создать `src/b.ts` с `FIXME`, изменить `src/a.ts`, удалить `src/old/` | `project-handler.event` `files-changed` → `show` → `acme.todo.look-again` | Как вызвать `rescan`, страницы не говорят: «too much changed». Для покрытия обработчика он не нужен. |
| 13 | `settings.set` | `{"key":"acme.todo.words","value":["TODO","FIXME","HACK"]}` | `{change, key, value}`; `settings-handler.changed` → `acme.todo.refresh` | `settings.wrong-kind` — список строк. `settings.unknown` — ключ. `settings.conflict` или `settings.invalid-file` — по `fix`. Отказы репозитория — повторить. |
| 14 | `settings.reset` | `{"key":"acme.todo.words"}` | ещё одно `changed` | Как в шаге 13. |
| 15 | `recording.stop` | `{"plugin":"acme.todo"}` | `{change, plugin, recording:{name, calls, bytes, ended}}`; имя может стать `todo-all-2` | `recording.not-on` — запись уже кончилась сама: код плагина менялся. `recording.list` покажет её, и если в ней нет всего нужного, записываю заново. `recording.unwritable` — проверить место и права, записать заново. Отказы репозитория (`changes.busy` и подобные) — повторить. |
| 16 | `plugins.test` | `{"plugin":"acme.todo"}` | `passed: true` (TypeScript против своей записи), `code: "draft"` | `call.timeout` в `stopped` на загруженной машине — повторить. `recording.*` — по `fix`. Расхождение без моих правок значит, что запись нестабильна: записываю заново. |

### 2.4. Перенос, проверка, включение

| # | Вызов | Параметры | Жду | Отказы и что делаю |
|---|---|---|---|---|
| 17 | `plugins.port` | `{"plugin":"acme.todo"}` | `change`; `plugin.frozen: true`, `port.state: "project"`; `task.handlers` — 7 штук: `command-handler.run`, `tool-window-handler.list-items`, `tool-window-handler.event`, `document-handler.event`, `project-handler.event`, `settings-handler.changed`, `search-handler.search` (имена по образцу рецепта); `uncovered: []`; `modules` — четыре модуля `frozen/src/*.ts`, `main.ts` последним (порядок остальных я предполагаю); `written: ["lib.rs"]` | `uncovered` не пуст — назад к шагам 3–15 с новым именем, затем `plugins.port` снова (исходники остаются). `plugin.freeze-failed` — по сообщению и состоянию в `plugins.list`, затем снова. `port.unwritable` — убрать файл или ссылку `rust`, попросить человека проверить права, через минуту снова. `plugin.not-now` — как в шаге 1. `control.project-plugin` — стоп. |
| 18 | Прочитать `frozen/`, `rust/TASK.md`, `rust/src/lib.rs` | — | заготовка с 7 функциями, которые отвечают `port.not-ported` | `frozen/` не трогать (иначе `plugin.frozen-mismatch`). |
| 19 | Записать `rust/src/*.rs` | см. 2.1 | — | — |
| 20 | `changes.commit` | `{"plugin":"acme.todo","message":"acme.todo: port to Rust"}` | `{change, paths:[…rust/src/…]}` | `changes.nothing` — нечего коммитить. Отказы репозитория — повторить. По Н2: для плагина с буфером или секретами здесь он их потеряет, а страницы переноса об этом молчат. |
| 21 | `plugins.port-check` | `{"plugin":"acme.todo"}` | `build.passed: true` | `passed: false` — по `messages[].place` (строки и столбцы с 1, в символах) и `hints[].replacement` правлю, затем `changes.commit` и снова. `port.toolchain-missing` — попросить человека разрешить загрузку компилятора (кнопка в уведомлении или Download the Rust Compiler… в Find Action) и повторить, когда загрузка кончится. `port.no-sandbox` — стоп, сказать человеку; плагин работает на TypeScript. `port.build-stopped` — искать рекурсию макросов или цикл в константе. `port.no-project` — `plugins.port` не вызывался. `port.build-failed` ошибкой — если придёт, то как `passed: false` (Н5). |
| 22 | `plugins.port-activate` | `{"plugin":"acme.todo"}` | `active: true`, `change`, `plugin.port.state: "active"`, `recordings[].passed: true`, `uncovered: []` | Ответ с `active: false` — по `refused.code`. `port.build-failed` — `build.messages`, как в шаге 21. `port.uncovered-handlers` — записать `uncovered`, повторить шаги 17 и 22. `port.replay-differs` — читать `recordings[].differences[]` по `place` (`recordings/<name>.json:<line>: calls[n] <handler>, host[m] <service>`), `expected`, `found` и `found.error.source`, по таблице различий `port.md`, затем правка, commit, шаги 21 и 22. `plugin.module-refused` — снова `plugins.port-activate` (а не `plugins.port`, как пишет `errors.md`, см. Н6). `port.stale` — плагин изменился во время проверки: снова шаг 22. Ошибка JSON-RPC: `plugin.not-frozen` — `plugins.port` (он заморозит). `recording.none` — записать. `recording.invalid`, `recording.other-version`, `recording.too-large`, `recording.outside` — записать заново или поправить место. `recording.too-many` — записей больше 32, как выбрать подмножество для гейта, не сказано. `port.toolchain-missing` и `port.no-sandbox` — как в шаге 21. Те же коды гейта могут прийти и ошибкой (Н5). |
| 23 | `plugins.port-info` | `{"plugin":"acme.todo"}` | `port.state: "active"`, `checked.{snapshot, sources, module, contract, compiler, recordings}`, `machine` | — |
| 24 | Проверка работы | `commands.execute acme.todo.refresh`, `status-bar.items`, `tool-windows.content`, `plugins.log` | то же, что давал TypeScript | — |
| 25 | Убрать тестовые файлы проекта | своими средствами | `files-changed` уже от версии в Rust | — |

### 2.5. Версия в Rust упала в работе (`fell-back`)

1. Узнаю об этом из `plugins.list`, где `port.state: "fell-back"` и `port.reason`; из `notifications.list` (уведомление человеку); из ответа вызова: ошибка с `source` в `rust/src/`.
2. `plugins.port-info {"plugin":"acme.todo"}` → `port.reason`: `code`, `message`, `source.path`, `source.position` (здесь с 0, в отличие от сообщений компилятора).
3. По коду:
   - `plugin.trap` — паника: смотрю место. Вероятный кандидат в моём коде — обращение по индексу, которое я пропустила.
   - `call.timeout` или trap от цикла без `.await` — какой из двух кодов будет, по страницам неясно (Н4).
   - `plugin.out-of-memory`.
4. Записываю упавший случай. Страницы этого не просят (Н11), но без записи гейт исправление не проверит. `recording.start {"plugin":"acme.todo","name":"fell-back-1"}`; сейчас работает TypeScript, так что записывается спецификация. Повторяю действие, которое упало, или прошу человека его повторить. `recording.stop`.
5. Правлю `rust/src/`, затем `changes.commit`, `plugins.port-check`, `plugins.port-activate`. Сама версия в Rust не включится, «not even after a restart».
6. Если исправить сейчас нельзя: TypeScript и так работает. Можно `changes.rollback {"change":"<change от port-activate>"}`, чтобы снять модуль. Нужно ли это при `fell-back`, страницы не говорят. Ошибки отката: `changes.rollback-conflict` и `changes.changed-meanwhile` — по `fix`.

### 2.6. Человек просит изменить поведение

1. `plugins.unfreeze {"plugin":"acme.todo"}` → `change`, `plugin.frozen: false`, `port.state: "stale"`; Rust выключен, `rust/src/` остаётся. Отказы:
   - `plugin.not-frozen` — уже черновик, иду дальше;
   - `plugin.not-now` — по `fix`;
   - `control.project-plugin` и `plugin.built-in` — стоп;
   - отказы репозитория — повторить.
2. Правлю `src/*.ts`, затем `changes.commit`, `plugins.reload` (жду `running` или `sleeping`; при `failed` — `error.source`) и проверяю, как в шаге 24.
3. `plugins.test` → расхождения там, где поведение изменилось нарочно. Старую запись удаляю файлом `recordings/todo-all.json`, затем `changes.commit`. Этого способа страницы не дают (Н10). Если файл не удалить, `port-activate` откажет по старой записи.
4. Записываю новый сценарий (шаги 3–16, имя `todo-all-v2`).
5. `plugins.port` сам замораживает черновик (`plugins.freeze` отдельно не нужен, хотя `plugins.unfreeze` в `methods.md` его велит) и даёт новую задачу; `uncovered` и `recordings` новые, исходники остаются.
6. Правлю `rust/src/` по новой задаче и по расхождениям, затем `changes.commit`, `plugins.port-check`, `plugins.port-activate`, как в шагах 20–23.

Ответа на страницах нет для таких вопросов:
- как удалить запись (п. 3);
- что пишет `recording.start` при `active`;
- какое состояние после правки `rust/src/` в `fell-back`;
- как выбрать записи для гейта, если их больше 32 (`recording.too-many`);
- вызовы человека, если его нет рядом. Перенос `acme.todo` тогда не включить: `tool-window-handler.event` не покрыть.

---

## 3. Ответы на вопросы

**Может ли агент покрыть записями каждый обработчик `acme.todo` только методами API?** Нет, только 5 из 7.

| Обработчик | Чем покрыть |
|---|---|
| `command-handler.run` | `commands.execute` с `acme.todo.toggle` или `acme.todo.refresh`; `refresh` идёт и из `activate` при `recording.start` |
| `tool-window-handler.list-items` | `tool-windows.content {"window":"acme.todo.list"}` после `acme.todo.toggle` |
| `search-handler.search` | `search.results {"source":"acme.todo.marks","text":"…"}` |
| `settings-handler.changed` | `settings.set` или `settings.reset` для `acme.todo.words` |
| `document-handler.event` | `commands.execute editor.open-file`, `editor.save-all`, `editor.close-tab` |
| `project-handler.event` | Методом API — нечем. Агент меняет файлы проекта своими инструментами; страницы этого не говорят (Н12) |
| `tool-window-handler.event` | Нечем. `activated` делает только человек: Enter или двойной щелчок. Так же с веткой `changed` события документа (Н1) |

Гейт обработчиков без человека не пройти. И даже когда он пройден, ветка `changed` может остаться непроверенной.

**Понятно ли, что сравнивает воспроизведение и как найти причину расхождения?** В целом да. В `port.md` есть раздел «What the replay compares» и таблица «Differences you will meet», в `record-and-test.md` — пример с `place`, `expected`, `found` и `fix`, в `plugins.test` — как читать `place`. Пробелы:
- нет примера отказа `plugins.port-activate` с расхождением, типичным для Rust (`found` `port.not-ported` или `plugin.trap` с `source` в `rust/src/`);
- неизвестно, по какому каналу приходит отказ (Н5);
- неясно, сколько раз за вызов можно читать время (Н14);
- «at most a few per recording» в ответе гейта;
- покрытие считается по обработчику (Н1).

**Понятно ли, что делает человек, а что агент?** В основном да. `closed.md` ясно перечисляет:
- загрузку компилятора, Turn On the Rust Version и Port Plugin to Rust — это команды человека, агенту даны методы;
- разрешения, доверие к проекту, включение плагина — только человек;
- в `port.md` прямо сказано «Nothing of it is yours to install».

Не сказано в контексте переноса:
- что событие окна и набор текста делает только человек (Н12);
- что после переноса человеку, возможно, придётся заново разрешить буфер и секреты (Н2).

**Что будет с буфером обмена и секретами после включения версии в Rust, и сказано ли это там, где агент это встретит?** Нет. На страницах переноса сказано только, что при воспроизведении это заглушки и расхождение `not-comparable`. Общее правило о том, что код, изменённый агентом, теряет буфер и секреты, а `changes.commit` файлов плагина считается изменением, есть в `README.md` и `closed.md`. Применить его к `rust/src/` и к модулю в Rust агенту придётся самому. Будет ли `activate` при `plugins.port-activate` вызовом агента, не сказано (Н2).

**Понятно ли, что делать в состояниях `stale` и `fell-back`?**
- `fell-back`: в основном понятно — исправить исходники и вызвать `plugins.port-activate`; само не включится. Но исправление описано только для паники, и не сказано записать упавший случай (Н11).
- `stale`: три страницы дают три рецепта, а рецепт из `port.md` после `plugins.unfreeze` упирается в `plugin.not-frozen` (Н3).

**Тексты ошибок области `port`: ясно ли по каждому коду, что случилось и что делать, без других страниц?**

| Код | Что случилось | Что делать |
|---|---|---|
| `port.build-failed` | ясно | ясно, но метод проверки не назван |
| `port.build-stopped` | ясно | ясно, метод не назван |
| `port.fell-back` | ясно | только для паники; про время и память не сказано (Н11) |
| `port.no-project` | ясно из текста, имя кода путает | метод `plugins.port` не назван |
| `port.no-sandbox` | ясно | ясно |
| `port.not-ported` | ясно | ясно |
| `port.other-contract` | ясно | ясно |
| `port.replay-differs` | ясно | ясно |
| `port.stale` | ясно | ясно и верно, но расходится с `port.md` (Н3) |
| `port.toolchain-missing` | ясно | ясно |
| `port.uncovered-handlers` | ясно | не сказано, что часть обработчиков доступна только человеку |
| `port.unwritable` | ясно | ясно, но длинно |

Рядом есть два вводящих в заблуждение текста: `plugin.module-refused` ведёт к не тому методу (Н6), а `plugin.trap` для Rust говорит «report it: a mistake of WebCyclone» (Н4).

**Есть ли на страницах лишнее или вводящее в заблуждение?** Внутренних номеров требований и имён решений на страницах документации нет. Лишнее:
- HTML-метки `<!-- made: … -->` и `<!-- person: … -->`;
- «do not edit» в заголовках;
- двойное вступление в `rust-sdk.md`;
- в самом примере `acme.todo` — PL-номера, `docs/decisions/0090` и пути в `crates/`, которые агент увидит в `frozen/`.

Вводит в заблуждение:
- пример `plugins.freeze` с `frozen: false` (Н15);
- пример `plugins.port` с выдуманными укороченными `rules` и `next` (Н7);
- `rust-sdk.md` с `read(&path)` (Н8);
- «the port removes it» в рецепте (Н9);
- фраза README «its instance runs one call at a time» рядом с правилом о займах через `.await` (Н13).

---

## 4. Что не проверено

- **Сборка.** Перенос я не компилировала; это шаг оркестратора (ниже). Если сборка упадёт, часть ошибок может быть из-за Н8 (`String` против `&str`) или из-за того, что я угадала сигнатуры методов `Handlers` по таблице `rust-sdk.md`, где приняты ли замыкания и какие именно типы, не видно.
- **Воспроизведение.** Записей `acme.todo` у меня нет, гейт не запускался. Повторение JS-семантики проверено только чтением, а не прогоном против JavaScript: регулярные выражения, `trim`, `toLowerCase`, `Number`, `splice` и `slice` с обрезкой индексов.
- **Заготовка и задача.** Как на самом деле выглядят `rust/src/lib.rs` и `rust/TASK.md`, совпадают ли имена `handlers` с моими семью и порядок `modules`, я не знаю.
- **Поведение IDE, которое страницы не определяют:**
  - чередуются ли вызовы на `.await` (Н13);
  - сколько значений времени в записи (Н14);
  - что пишет `recording.start` при `active`;
  - теряются ли буфер и секреты после `plugins.port-activate` (Н2);
  - по какому каналу приходят коды гейта (Н5).
- **Страницы, прочитанные не полностью.** `methods.md` я читала только в разделах выше, `errors.md` — только в названных областях, `points/` — только `clipboard.md` и `secrets.md`. Имена параметров `editor.open-file` (`path`) и формат `arguments` у `commands.execute` взяты из `port.md` и схемы `commands.execute`; по `commands.list` я их не сверяла.
- **Внешние условия.** Что агент может менять файлы проекта ради записи событий проекта, я предположила: страницы этого не говорят.

---

## Сборка (дописывает оркестратор)

Исходники: `/private/tmp/wc-review-b/acme.todo/rust/src/` (`lib.rs`, `js.rs`, `marks.rs`, `lines.rs`, `scan.rs`). Собрать сборщиком продукта (`plugins.port-check` или его эквивалентом) и записать сюда `passed` и сообщения компилятора с местами.

**Итог сборки (оркестратор, 2026-12-14).** Сборщик продукта (`build_port` хоста, режим проверки, набор хоста, тулчейн 1.100.0, под песочницей): `passed true` за 4,15 с, пик 244 МиБ, с первого раза. Одно предупреждение: `dead_code` — поле `word` в `rust/src/marks.rs:18:9` не читается. Ошибок нет: ни находка Н8 (`String` против `&str`), ни угаданные сигнатуры строителя сборку не уронили. На записях перенос не воспроизводился — записей у проверки не было.

Исходники переноса проверки остались вне репозитория (`/private/tmp/wc-review-b/acme.todo/rust/src/`, пять файлов); пути `/private/tmp/wc-review-b/…` выше — рабочий каталог проверки на машине разработки.
