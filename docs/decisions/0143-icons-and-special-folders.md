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

Размеры — из `crates/ui/src/look.rs` (строки дерева 16 px, полоса 20 px). Кнопка заголовка окна (`Button::xsmall`) рисует значок 12 px — это размер кнопки, его решает станция «Заголовок окна» (вопрос отчёта).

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
| метки наследования (NAV-8) | свои, без изменений | маска |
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

**Скрытые папки.** Плагин дерева не показывает `.git` (папку и файл `.git` рабочего дерева или подмодуля), а также `.hg` и `.svn` — служебные папки систем контроля версий, которые эталон тоже не показывает; события внутри них дерево не перечитывают. `.github`, `.vscode`, `.idea` и прочие папки с точкой показываются: их правят люди. Поиск файлов, Go to File, git и остальные места не менялись.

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
