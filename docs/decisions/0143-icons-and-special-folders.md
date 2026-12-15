# 0143. Значки эталона и особые папки дерева (UI-18, UI-19)

Дата: 2026-12-15. Статус: сделано станцией «Значки и особые папки» шага 6а (ветка `s6a-theme`) по слову владельца и решениям оркестратора 12, 13 и 17 плана `docs/plans/stage-6a.md` («Дополнение от 2026-12-15»); вопросы к владельцу — в отчёте `docs/plans/stage-6a/report-icons.md`. Требования: **UI-18 (новое)** — значки как у эталона, типы файлов цветные; **UI-19 (новое)**, часть «особые папки» — подкрашенный фон строк того, что не относится к самому проекту, подпись `library root`, скрытая `.git`. Затронуты UI-5 (значки, контраст тем), PL-4 (версия контракта), QA-3 (лицензии), GIT-1 (описание строки для читателя экрана), AR-3 (дерево не обращается к плагину git). Контракт плагинов: добавка, **0.4.2**.

## Слово владельца

«Сделай такие же значки, как в [эталоне]» — со снимком окна эталона целиком; из сравнения оркестратора — пункты 5 (цветные значки типов файлов) и 6 (особые папки: фон строки, подпись «library root», скрытая `.git`). Оркестратор: источник — только открытый репозиторий платформы эталона, тот же и на том же коммите, что дал цвета (`0139`); имена значков контракта остаются, новые имена, без которых значок не поставить, — добавкой в контракт (решение 13 плана; им же закрыт вопрос 2 отчёта `report-tree.md`).

## Источник

IntelliJ IDEA Community Edition, <https://github.com/JetBrains/intellij-community>, коммит `6d897c3622f6f81ebe38609652c94453d115b8fa` (2026-12-14). Станция взяла файлы разреженным клоном этого коммита (`git fetch --depth 1 --filter=blob:none`, без входа и без сведений о владельце). Из установленной программы и закрытых плагинов не взято ничего.

| Откуда в репозитории | Что взято |
| --- | --- |
| `platform/icons/src/expui/` (`toolwindows`, `general`, `nodes`, `fileTypes`, `status`, `run`, `codeInsight`) | 112 файлов: окна, кнопки, стрелки, папка, типы файлов, символы, важность |
| `plugins/terminal/resources/icons/expui/toolwindow/` | значок окна Terminal (16 и 20 px): в платформе его нет |
| `platform/dvcs-impl/shared/resources/icons/new/branchLabel.svg` | метка (`tag`) |
| `platform/vcs-impl/resources/icons/new/stash.svg` | `stash` |

Все 120 файлов лежат в `crates/ui/assets/icons/reference/` под своими путями в репозитории эталона и вшиваются в приложение (`crates/ui/src/icons.rs`, `REFERENCE`). Раздел `NOTICE` «The icons of the interface».

### Лицензия

Проверено по репозиторию на том же коммите:

- **у каждого взятого файла** первая строка — комментарий «Copyright 2000-20xx JetBrains s.r.o. and contributors. Use of this source code is governed by the Apache 2.0 license.»; в каталоге `expui` такой заголовок у 1666 файлов из 1749; файлы без заголовка (`fileTypes/bazel.svg`, `c.svg`, `cpp.svg`, `Csharp.svg`, `h.svg`, `jenkins.svg`, `jupyter.svg`, `rst.svg`, `swiftLang.svg`, `vue.svg`, `nodes/word.svg` и другие) не взяты. Тест `ui18_qa3_every_picture_is_of_the_reference_or_of_our_own` держит заголовок у каждого вшитого файла;
- **`icon-robots.txt`** (в `platform/icons/src`, `expui`, `expui/toolwindows`, `nodes`, `general`, `actions`, у значков терминала и `dvcs`) — указания инструменту синхронизации значков (`merge`, `mergeAdd`, `skip`, `deprecated`, `forceSync`), а не условия использования; `platform/icons/OWNERSHIP` — команда-владелец (`IJPL UI`); файлов лицензий рядом со значками нет;
- корневые `LICENSE.txt` (условия сборок «JetBrains Open-Source Build Terms», версия 1.3, которые называют код открытых сборок открытым ПО под Apache 2.0) и `NOTICE.txt` — те же, что у цветов (`0139`); текст `NOTICE.txt` эталона — в разделе `NOTICE`.

