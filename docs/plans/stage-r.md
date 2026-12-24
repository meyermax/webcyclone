# План этапа R: WebCyclone на Rune — ветка без GPUI, программа целиком на Rune

Дата: 2026-12-21. Статус: **станции R0–R6 сделаны 2026-12-22** в ветке `rune`, в `main` не влито; итог, числа и что не проверено — `docs/plans/stage-r/report.md`. Начат по слову владельца 2026-12-21. **Изменение 1** того же дня (после запуска R0): GPUI уходит из ветки, проверка — headless; текст ниже уже учитывает его, прежние формулировки заменены. Станции работают параллельно в отдельных сессиях канваса nodeterm; оркестратор — сессия «Демо-проект возможностей RUNE по вкладкам» (проект RUNE канваса).

## Слово владельца

2026-12-21, после разбора «где Rune выигрывает при переносе WebCyclone» и прототипа главного окна на Rune (`/Users/max/personal/rune-demo/src/bin/islands.rs`, снимки в настоящем окне macOS — `rune-demo/shots/real/`):

> «давай сделаем перенос на RUNE в отдельной ветке webcyclone используй канвас чтобы распараллелить работу на разные сессии»

Тем же днём, после запуска станции R0 (изменение 1, `/Users/max/personal/webcyclone.worktrees/stage-r-briefs/change-1.md`):

> «ты учел что теперь можно делать headless тесты»
>
> «от GPUI в этой ветке мы должны избавиться»

### Ответы владельца на вопросы R0 (2026-12-21, отчёт `docs/plans/stage-r/report-foundation.md`, раздел 9)

> «1 - бери системную тему, 2 - оставь эти шрифты добавь наш поставь его default но чтобы можно было выбрать из выпадающего списка в настройках, 3 - переписать на след этапе»

| Вопрос | Решение владельца | Кто и когда |
| --- | --- | --- |
| 1. Тема при пустой `ui.theme` | **По оформлению системы**: тёмное оформление macOS — `themes.dark`, светлое — `themes.light`; смена оформления системы при пустой настройке меняет тему окна сразу (вместе с `ColorScheme` и материалом). Явно выбранная тема — как раньше. Заменяет `DEFAULT_THEME = "themes.light"` из `0155` | R6 при сборке (`crates/ui/src/theme.rs`, после слияния R1), тесты `ru3_` на оба оформления и на смену |
| 2. Шрифты | Шрифты Rune (`rune-text-fonts`: Inter, IBM Plex Mono) **остаются** в сборке, исключение OFL-1.1 остаётся. Наши (Inter, JetBrains Mono NL) — **по умолчанию**. Семейство шрифта кода `editor.font` — **выпадающий список** в окне настроек (вместо поля текста `0141`): JetBrains Mono NL (по умолчанию), IBM Plex Mono из Rune, моноширинные семейства системы (`rune::text::installed_families`) | Сейчас (R3, R6): пустая `editor.font` — JetBrains Mono NL; значения IBM Plex Mono и семейства системы принимаются и действуют; список доступных семейств отдаётся одной функцией — для будущего списка. Сам выпадающий список — в окне настроек, **следующий этап** (окна настроек на Rune в этапе R нет) |
| 3. `crates/plugin_api/GUIDE.md` и тест `guide` | Переписать раздел о нативных видах под Rune и вернуть тест — **на следующем этапе** | Следующий этап |

### Ответы владельца на вопросы R1–R5 (2026-12-22, отчёты станций, разделы «Вопросы»)

> «на все вопросы бери рекомендованные варианты»

| Вопрос | Решение владельца | Кто и когда |
| --- | --- | --- |
| R1, 1. Значки состояний плагина без Lucide | Штекер эталона в цвете состояния, занятость — петля рендерера, до окна Plugins | Так сделано (R1); окно Plugins — следующий этап |
| R1, 2. Контраст показанной кнопки полосы в светлой теме | Правило `main`: сравнивать с полосой вкладок (1,21 при пороге 1,2) | Так сделано (R1) |
| R1, 3. Путь проекта в окне | На этапе R пути нет | Так сделано (R1) |
| R1, 4. Недавний проект | Открывается в этом же окне, пока окно одно на процесс | Так сделано (R1); несохранённый текст перед этим пишется или спрашивается (R6, `0161`) |
| R2, 1. Окно Git | Остаётся каркасом: журнал, ветки, коммит, консоль; фильтры и действия — следующий этап | Так сделано (R2) |
| R2, 2. Проверка нативных видов по манифестам | Включить после слияния R5, исключив виды следующего этапа по списку | Сделано (R6, `0161`) |
| R2, 3. Тесты плагинов без окна (около 220) | Перенести на `webcyclone_ui::testing` отдельной работой | Следующий этап |
| R2, 4. Слой всплывающих меню в корне окна | Сделать у R6 | Сделано (R6, `0161`) |
| R3, 1. Большие файлы | Пороги `0034` держатся на 10 и 100 тысячах строк; про 200 тысяч — замечание разработчикам Rune | Текст замечания — в отчёте этапа; отправка наружу — отдельное слово владельца |
| R3, 2. Цвета кода | Принять 17 видов токенов и цвета rune-kit | Так сделано (R3) |
| R3, 3. Вопрос перед закрытием без `editor.autosave` | Полоса во вкладке, пока нет окон вопросов | Так сделано (R3); тем же вопросом пользуются выход и смена проекта (R6) |
| R4, 1. `dialogs.confirm` плагина | Палитра из двух строк, «Cancel» первой | Так сделано (R4) |
| R5, 1. Обработчик нажатия без типа состояния в Rune | Замечание разработчикам Rune; пока кнопки вкладок — через `on_drag_any` | Текст замечания — в отчёте этапа |
| R5, 2. Тусклый цвет терминала | Как в `main`: ⅔ светлоты | Так сделано (R5) |
| R5, 3. `GUIDE.md` о нативных видах | Переписать под Rune | Следующий этап |

Это меняет допущение ТЗ «интерфейс на GPUI» (`0001`, строка 14: допущения ТЗ, GPUI среди них, действуют по умолчанию). Перенос идёт в ветке `rune`; `main` и выпуск на GPUI не трогаются, пока владелец не скажет иначе. **Эталон поведения** — приложение на GPUI в `main`: рабочая папка `/Users/max/personal/webcyclone` (ветка `main`, только читать) или `git show main:<путь>`. Станция переносит поведение и тесты своей поверхности оттуда.

## Цель этапа R и приёмка

Первая веха переноса — **та же программа `webcyclone` на Rune**: над тем же ядром (`core`, `plugin_host`, `plugin_engine`, встроенные плагины), без GPUI в ветке. Паритет со всеми окнами — не цель этого этапа (раздел «Что входит и что нет»).

**Переходное состояние ветки.** Пока станции волны не закончили, программа в `rune` умеет меньше, чем на `main`: это нормально, но после каждой станции она собирается, запускается и `ci.sh` проходит.

| Требование | Что значит |
| --- | --- |
| **RU-1.** В ветке нет GPUI | Ни одного крейта `gpui*`, `gpui-kit`, `gpui-component` в `Cargo.lock` и в манифестах репозитория; копии `third_party/gpui-base`, `gpui-component`, `gpui-pre-macos` и их правки (`third_party/patches`) удалены. Проверяет тест `ru1_the_branch_has_no_gpui` (читает `Cargo.lock`, манифесты, `third_party` и граф `cargo metadata`) |
| **RU-2.** Запуск | `webcyclone /путь/к/проекту` открывает окно с проектом на Rune: ядро, реестр, встроенные плагины, настройки и тема человека — как у приложения GPUI. Без пути — окно без проекта с кнопкой «Open Project…» |
| **RU-3.** Оболочка «острова» | Раскладка `0142` (зазор 6, поля 3, радиус 10, строка 24, шрифт 13): заголовок с кнопкой проекта, полосы кнопок, места слева, справа, внизу и в центре, строка состояния. Скругление карточек — обрезкой Rune (`clip_rounded`), без накладок по углам. Подложка — непрозрачный цвет заголовка темы, как в `main`; оформление окна (`ColorScheme`) следует теме. **Изменено 2026-12-23** по слову владельца (`0173`): было «системный материал `Sidebar` с оттенком темы отдельным слоем» |
| **RU-4.** Окна инструментов плагинов | Декларативные окна плагинов (дерево, таблица, форма, действия заголовка) рисуются и работают: Project открывает файлы, окна git показывают данные |
| **RU-5.** Редактор | Вкладки редакторов; открыть, править, сохранить файл через слой документов ядра (`0024`); подсветка грамматиками ядра; номера строк; каретка, выделение, IME, undo — средствами Rune |
| **RU-6.** Команды, клавиши, палитры | Команды и сочетания — из реестра ядра (`0009`); Find Action, Search Everywhere, Recent Files — непрозрачные карточки с затемнением окна, как в `main`, с пружиной входа и выхода. **Изменено 2026-12-23** по слову владельца (`0173`): было «матовое стекло (`backdrop_blur`)» |
| **RU-7.** Терминал | Окно терминала с оболочкой человека во вкладках, на модели терминала встроенного плагина |
| **RU-8.** Строка состояния и уведомления | Элементы строки состояния и карточки уведомлений — из служб ядра (`0030`, `0115`) |
| **RU-9.** Проверки — headless | На каждое утверждение — тест на `rune::Runtime` с `ruN_` в имени (`ru3_…`) и мутация; перенос тестов своей поверхности из `main` (прежнее требование в имени остаётся); сквозные сценарии `--script` с текстовыми эталонами дерева доступности; headless-бенчмарк с порогами; PNG `--snap` обеих тем — свидетельства, не эталон; `sh scripts/ci.sh` проходит на ветке `rune`. Настоящее окно — только для того, что headless не показывает (материал, меню и вкладки системы, IME, перетаскивание из Finder): короткий список со снимками `screencapture` в отчёте станции |
| **RU-10.** Документы | Решение и отчёт каждой станции; что не проверено — отдельным разделом |

Средства проверки (изменение 1):