**На чём основано использование.** Файлы значков сами говорят, что их использование регулирует Apache 2.0; WebCyclone тоже под Apache 2.0. По разделу 4 лицензии: заголовок каждого файла сохранён, изменённые файлы помечены второй строкой «Changed for WebCyclone: …», `NOTICE` получил раздел (откуда, какие, коммит, чьи права, лицензия, текст `NOTICE.txt`, что изменено); тест политики `ui18_qa3_notice_names_the_source_of_the_icons_of_the_reference` его держит.

**Что неясно.** Значки — рисунки, по которым узнают продукт эталона; Apache 2.0 (раздел 6) не даёт прав на товарные знаки, а внешний вид продукта лицензия не обсуждает. Поэтому не взяты рисунки, которые сами — знаки чужих проектов (git в `gitignore.svg`, Docker, Vue, Jenkins, Eclipse, Bazel), и нигде в продукте не названы эталон и его название; знак JetBrains не используется. Показать юристу вместе с вопросами `0139` и `0017` (вопрос 4).

## Как рисуется значок

| Вид | Значки | Как |
| --- | --- | --- |
| Одного цвета (маска) | окна на полосе, кнопки заголовков, стрелки дерева, `branch`, `tag`, `stash`, `plugin`, состояния плагина | Файл источника — маска; цвет — тон роли (`icons::Tone`) в теме, у кнопки полосы с фокусом — передний цвет акцента. Цвета тонов `Plain`, `Blue`, `Green`, тёмный `Red` — палитры значков эталона (`#6C707E`/`#CED0D6`, `#3574F0`/`#548AF7`, `#208A3C`/`#57965C`, `#DB5C5C`); жёлтый, фиолетовый, бирюзовый и светлый красный прежние: цвета эталона ниже 3:1 на светлых фонах |
| Своих цветов | папка, типы файлов, символы, важность | Рисунок светлой темы — `<имя>.svg`, тёмной — `<имя>_dark.svg` эталона (у CSS один на обе). Растрируется один раз при первой отрисовке, вдвое крупнее (как маски), и рисуется как картинка (`img`, `ImageSource::Render`) — без мигания при появлении |
| 20 px | кнопки полосы (`look::STRIPE_ICON`) | Окна, у которых эталон рисует вариант `@20x20`, берут его от `icons::LARGE` (20 px) |

Размеры — из `crates/ui/src/look.rs` (строки дерева 16 px, полоса 20 px). Кнопка заголовка окна (`Button::xsmall`) рисовала значок 12 px; теперь 16 px — раздел «Мелочи вида».

## Наши имена → файлы источника

Пути без префикса — от `platform/icons/src/expui/`. «Маска» — одного цвета, тон в скобках; «цвета» — свои цвета, со вторым файлом `_dark`.