| Средство Rune | Чем заменяет прежнее | Где в ветке |
| --- | --- | --- |
| Тесты на `rune::Runtime`: клики, клавиши, ввод текста, таймеры, раскладка (`find`, `presented`), без окна и экрана | Тесты на `TestAppContext` GPUI в `crates/app/tests`, `crates/ui`, `crates/editor` `main` | `crates/ui/src/testing.rs` (общий каркас), тесты модулей станций, `crates/app/tests/<поверхность>/` |
| Сквозные сценарии `--script` (tap, type, key с `cmd`/`shift`, wheel, drag) на виртуальных часах, `--tree` в конце | Проверки «руками в настоящем окне» и тесты окон macOS из `ci.sh` (`0043`) — там, где не нужен сам AppKit | `crates/app/tests/scenarios/` |
| Текстовые эталоны дерева доступности, перезапись `WEBCYCLONE_BLESS=1` | Снимки глазами; QA-4 (подписи для чтения с экрана) — проверкой дерева | `crates/app/tests/golden/`, `crates/ui/tests/golden/` |
| Headless-бенчмарк: CPU кадра, кадры в покое и в движении, первый кадр — release с `tooling` | Бенчмарк `0014`/`0034`, который забирал экран на 14–28 минут | `scripts/benchmark.sh`, пороги `scripts/benchmark/<станция>.txt` |

Приёмка этапа — у станции R6: ветка `rune` со всеми станциями, `ci.sh`, приёмка прежде всего headless, затем короткая проверка в настоящем окне macOS со снимками, отчёт `docs/plans/stage-r/report.md`.

## Архитектура

| Решение | Почему | Отвергнуто |
| --- | --- | --- |
| В ветке `rune` нет GPUI: `ui`, `view_api`, `app`, встроенные `git` и `terminal` переведены на Rune на месте, `editor` стал модулем `ui` (R3), тесты на GPUI удалены (эталон — `main`). Решение и раскладка — `0155` | Слово владельца (изменение 1) | Второй фронтенд рядом с приложением на GPUI (план до изменения 1) |
| Один workspace: Rune и ядро вместе | Проверено R0: `Cargo.lock` разрешается без конфликтов, у Rune 21 крейт crates.io без `links` (`0155`) | Отдельный workspace фронтенда |
| Логика `app`, перемешанная с GPUI, повторена без GPUI в `crates/ui/src/project.rs` в порядке `open_now` `main`; чего там пока нет — `0155`, раздел 3 | После удаления GPUI выносить «не ломая GPUI» нечего | — |
| Rune закреплён на ревизии `dev` `3ed4d2b45efce6b40c8e495059f2f972b6cf31e1` (одна для всех крейтов Rune: `rune`, `rune-kit`, при нужде `rune-theme-opencode`) | Rune — pre-release, `dev` не переписывается; эта ревизия проверена в `rune-demo` на toolchain 1.100.0 | Плавающая ветка |
| Модули окна разделены по станциям так, чтобы каждая правила свои файлы; общие точки (корневой вид, `poll`, клавиши, команды окна, сцены) R0 сделала заранее с заглушками | Пять веток сливаются в одну без конфликтов | Общий файл, который правят все |

### Что уже известно из прототипа (`rune-demo/src/bin/islands.rs`)

- Системный материал на macOS работает только в прозрачном окне (`WindowOptions::transparent(true)`), по умолчанию — не больше 4 на окно (`App::max_native_materials`).
- Заливка элемента с `system_material` на macOS **не рисуется** поверх стекла: оттенок темы — отдельный полупрозрачный слой над ним (проверено по пикселям настоящего окна).
- Материал следует оформлению macOS, а не теме приложения: тема приложения обязана менять `ColorScheme` окна (`Tx::set_color_scheme`), иначе светлая тема лежит на тёмном стекле.
- `system_material` размывает то, что **за окном**; стекло над содержимым окна (палитры, попапы) — `El::backdrop_blur`.
- `poll`, вернув `true`, только пересобирает вид; следующий кадр просит `Tx::wake_after(Duration::ZERO)`. Повторяющиеся анимации — `El::looping` (их ведёт рендерер, вид не пересобирается).
- Изменение не от ввода человека Rune применяет без анимации; нужна анимация — `Tx::animated()`.
- Стоимость кадра прототипа (release, headless, 2x): покой — 0 кадров; петли — около 0,02 мс CPU на кадр.

### Документация Rune

- Исходники и документы закреплённой ревизии: `/Users/max/.cargo/git/checkouts/rune-c9b805e9ed8a3730/3ed4d2b` — `README.md`, `crates/rune/README.md` (модель, раскладка, ключи, headless), `docs/api-index.md` (все методы `El`, `Cx`, `Tx`, `App`), `docs/kit-api-index.md` (rune-kit), `crates/rune-kit/README.md`, `examples/` (`examples/README.md` — указатель).
- Рабочие примеры в нашем стиле: `/Users/max/personal/rune-demo` — `src/bin/islands.rs` (главное окно WebCyclone: острова, материал, палитра, свечение, тесты на `Runtime`), `src/tabs/*.rs` (компоненты rune-kit, таблица, виртуальные списки, Markdown, Live-значения).

## Станции и волны

| Станция | Ветка, worktree | Решение | После | Что делает |
| --- | --- | --- | --- | --- |
| **R0. Фундамент** | `rune`, `webcyclone.worktrees/r0-rune` | `0155` | — | GPUI удалён из ветки, окно на Rune с островами-заглушками, ядро без GPUI, тема, швы для станций (раздел «Швы»), headless-каркас тестов, сценарии, эталоны, бенчмарк, RU-1, RU-2, `ci.sh` |
| **R1. Оболочка** | `r1-shell`, `…/r1-shell` | `0156` | R0 | RU-3 и RU-8: заголовок, кнопка проекта, полосы, места и их размеры, показ и скрытие, строка состояния, уведомления, материал и `ColorScheme` |
| **R2. Окна инструментов** | `r2-tool-windows`, `…/r2-tool-windows` | `0157` | R0 | RU-4: дерево, таблица, форма, заголовок окна с действиями, хост нативных видов; Project и окна git |
| **R3. Редактор** | `r3-editor`, `…/r3-editor` | `0158` | R0 | RU-5: вкладки, правка и сохранение, подсветка, номера строк, IME |
| **R4. Палитры** | `r4-palettes`, `…/r4-palettes` | `0159` | R0 | RU-6: команды и клавиши из реестра, Find Action, Search Everywhere, Recent Files |
| **R5. Терминал** | `r5-terminal`, `…/r5-terminal` | `0160` | R0 | RU-7: модель терминала без GPUI, вид на Rune |
| **R6. Сборка и приёмка** | `rune`, `…/r0-rune` | `0161` | R1–R5 | Слить R1–R5 в `rune`, `ci.sh`, приёмка RU-1–RU-10 headless и в настоящем окне, снимки, сверка покрытия тестов `main`, отчёт, что осталось — в план следующего этапа |

Номера решений забронированы за станциями: другой номер станция не берёт.

## Правила для всех станций

1. Первым делом станция R1–R5 вливает `rune` в свою ветку (`git merge rune`) и читает этот план целиком, свою строку таблицы и раздел «Швы».
2. Станция правит свои модули (раздел «Швы»). Общий файл — только в точке, которую R0 для неё оставила; если нужна другая — короткая правка с пометкой в отчёте.
3. **Диск.** Свободно около 98 ГБ. После R0 в ветке нет GPUI, и полная сборка маленькая (`target/debug` около 4 ГБ, release с `tooling` — 2,2 ГБ): станции собирают и тестируют весь workspace. Приложение на GPUI из `main` в своём worktree не собирать (15–22 ГБ): его код читать можно и так. Полный `sh scripts/ci.sh` — перед сдачей каждой станции и у R6.
4. Тесты — на `rune::Runtime` (headless, без окна), с `ruN_` в имени; мутация на каждое утверждение (как в прежних этапах). Сценарии `--script` и текстовые эталоны — по разделу «Швы». Снимки — `--snap` в `docs/plans/stage-r/evidence/`, имя начинается с кода станции (`r1-…`).
5. Документы — по-русски, как прежние: решение `docs/decisions/<номер>-…md`, отчёт `docs/plans/stage-r/report-<станция>.md` (что сделано, проверки, что не проверено, вопросы владельцу; какие тесты `main` перенесены, какие нет и почему). Комментарии в коде — по-английски, как в репозитории.
6. Коммиты — в свою ветку, по-английски, в стиле `git log`; в конце сообщения строка `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Не пушить, в `main` не вливать. R1–R5 в `rune` не вливают — это делает R6.
7. Контракт плагинов (WIT) и API для агентов этап не меняет. Нужна правка — вопрос владельцу в отчёте, а не правка.
8. В конце станция сообщает исход канвасу: `report-outcome --outcome succeeded` только когда приёмка её строки выполнена и проверена, иначе `--outcome failed --note "<почему>"`.

## Швы

Написано станцией R0 (`0155`). Всё ниже есть в ветке `rune`, собирается и проходит тесты; заглушки станций помечены в своих файлах словами «What R0 left here».

### 1. Крейты и модули

| Путь | Чей | Что |
| --- | --- | --- |
| `crates/ui/src/window.rs` | R0 (станции не правят) | Корневое окно: `State`, `view`, `poll`, `on_key`, `run_command`, `Done`, `Scene`, `scenes()`, `app(state)` — приложение Rune для программы и для тестов |
| `crates/ui/src/project.rs` | R0 | Сборка проекта без GPUI: `Startup`, `Project` (части ядра), `Requests` (что ядро просит у окна), `open` |
| `crates/ui/src/runtime.rs`, `bell.rs` | R0 | Среда выполнения ядра (`ThreadPool`, `ProjectRuntime`); путь от ядра к окну: `Bell`, `Inbox`, `forward` |
| `crates/ui/src/theme.rs`, `look.rs`, `fonts.rs` | R0 (R1 может дописывать `look.rs`) | Тема (`current`, `ThemeChanges`, `THEME_SETTING`, `LIGHT_THEME` и `DARK_THEME` по оформлению системы — `0161`), размеры `0142` в точках, шрифты и шрифт кода из настроек |
| `crates/ui/src/plugin.rs`, `key_contexts.rs`, `commands/`, `messages.rs` | R0, тот же код, что в `main` | Плагин `ui` (настройки и команды окна, поиска), ключи контекста, `CommandRunner`, очередь сообщений |
| `crates/ui/src/testing.rs` | R0 (станции могут дописывать помощники в конец файла) | Headless-каркас тестов (раздел 4) |
| `crates/ui/src/shell/` | **R1** | Заголовок, полосы, места, острова, подложка, строка состояния, карточки, буфер обмена |
| `crates/ui/src/tool_windows/` | **R2** | Служба `tool-windows` (`service.rs`, тот же код) и содержимое окон, хост нативных видов |
| `crates/ui/src/editor/` | **R3** | Вкладки и редактор; сторона редактора слоя документов (`editors()`) |
| `crates/ui/src/palettes/` | **R4** | Раскладка клавиш в окне, Find Action, Search Everywhere, Recent Files, More Tool Windows, списки выбора плагинов |
| `crates/ui/src/terminal/` | **R5** | Что окну нужно для терминала (клавиши, которые окно держит, ссылки на файлы) |
| `crates/view_api/src/` | R0; **R2** дописывает хост видов, **R5** пользуется | `NativeView`, `NativeViews`, `Factory`, `MainThreadCommands`, `Look` |
| `crates/builtin/terminal/src/views/` | **R5** | Вид терминала на Rune (`NativeView`), сейчас — пустой `NativeViews` |
| `crates/builtin/git/src/views/` | **R2** (окно Git), остальное — следующий этап | Виды git на Rune, сейчас — без фабрик |
| `crates/app/src/` | R0 | Программа: `cli.rs` (флаги Rune после `--`), `builtin.rs` (встроенные плагины), `lib.rs` (`startup`, `window_state`, `run`), `ctl.rs` |
| `crates/app/tests/<поверхность>/main.rs` | станция поверхности | Интеграционные тесты со встроенными плагинами: `crates/app/tests/support/mod.rs` — общий помощник (`#[path = "../support/mod.rs"] mod support;`) |