| Имя контракта или место | Файл | Вид |
| --- | --- | --- |
| `action-icon.project` | `toolwindows/project.svg`, `@20x20` | маска (Plain) |
| `structure` | `toolwindows/structure.svg`, `@20x20` | маска |
| `problems` | `toolwindows/problems.svg`, `@20x20` | маска |
| `find` | `toolwindows/find.svg`, `@20x20` | маска |
| `search` | `general/search.svg` | маска |
| `settings` | `general/settings.svg` | маска |
| `refresh` | `general/refresh.svg` | маска |
| `expand-all` | `general/expandAll.svg` | маска |
| `collapse-all` | `general/collapseAll.svg` | маска |
| `previous`, `next` | `general/up.svg`, `general/down.svg` | маска |
| `close` | `general/close.svg` | маска |
| кнопка Hide заголовка (не имя контракта) | `general/hide.svg` — раздел «Мелочи вида» | маска |
| `run` | `run/run_stroke.svg` — контур того же треугольника, что `run/run.svg` | маска (Green) |
| `stop` | `run/stop_stroke.svg` | маска (Red) |
| `branch` | `general/vcs.svg` | маска |
| `tag` | `platform/dvcs-impl/shared/resources/icons/new/branchLabel.svg` | маска |
| `stash` | `platform/vcs-impl/resources/icons/new/stash.svg` | маска |
| `package` (окно npm, пакеты) | `toolwindows/dependencies.svg`, `@20x20` | маска |
| `script` | `general/runAnything.svg` | маска |
| `terminal` | `plugins/terminal/resources/icons/expui/toolwindow/terminal.svg`, `@20x20` | маска |
| `commit` | `toolwindows/commit.svg`, `@20x20` | маска |
| `history` (окно Git) | `toolwindows/vcs.svg`, `@20x20` — так эталон рисует окно системы контроля версий | маска |
| `plugin` | `nodes/plugin.svg`, **изменён**: без заливки | маска |
| `locked` | `general/locked.svg` | маска (Yellow) |
| `draft` | `general/edit.svg` | маска (Purple) |
| `sleeping`, `disabled`, `frozen` | Lucide `moon`, `power-off`, `snowflake`: у эталона нет | маска (Blue, Plain, Teal) |
| **`add`** (0.4.2) — New File or Directory… | `general/add.svg` | маска |
| **`locate`** (0.4.2) — Select Opened File | `general/locate.svg` | маска |
| стрелки узлов дерева | `general/chevronDown.svg`, `general/chevronRight.svg` | маска |
| стрелка кнопки проекта, ветка в списке проектов (UI-9) | `general/chevronDown.svg`, `general/vcs.svg` | маска |
| «занято» | Lucide `loader-circle` | маска |
| метки наследования (NAV-8) | `gutter/implementedMethod.svg`, `implementingMethod.svg`, `overridenMethod.svg`, `overridingMethod.svg` — раздел «Мелочи вида» | цвета |
| `icon.directory`, `symbol-kind.directory` | `nodes/folder.svg` | цвета |
| `symbol-kind.file` | `fileTypes/anyType.svg` | цвета |
| `module` | `nodes/package.svg` | цвета |
| `class`, `interface`, `enum`, `function`, `method`, `constructor`, `property`, `variable`, `constant` | `nodes/<то же имя>.svg` | цвета |
| `type-alias` | `nodes/type.svg` | цвета |
| `enum-member` | `nodes/field.svg` | цвета |
| `type-parameter` | `nodes/parameter.svg` | цвета |
| `keyword` | `nodes/textArea.svg` | цвета |
| `text` | `fileTypes/text.svg` | цвета |
| `severity.error`, `warning`, `information` | `status/error.svg`, `status/warning.svg`, `status/info.svg` | цвета |
| `severity.hint` | `codeInsight/intentionBulbGrey.svg` | цвета |

### Типы файлов (`icon.file`)

Сначала имя файла, затем расширение (без учёта регистра). Все — цвета.