### 2. Корневое окно и места подключения

Каждый модуль станции уже отдаёт эти функции с такими подписями (`crates/ui/src/window.rs` их зовёт; менять подпись — только с пометкой в отчёте):

| Модуль | Состояние в `State` | Что зовёт корень |
| --- | --- | --- |
| `shell` | `s.shell: Shell` (`Shell::of(&Project, &Bell)`; сейчас `shown` — показанные окна инструментов, `messages`) | `window(s, cx, editors) -> El` — вся рамка вокруг содержимого центрального острова; `overlay(s, cx) -> Option<El>` — карточки; `messages(s, Vec<Message>, tx) -> bool`; `tool_window_moves(s, &[Move], tx) -> bool` (`show`/`toggle` плагинов); `clipboard(s, ClipboardRequest, tx)`; `poll`, `on_key`, `run` |
| `tool_windows` | `s.tool_windows: ToolWindows` (`native_views: Vec<NativeViews>` встроенных плагинов) | `content(s, cx, id) -> El` — содержимое окна `id` в его месте (зовёт оболочка); `requests(s, Pending, tx) -> bool` (`refresh`, `select`); `poll`, `on_key`, `run` |
| `editor` | `s.editor: Editor` | `view(s, cx) -> El` — содержимое центрального острова; `editors() -> Arc<dyn Editors>` — сторона редактора слоя документов (зовёт `project::open`); `poll`, `on_key`, `run` |
| `palettes` | `s.palettes: Palettes` (`waiting` — запросы списков выбора) | `overlay(s, cx) -> Option<El>`; `pick_lists(s, Vec<PickRequest>, tx) -> bool`; `on_key` — **первым** из всех (раскладка клавиш ядра); `poll`, `run` |
| `terminal` | `s.terminal: Terminal` | `poll`, `on_key`, `run`; сам вид терминала — `NativeView` встроенного плагина через хост R2 |

- `poll(s, now, tx) -> bool` каждой станции зовётся на каждом кадре после того, как корень раздал ящики ядра; `true` — вид пересобирается.
- `run(s, command, args, tx) -> Done`: команда плагина `ui`, которую делает окно (`MAIN_THREAD` в `plugin.rs` и команды поиска): `Done::Did(результат)` — станция её сделала, `Done::NotMine(args)` — нет. Корень спрашивает станции по очереди R1, R2, R3, R4, R5; не сделанная никем — ошибка `ui.no-window` плагину. Какие команды чьи: R1 — `ui.hide-active-tool-window`, `ui.hide-all-tool-windows`, `ui.jump-to-last-tool-window`, `ui.stretch-tool-window`, `ui.shrink-tool-window`, `ui.focus-editor`, `ui.show-background-operations`; R2 — `ui.expand-selected`, `ui.collapse-all`, `ui.show-cut`, `ui.next-tool-window-tab`, `ui.previous-tool-window-tab`; R3 — `ui.next-tab`, `ui.previous-tab`, разделения (`ui.split-and-move-*`, `ui.move-to-next-split`, `ui.next-split`, `ui.previous-split`); R4 — `ui.find-action`, `ui.search-everywhere`, `ui.go-to-file`, `ui.go-to-symbol`, `ui.more-tool-windows`, `ui.find-in-files`, `ui.open-in-find-window`; `ui.open-settings`, `ui.open-keymap-file`, `ui.open-settings-file` — следующий этап (окно настроек).
- Шов «открыть файл на строке» для R2 (Project), R4 (палитры) и R5 (пути в терминале) делает R3: команда (как `editor.open-file` в `main`, её id и параметры — из `git show main:crates/editor/src/plugin.rs`) или служба ядра — R3 называет её в отчёте; до слияния станции зовут её через реестр по id (`project.runner.execute_by_person(...)`), не прямым вызовом модуля R3.
- Новое поле в `State` — только внутри своей структуры (`Shell`, `ToolWindows`, …), не в корне.

### 3. Что брать у ядра

`s.project: Option<Project>` (`crates/ui/src/project.rs`). Поля и откуда они:

| Поле `Project` | Тип и путь | Кому |
| --- | --- | --- |
| `registry` | `webcyclone_core::Registry` — вклады всех плагинов: `all::<ToolWindow>()`, `find::<Theme>(id)`, `text(plugin, key, "en")` (строки плагинов), `subscribe()` | все |
| `calls`, `runner` | `Calls`, `commands::CommandRunner` (`run(command, &ContextKeys)`, `execute_by_person`, `catalog().commands(&ContextKeys, "en")`) | R4, все кнопки |
| `keymap` | `KeymapStore` (`keymap()`, `subscribe()`; `webcyclone_core::{Keystroke, Keys, ContextKeys, typing_context_keys, double_tap_interval}`) | R4 |
| `settings` | `SettingsStore` (`get` через `api::settings::Settings as _`, `set(SettingsLayer::User, key, value)`, `subscribe()`) | все |
| `services.status_items` | `StatusItems` (`0030`) | R1 |
| `services.notifications` | `NotificationStore` (`0030`, `HIDES_AFTER`) | R1 |
| `operations`, `services.background` | `Operations` (`ShownOperation`, `0115`) | R1 |
| `services.search` | `PluginSearch` (Search Everywhere, Find in Files, `0028`) | R4 |
| `services.diagnostics`, `services.decorations`, `services.vcs` | `DiagnosticsStore`, `DecorationsStore`, `VcsStore` (статусы файлов, база для меток) | R3, R2 (статусы в дереве) |
| `documents` | `webcyclone_core::documents::DocumentService` (`0024`); сторона редактора — `editor::editors()` | R3 |
| `terminals`, `processes` | `Arc<dyn Terminals>`, `SystemProcesses` | R5 |
| `watcher` | `ProjectWatcher` (`subscribe()`) | R3, R2 |
| `trust` | `ProjectTrust` (из файла доверенных проектов человека, как в `main`; вопроса доверия нет) | все, кто запускает программы |
| `host` | `webcyclone_core::api::Host` — службы, как их видят плагины | R2 (окна плагинов), R5 |
| `messages` | `messages::Messages` (`command_failed`, `not_used`) | все: сказать человеку об ошибке |
| `root`, `paths` | корень проекта как дан, `ProjectPaths` | все |

Что ядро просит у окна, приходит в `poll` уже разобранным по станциям (`window::poll`); подписку на своё (статусы, уведомления, раскладку…) станция заводит в `Xxx::of(project, bell)` через `bell::forward(&*project.runtime, bell, источник, |s| Box::pin(s.next()))` и разбирает свой `Inbox` в своём `poll`: тогда окно в покое не рисует, а событие ядра будит его.

Чего в ядре для станций нет (не обходить молча — в отчёт): модели редактора без GPUI (верёвка, выделение, сгибы — были в `crates/editor` на gpui-kit; R3 берёт `rune::TextEdit`/`code_editor` или переносит из `main` логику без GPUI); подсветки (в `main` — highlighter gpui-kit и `tree-sitter-*`; грамматики плагинов — `crates/editor/src/plugin_grammar.rs` `main`); модели дерева окна инструментов (`crates/ui/src/tool_windows/elements.rs` `main` — логика ленивых уровней перемешана с GPUI, R2 переносит); палитры цветов кода тёмной темы (`crates/ui/src/themes/syntax.rs` `main`, R3).

### 4. Как поднять ядро в тесте

```rust
use webcyclone_ui::{State, testing::{TestProject, headless, settle, wait_until, click, tree_text, golden}};

// Только плагины ядра (тесты в crates/ui): TestProject::new().
// Со встроенными плагинами (тесты в crates/app/tests): support::project().
let project = TestProject::new()
    .file("src/a.ts", "export const a = 1;\n")
    .settings("[ui]\ntheme = \"themes.dark\"\n");
let mut rt = headless(State::opening(project.startup(), None), false);
wait_until(&mut rt, "the project is open", |s| s.project.is_some());
settle(&mut rt, 2);
assert!(rt.find("island-editors").is_some());
golden(env!("CARGO_MANIFEST_DIR"), "r3-empty-editor", &tree_text(&rt));
```

- `TestProject` — временная папка проекта и временная конфигурация (никогда не конфигурация человека), без сети, секреты в памяти, `PATH` системы. `with_plugins(register, register_with_views)` — плагины теста; образец плагина с окном и нативным видом — `testing::{sample_plugin, register_sample, sample_views}`.
- `headless(state, dark_system)` — `App::headless_runtime` того же приложения, что запускает программа: вид, `poll`, клавиши, сцены. Ядро работает на настоящих потоках: ждать его — `wait_until` (кадры и короткие паузы, 20 с); виртуальные часы Rune — `settle(rt, n)`.
- Ввод: `click(rt, key)`, `rt.pointer_down/up`, `rt.key(KeyEvent)`, `rt.update(|s, _| …)`; запросы: `rt.find`, `rt.presented`, `rt.system_materials()`, `rt.animating()`, `rt.accessibility_json()`.
- Образцы — по одному тесту в каждом модуле станции (`crates/ui/src/<модуль>/tests.rs`) и `crates/app/tests/startup/main.rs` (RU-2).

### 5. Сцены, сценарии, эталоны, снимки