| Имя или расширение | Файл |
| --- | --- |
| `.ts`, `.mts`, `.cts` | `fileTypes/typeScript.svg` — в открытом каталоге есть |
| `.js`, `.mjs`, `.cjs` | `fileTypes/javaScript.svg` — в открытом каталоге есть |
| `.tsx` | **свой рисунок** `file-tsx.svg`: синий квадрат TypeScript с `TX` |
| `.jsx` | **свой рисунок** `file-jsx.svg`: жёлтый квадрат JavaScript с `JX` |
| `.scss`, `.sass` | **свой рисунок** `file-scss.svg`: фиолетовый квадрат шкалы эталона с `SC` |
| `.json`, `.jsonc`, `.json5` | `fileTypes/json.svg` |
| `.css` | `fileTypes/css.svg` (один на обе темы) |
| `.html`, `.htm`, `.xhtml` | `fileTypes/html.svg` |
| `.md`, `.markdown`, `.mdx` | `fileTypes/markdown.svg` |
| `.yaml`, `.yml` | `fileTypes/yaml.svg` |
| `.toml` | `fileTypes/toml.svg` |
| `.xml`, `.xsd`, `.xsl`, `.plist` | `fileTypes/xml.svg` |
| `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.ico`, `.bmp`, `.svg`, `.avif`, `.tif`, `.tiff` | `fileTypes/image.svg` |
| `.txt`, `.text`, `.log`, `.lock` | `fileTypes/text.svg` |
| `.sh`, `.bash`, `.zsh`, `.fish`, `.command` | `fileTypes/shell.svg` |
| `.sql` | `fileTypes/sql.svg` |
| `.csv`, `.tsv` | `fileTypes/csv.svg` |
| `.map` | `fileTypes/sourceMap.svg` |
| `.zip`, `.tar`, `.gz`, `.tgz`, `.bz2`, `.xz`, `.7z`, `.rar`, `.jar` | `fileTypes/archive.svg` |
| `.ttf`, `.otf`, `.woff`, `.woff2`, `.eot` | `fileTypes/font.svg` |
| `.patch`, `.diff` | `fileTypes/patch.svg` |
| `.properties` | `fileTypes/properties.svg` |
| `.ini`, `.cfg`, `.conf`; `.npmrc`, `.yarnrc`, `.nvmrc`, `.prettierrc`, `.eslintrc`, `.babelrc`, `.browserslistrc`, `.stylelintrc`, `.gitattributes`, `.env`, `.env.*` | `fileTypes/config.svg` |
| `.editorconfig` | `fileTypes/editorConfig.svg` |
| `.gitignore`, `.npmignore`, `.dockerignore`, `.prettierignore`, `.eslintignore`, `.stylelintignore` | `fileTypes/ignored.svg`: эталон рисует `.gitignore` знаком git (`gitignore.svg`), чужой знак не взят (вопрос отчёта) |
| всё прочее, также без расширения | `fileTypes/anyType.svg` |

### Изменённые файлы

| Файл | Что изменено | Почему |
| --- | --- | --- |
| `nodes/plugin.svg` | убрана светлая заливка вилки | значок окна Plugins рисуется маской: залитая вилка была бы сплошным пятном |
| светлые `fileTypes/html.svg` | Green5 `#369650` → Green4 `#208A3C` | контраст 3:1 на фонах строк светлой темы WebCyclone, также на плашке выбранной строки; шаги — светлая тема эталона `expUI_light.theme.json` |
| светлые `fileTypes/xml.svg`, `nodes/constant.svg`, `nodes/field.svg`, `nodes/parameter.svg`, `nodes/variable.svg` | Orange4 `#E66D17` → Orange2 `#B85516` | то же; Orange3 даёт 2,8 |
| светлый `status/error.svg` | Red5 `#E55765` → Red4 `#DB3B4B` | то же |
| светлый `status/info.svg` | Blue5 `#4682FA` → Blue4 `#3574F0` | то же |
| светлый `status/warning.svg` | Yellow4 `#FFAF0F` → Yellow1 `#A46704` | то же: жёлтый треугольник эталона на светлом фоне — 1,8 |

Тёмные варианты не менялись: все проходят 3:1 на фонах тёмной темы как есть. Тема владельца — тёмная.

## Контракт 0.4.2

`icons.action-icon` получил `add` и `locate` (в конце перечисления). Ядро 0.4.2 принимает плагины для 0.4.0 и 0.4.1; плагин, который называет новый значок, пишет `api-version = "0.4.2"`. Модуль Rust, собранный для 0.4.1, хост 0.4.2 не берёт (`port.other-contract`, точное сравнение версии модуля, `0125`) — так велит правило `0124`/шаг 5 этапа 6, плагин работает на TypeScript до повторного переноса. Сделано, как прежние добавки: `wit/icons.wit`, `wit/world.wit`, `scripts/update-plugin-api.sh` (привязки, SDK, набор `set.tar.gz`, `webcyclone.d.ts` с копиями, страницы `docs/agent`), `scripts/build-plugin-engine.sh`, `scripts/build-rust-modules.sh`, раздел `CHANGELOG.md` контракта, закреплённые в тестах версии (`registry::tests::pl4_…`, `control::ag1_…`, `rust_guest::refusals`, `recording::entries`, пример `contract.get`, заголовок `GUIDE.md`). Кнопки окна Project New File or Directory… и Select Opened File получили `add` и `locate`.

## Особые папки (UI-19)

**Что подкрашено.** Как у эталона: он даёт свой жёлтый цвет файлам «вне проекта» (`NonProjectFilesScope` → `Yellow` в `FileColorsModel`), то есть исключённым папкам и библиотекам **со всем, что в них**. У нас:

| Строка | Почему |
| --- | --- |
| папка, которую git не отслеживает (`vcs` ignored), и всё, что в ней на любой глубине | тот же путь, что цвет имени: `Statuses` хранилища `vcs` ядра по `tree-node.path`; дерево к плагину git не обращается (AR-3) |
| `node_modules` на любой глубине и всё, что в нём | библиотеки проекта JavaScript и TypeScript; ядро знает это имя, как уже знает `node_modules/.bin` (`system_programs.rs`) |
| игнорируемый **файл** в отслеживаемой папке (`.env`) — **не** подкрашен | у эталона такой файл остаётся файлом проекта |

Правило — в ядре (`crates/ui/src/file_statuses.rs`, `Outside`), для любой строки дерева или списка с путём: так эталон красит свои цвета файлов во всех окнах. Контракт узла дерева не менялся.

**Цвет.** У тем нет роли «фон строки вне проекта»; у эталона это `FileColor.Yellow` (Islands Dark `#291f1c`, Islands Light `#FFF9EB`). Взята ближайшая существующая роль по смыслу — `warning`, жёлтый цвет темы, — с непрозрачностью `OUTSIDE_OPACITY` = 0,09 поверх окна. Из перебранных (`vcs-ignored`, `warning`, `vcs-untracked`, `error`, цвета графа, `ansi-yellow`; поверх окна и поверх фона главного окна) только она даёт в обеих темах: подложка видна на окне (ΔE CIE 1976 ≥ 5), отличается от плашки строки под указателем (ΔE ≥ 4), выбранной (≥ 10) и выбранной без фокуса (≥ 6); в тёмной теме она в ΔE 4,4 от цвета эталона. `vcs-ignored` в светлой теме почти совпадает со строкой под указателем (ΔE 2,7). Новая роль темы — вопрос владельцу.

**Не спорит с плашками.** Подложка — нижний слой строки на всю её ширину (`OUTSIDE_ID`), плашки выбранной строки и строки под указателем рисуются над ней с прежними отступами; различимость — тест тем.

**Подпись.** После имени `node_modules` — приглушённое `library root` (ресурс `tool_windows.library_root` ядра); читатель экрана слышит её в описании строки вместе с состоянием git («Ignored, library root»).

**Скрытые папки.** Плагин дерева не показывает `.git` (папку и файл `.git` рабочего дерева или подмодуля), а также `.hg` и `.svn` — служебные папки систем контроля версий, которые эталон тоже не показывает; события внутри них дерево не перечитывают. Также `.DS_Store` — раздел «Мелочи вида». `.github`, `.vscode`, `.idea` и прочие папки с точкой показываются: их правят люди. Поиск файлов, Go to File, git и остальные места не менялись.

**Правки `panel.rs`** (узкие): подложка-строка и подпись в `render_row`, третий аргумент `description`, стрелки узлов — `icons::chevron`. Константы `OUTSIDE_ID`, `LIBRARY_ROOT_ID`.

## Тесты