- **Сцены** (`--scene`, `--list-scenes`): `pub const SCENES: &[Scene]` своего модуля (`Scene = (&str, fn(&mut State))`), имена с кодом станции (`r1-…`). Сцены R0: `default`, `light`, `dark`, `flat` (после `0173` — то же окно, что `default`); `window::set_dark(s, dark)` — тема сцены. Сцена получает состояние окна, уже открывшего проект командной строки.
- **Сценарии**: `crates/app/tests/scenarios/<станция>-<имя>.json` — скрипт `--script` Rune; флаги — `<имя>.flags` (по одному в строке, например `--scene` и `dark`, или `--realtime` для сценария, который ждёт ядро на настоящих потоках; без файла — `--settle`). Тест `ru9_every_scenario_ends_as_its_golden_text` (`crates/app/tests/scenarios/main.rs`) играет каждый на проекте `crates/app/tests/fixtures/sample` и сравнивает дерево доступности в конце с `crates/app/tests/golden/scenario-<имя>.txt`. Новый сценарий — новые файлы, код не правится. Образцы — `r0-window`, `r0-window-dark`.
- **Эталоны**: `testing::golden(env!("CARGO_MANIFEST_DIR"), имя, текст)` → `<крейт>/tests/golden/<имя>.txt`; `WEBCYCLONE_BLESS=1 cargo test …` пишет их, diff смотрится до коммита. Текст дерева — `testing::tree_text(&rt)` (дерево доступности без координат). Имя — с кодом станции.
- **Снимки** (свидетельства): `target/debug/webcyclone crates/app/tests/fixtures/sample -- --scene <сцена> --snap docs/plans/stage-r/evidence/<станция>-….png --settle` с `WEBCYCLONE_CONFIG_DIR` и `HOME` на временную папку. Без окна материал рисуется плоским оттенком.

### 6. Бенчмарк

`scripts/benchmark.sh` (~~шаг `ci.sh`~~ **заменено `0172`**: идёт при выпуске, из `scripts/package-macos.sh`): release с `--features tooling`, сцены на проекте-образце, 120 кадров, числа из отчёта Rune против порогов файлов `scripts/benchmark/<станция>.txt` (строка: `<сцена> <число> <предел> [флаги Rune]`; числа: `first-frame`, `cpu-p95`, `cpu-p99`, `animating-frames`). R0 держит: окно в покое — 0 кадров в движении, CPU кадра p95 ≤ 2 мс (измерено 0,07), первый кадр ≤ 50 мс (2,5–11). Что держат станции (пороги — из `0034` и брифов):

| Станция | Числа |
| --- | --- |
| R1 | Покой — 0 кадров в движении; занятость (`El::looping`) — CPU кадра p95; уведомление входит и выходит без лишних кадров после покоя |
| R2 | Прокрутка дерева и таблицы на 100 тысяч строк — CPU кадра p95/p99 (≤ 16,7 мс) |
| R3 | Открытие и прокрутка файла на 10 и 200 тысяч строк, ввод символа p50/p99 (пороги `0034`) |
| R4 | От последней клавиши до кадра со списком ≤ 100 мс (`0028`) |
| R5 | Вывод 10 тысяч строк — время до кадра |

Ввод → кадр на виртуальных часах: скрипт с метками (`{"type": "mark"}`) и флаг `--trace` Rune; если станции нужно новое число в `benchmark.sh` — короткая правка с пометкой в отчёте.

### 7. Тесты `main` по поверхностям

Пути — в `main` (`git show main:<путь>`, `/Users/max/personal/webcyclone`). Станция переносит то, что относится к её поверхности, на `rune::Runtime` (прежнее требование в имени остаётся, добавляется `ruN_`); что не переносится — список с причиной в отчёте. R6 сверяет покрытие.

| Станция | Тесты `main` |
| --- | --- |
| R1 | `crates/app/tests/shell/` (`islands`, `look`, `stripes`, `status_bar`, `messages`, `operations`, `themes`, `tabs`, `responsiveness`), `crates/app/tests/application/{interface,window_events,project_window,project_switcher,themes,visible,refused,not_true,finishing}.rs`, `crates/app/tests/builtin/themes.rs` (контраст тем), тесты модулей `crates/ui/src/{main_window,dock,look,title_bar,stripes,status_bar,notification_cards,operations,messages,write_refusal,file_statuses}` |
| R2 | `crates/app/tests/shell/{form,table,actions,contexts}.rs`, `crates/app/tests/application/{native_views,table_form,project_menu,git_log,git_log_filters,git_branches,git_console,branches,sample_vcs,reading,vcs}.rs` и `vcs/`, `crates/app/tests/builtin/{project_tree,project,git,scale}.rs` и `git/`, тесты `crates/ui/src/tool_windows/` и `crates/view_api` |
| R3 | Тесты `crates/editor/src/` (весь крейт), `crates/app/tests/application/{documents,editor_actions,editor_font,editor_splits,splits,plugin_grammar,diff}.rs`, редакторные части `crates/app/tests/lsp/` (`editor`, `marks`, `places`, `navigation`, `on_disk`) |
| R4 | `crates/app/tests/commands/`, `crates/app/tests/shell/main_thread.rs`, `crates/app/tests/application/{find_action,keyboard,keymap,double_tap,search,find_in_files,navigation,structure,pick_lists}.rs`, `crates/app/tests/builtin/{search,search_scale}.rs`, тесты `crates/ui/src/{search,pick_lists,navigation,find_action,commands,double_tap,key_contexts}` |
| R5 | `crates/app/tests/application/{terminal,terminal_keys,terminal_real,terminal_safety,played_shells,agent}.rs`, тесты `crates/builtin/terminal/src/views/` |
| Следующий этап | `control*`, `plugins*`, `port*`, `recording`, `replay`, `permissions`, `trust`, `rust_compiler`, `agent_changes`, `faces`, `recipes`, `review_*`, `acceptance*`, `startup*`, `after_quit`, `quit_recording`, `projects`, `project_windows`, `settings_window`, `menu`, `benchmark`, `examples`, `plugin_sandbox*`, `third_party`, `seams`, `contract_points`, `window_gate`, `plugin_services`, `plugins_clock`, `plugins_window`; каталоги `crates/app/tests/{control,control_calls,lsp (кроме редакторных частей),plugin_api,projects,restore,settings,system_keys,system_tabs.rs,window.rs,runtime.rs}`, `crates/app/tests/builtin/{plugins,registration}.rs` |