| Тест | Что держит |
| --- | --- |
| `ui` `icons::tests::ui5_ui18_every_icon_of_the_contract_has_a_picture_in_both_themes` | у каждого имени контракта (с 0.4.2) есть рисунок, каждый файл рисуется; маски — 3:1 в тоне, свои цвета — десятая часть рисунка 3:1 на каждом фоне gpui-kit обеих тем, также плашках |
| `ui` `icons::tests::ui5_ui18_the_type_of_a_file_decides_its_picture` | 44 имени и расширения → файл |
| `ui` `icons::tests::ui18_a_picture_of_its_own_colors_has_the_one_of_the_dark_theme` | тёмная тема берёт `_dark`, без него только CSS |
| `ui` `icons::tests::ui18_a_window_on_a_stripe_has_the_picture_made_for_its_size` | полоса — `@20x20`, строки — 16 |
| `ui` `icons::tests::ui18_qa3_every_picture_is_of_the_reference_or_of_our_own` | каждый рисунок — эталона, свой или из списка Lucide; каждый вшитый файл эталона рисуется, сохранил заголовок; изменённые — ровно десять; файлы каталога — те, что вшиты |
| `ui` `file_statuses::tests::ui19_what_version_control_ignores_and_the_libraries_are_outside_of_the_project` | правило подкраски |
| `app` `builtin themes::ui18_ui19_the_icons_and_the_rows_outside_of_the_project_are_seen_in_both_themes` | на настоящих цветах тем: каждый рисунок виден на окне, барах, плашках, подложке; подложка отличается от окна и плашек (ΔE), текст на ней ≥ 4,5 |
| `app` `application vcs::ui19_the_rows_outside_of_the_project_and_no_git_in_the_tree` | в настоящем дереве: подложка у игнорируемой папки, её файла, `node_modules` и вложенного, во всю ширину строки; подпись и описание; `.git` нет; выбранная строка вне проекта |
| `app` `builtin project_tree::ui19_the_tree_does_not_show_the_directories_of_version_control` | `.git`, `.hg`, `.svn` скрыты, папка и файл; `.github`, `.vscode` видны; события в `.git` не перечитывают дерево |
| `app` `application project_window::ui18_the_buttons_of_the_window_project_have_the_icons_of_the_reference` | кнопки окна Project — `add`, `locate`, `expand-all`, `collapse-all`, маски эталона |
| `plugin_host` `manifest::tests::ui18_pl4_a_plugin_names_the_icons_add_and_locate` | `plugin.toml` для 0.4.2 с `add`, `locate` читается и регистрируется |
| `app` `policy licenses::ui18_qa3_notice_names_the_source_of_the_icons_of_the_reference` | раздел `NOTICE`: репозиторий, коммит, каталоги, права, лицензия, `NOTICE.txt`, каждый изменённый файл |

Мутации — в отчёте.

## Проверка и решения оркестратора (2026-12-15)

Оркестратор: прочитал `docs/plans/stage-6a/report-icons.md`, посмотрел снимок `icons-dark.png`; влил в ветку `main` с раскладкой и шрифтами (`0142`) — один конфликт, в `crates/app/tests/policy/licenses.rs`: обе станции добавили по тесту в одно место, оставлены оба — и прогнал `CARGO_INCREMENTAL=0 sh scripts/ci.sh`: все шаги, 3457 тестов из 3457, 19 пропущено. Не повторял: мутации станции; сверку каждого рисунка с файлом источника (её держит тест станции по заголовкам файлов). Не проверено никем: настоящее окно.

| Вопрос отчёта | Решение |
| --- | --- |
| 1. Роль темы для фона строки вне проекта | Пока `warning` с прозрачностью; новая роль контракта тем — словом владельца |
| 2. Значок `.gitignore` | Общий значок «игнорируемого», как сделано |
| 3. Что ещё скрывать в дереве | Ещё `.DS_Store` — следующей задачей шага |
| 4. Значки кнопок заголовка 12 px | Сделать 16 px — следующей задачей шага |
| 5. Метки наследования на значки эталона | Следующей задачей шага |
| 6. Подложка на вкладках редактора | Не делать до взгляда владельца |
| 7. Светлые рисунки, изменённые ради контраста | Остаются; сказано владельцу |

Модули плагинов на Rust, собранные для контракта 0.4.1, хост 0.4.2 не берёт (`port.other-contract`): плагин работает на TypeScript, пока его не перенесут снова. Сказано владельцу.

## Мелочи вида (2026-12-15)

Станция «Мелочи вида» шага 6а по решениям оркестратора на вопросы 3, 4 и 5 отчёта `report-icons.md` (таблица выше). Отчёт с мутациями и снимками — `docs/plans/stage-6a/report-polish.md`. Требования: UI-14, UI-18, UI-19, NAV-8. Контракт плагинов и API не менялись.

| Что | Как сделано | Почему | Отвергнуто |
| --- | --- | --- | --- |
| Значки кнопок заголовка окна инструмента — 16 px | Кнопка действия и Hide — квадрат `look::TITLE_BUTTON` (22 px) с значком `look::ICON_SIZE` (16 px, как у строки) посередине. Значок — дочерний элемент кнопки (`TITLE_ICON_ID`), а не её `icon`: свой значок gpui-kit рисует размером, который выводит из размера кнопки (у `xsmall` — 12 px в кнопке 20). Так же сделана кнопка полосы. Заголовок — прежние 32 px, кнопки не сжимаются в узком окне, подсказки те же | Рисунки эталона сделаны под 16 px; 22 px — наименьшая кнопка панели инструментов эталона (`ActionToolbar.DEFAULT_MINIMUM_BUTTON_SIZE`) | `Button::with_size(Size::Size(ICON_SIZE / 0.75))` — значок 16 через множитель gpui-kit 0,75 в кнопке 21,3 px: держится на внутреннем числе библиотеки; правка копии gpui-kit (`0110`) |
| Hide — рисунок эталона | `general/hide.svg` (маска, тон `Plain`) вместо `Minus` из Lucide, которым gpui-kit рисовал «—» | У эталона так нарисована кнопка Hide заголовка; кнопка всё равно переделана, а из того же каталога | Оставить Lucide: линия толще и короче соседних значков эталона |
| Значок своих цветов на кнопке заголовка | Следствие значка-элемента: папка, тип файла или символ на кнопке заголовка рисуется своими цветами, как у эталона, а не сплошным силуэтом (кнопка gpui-kit умеет только маску). Снимает ограничение «Цветной значок на кнопке» отчёта `report-icons.md` | Так рисует эталон; на снимке — папка в заголовке Plugins | — |
| Значки ячеек таблицы — 16 px | `Cell::Icon` рисуется размером `ICON_SIZE` (было `small`, 14 px), с id `ROW_ICON_ID`, как значок строки дерева и списка | UI-14: одна величина для строк всех окон ядра; на снимке значки таблицы Plugins заметно мельче значков дерева рядом | — |
| `.DS_Store` в дереве не показывается | Добавлен к `.git`, `.hg`, `.svn` в `HIDDEN` плагина дерева: ни в какой папке, и события о нём дерево не перечитывают (Finder пишет его часто). Поиск файлов, Go to File, git и прочее — как было | Эталон скрывает его по умолчанию (`FileTypeManagerImpl.DEFAULT_IGNORED`), пишет его только Finder | Весь список скрытого эталона (`__pycache__`, `*.pyc`, `*~`, `CVS`) — не решено (вопрос 3 отчёта `report-icons.md`, вариант «б») |
| Метки наследования (NAV-8) — рисунки эталона | Файлы `gutter/implementedMethod.svg`, `implementingMethod.svg`, `overridenMethod.svg`, `overridingMethod.svg` с их `_dark.svg` — из `platform/icons/src/expui/gutter` того же коммита `6d897c36…`, без изменений. Рисуются как прочие рисунки своих цветов: светлый в светлой теме, `_dark` в тёмной, картинкой. Размер — 14 px: место метки `SLOT` и сами рисунки эталона (14 × 14) одной величины. Свои прежние рисунки `mark-*.svg` (этап 2а) удалены | Смысл совпадает один к одному (ниже) | Оставить свои: эталон рисует те же четыре смысла теми же средствами — форма и стрелка, не только цвет |