Тесты ядра, хоста плагинов и встроенных плагинов без GPUI (`crates/core`, `crates/plugin_host`, `crates/builtin/*/src`) остались в ветке и проходят.

### 8. Сборка и тесты станции

```sh
cargo build -p webcyclone-app                                  # программа (target/debug/webcyclone)
cargo test -p webcyclone-ui --features testing <модуль>::       # тесты своего модуля
cargo test -p webcyclone-app --test <поверхность>               # интеграционные со встроенными плагинами
cargo test -p webcyclone-app --test scenarios                   # сценарии и их эталоны
cargo test -p webcyclone-app --test policy                      # RU-1, архитектура, строки, лицензии
cargo clippy --workspace --all-targets --locked -- -D warnings
sh scripts/benchmark.sh                                         # headless-бенчмарк (release)
CARGO_INCREMENTAL=0 sh scripts/ci.sh                            # перед сдачей
```

### 9. Общие файлы и точки, которые станция может трогать

- `crates/ui/Cargo.toml`, `Cargo.toml` (корень), `Cargo.lock` — новая зависимость своей поверхности; конфликт `Cargo.lock` при слиянии решает R6 пересборкой. Зависимость встроенного плагина сверх `plugin-api`/`view-api` — строка в `ALLOWED_TO_PLUGINS` (`crates/app/tests/policy/architecture.rs`): R5 добавит `("webcyclone-builtin-terminal", "rune")`, R2 — `("webcyclone-builtin-git", "rune")`, если окно Git рисуется в плагине. Новые зависимости — в лицензиях (`sh scripts/update-licenses.sh`) и `deny.toml`.
- Строки (QA-4): `crates/ui/locales/en.toml` — раздел своей поверхности (R1 `[shell]`, `[status_bar]`, `[notifications]`; R2 `[tool_windows]`; R3 `[editor]`; R4 `[palettes]`, `[search_everywhere]`, `[find_action]`; R5 — `crates/builtin/terminal/locales/en.toml`). Тексты, которых в ветке нет, но которые были в `main`, — копировать оттуда. Тест `qa4_every_used_string_has_an_english_text_and_every_text_is_used` требует, чтобы каждый текст был использован.
- `crates/ui/src/testing.rs` — помощники в конец файла; `crates/ui/src/look.rs` — новые размеры (R1, R2).
- `crates/app/tests/support/mod.rs` — помощники в конец файла.
- `scripts/benchmark/<станция>.txt`, `crates/app/tests/scenarios/<станция>-*`, `crates/app/tests/golden/` — свои файлы.

## Что входит и что нет

| Входит | Не входит (следующий этап) |
| --- | --- |
| Главное окно проекта: оболочка, окна плагинов, редактор, палитры, терминал, строка состояния, уведомления | Окно настроек, окно приветствия, окно Plugins, диалоги доверия и разрешений |
| Обе темы, материал, `ColorScheme` | Дифф, окно Commit, журнал и ветки git как нативные виды (если они не декларативные) |
| Тесты, сценарии, эталоны, headless-бенчмарк, снимки, отчёты, `ci.sh` | Completion, hover и сигнатуры LSP в редакторе — по возможности у R3, иначе — дальше |
| | Сторонние плагины и их хост в окне, записи и порты плагинов, API управления для агентов |
| | Системные вкладки окон и меню (`0043`), несколько окон проектов, восстановление проектов, список недавних |
| | Выпуск и `.dmg`, бенчмарк с экраном (старт до кадра на экране, память с графикой) |

## Риски

- **Редактор.** Редактор GPUI — тонкий форк gpui-kit с правками скорости (`0020`, `0023`); в ветке его нет. У Rune есть `TextEdit` и `rune-kit` `code_editor`; дотянут ли они до файлов в сотни тысяч строк — не проверено. R3 меряет и пишет.
- **Перенос тестов.** Тесты `crates/app/tests` `main` — около 109 тысяч строк на GPUI (130 тысяч со всем остальным на GPUI): их перенос делится между станциями по поверхностям (раздел «Швы», 7), что не перенесено — в отчётах, R6 сверяет покрытие таблицей.
- **Логика в `app`.** Сборка проекта повторена без GPUI (`0155`, раздел 3): то, что в `main` делали сессии, проекты процесса, сторонние плагины, — пока не в ветке.
- **Rune — pre-release**, pull request не принимает: ошибки Rune — в отчёт и issue, обход — у себя.
- **Headless и настоящее окно расходятся** там, где решает система: материал (headless рисует плоский оттенок), меню, IME, перетаскивание. Это короткий список проверок в настоящем окне у каждой станции и у R6. Приёмка добавила ещё одно расхождение: окно в покое кадров не рисует, а headless-тест рисует их подряд, поэтому ожидание без просьбы о кадре видно только в окне (`0161`, раздел 3). Выход из программы проверяют в настоящем окне и с повторами.