| Метка контракта (`line-mark-kind`) | Смысл | Файл эталона | Рисунок |
| --- | --- | --- | --- |
| `implemented` | реализован ниже (член интерфейса, абстрактный) | `gutter/implementedMethod.svg` | зелёный круг с `I`, серая стрелка вниз |
| `implements` | реализует то, что выше | `gutter/implementingMethod.svg` | зелёный круг с `I`, красная стрелка вверх |
| `overridden` | переопределён ниже | `gutter/overridenMethod.svg` (так у эталона, с одной `d`) | синий круг с `O`, серая стрелка вниз |
| `overrides` | переопределяет то, что выше | `gutter/overridingMethod.svg` | синий круг с `O`, красная стрелка вверх |

**Лицензия.** У каждого из девяти новых файлов (восемь меток и `general/hide.svg`) первая строка — заголовок JetBrains с Apache 2.0; в каталоге `gutter` на том коммите файлов `icon-robots.txt` и лицензий нет. Изменённых среди них нет. `NOTICE`: в перечень того, что взято, добавлены метки наследования; каталог источника (`platform/icons/src/expui`) тот же. Тесты `ui18_qa3_…` держат заголовки и то, что каждый вшитый файл рисуется.

**Контраст меток.** На фоне редактора и на строке каретки (передний цвет темы с непрозрачностью `CARET_LINE_OPACITY` = 0,06 — число, которое было зашито в `themes/apply.rs`, вынесено константой) цвета рисунков эталона в обеих темах не ниже 3,7:1 (светлая: зелёный 4,27, синий 4,14, красный 4,29, серый 4,78 на фоне `#f8fcfd`; тёмная: 4,65, 4,99, 4,47, 10,69 на `#1e1f22`). Тест тем держит долю рисунка, видную на 3:1, как у прочих значков своих цветов (`seen::problems_of`).

**Что оставлено** (по снимкам): вкладки окна Terminal — значки «×» и «+» 12 px на полосе вкладок 26 px: это плагин с видами, ему не видны ни размеры `look.rs`, ни рисунки ядра, у эталона вкладки терминала стоят в самом заголовке (вопрос в отчёте); стрелка сортировки в заголовке колонки таблицы — 12 px рядом с текстом 13 px, как маленькая стрелка эталона; крестик вкладки редактора — `Close` Lucide 12 px, крест 6 px, у эталона `general/closeSmall.svg` — крест 7 px в рамке 16; значки строки состояния и палитр — вне задания.

## Проверка оркестратора: мелочи вида (2026-12-15)

Оркестратор: прочитал `docs/plans/stage-6a/report-polish.md`, посмотрел снимок `polish-after-dark.png` (на нём все правки вида шага вместе) и прогнал `CARGO_INCREMENTAL=0 sh scripts/ci.sh` на ветке. Первый прогон остановил тест хоста `recording fallback::ag16_pl16_pl18_a_panic_a_loop_memory_and_the_stack_fall_back_and_a_soft_limit_does_not` — строка `docs/backlog.md` от 2026-12-14, весь шаг падал у станций под нагрузкой. Оркестратор починил его: тест читал состояние плагина раньше, чем оно обновлялось, в двух местах — порт после перечитывания папки (`Project` вместо `Active`) и состояние после отката до записи его памяти; теперь тест ждёт состояние, о котором спрашивает. До правки — 1 падение из 20, после — 40 из 40. Продукт не менялся. Второй прогон: все шаги, 3461 тест из 3461, 19 пропущено. Не повторял: мутации станции. Не проверено никем: настоящее окно.

Вопросы отчёта: вкладки окна Terminal остаются как есть до взгляда владельца; неактивная кнопка заголовка — приглушать значок, следующим мелким пунктом, если владелец не возразит. Сказано владельцу.
