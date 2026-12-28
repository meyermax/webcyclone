# 0139. Цвета тёмной темы — схема эталона (UI-12)

Дата: 2026-12-14. Статус: сделано станцией «Цвета тёмной темы» шага 6а (ветка `s6a-theme`) по слову владельца; вопросы к владельцу — в отчёте `docs/plans/stage-6a/report-theme.md`. Требование: **UI-12 (новое, вне ТЗ)** — тёмная тема WebCyclone берёт цвета схемы, которой пользуется владелец. Затронуты UI-5 (темы, контраст), GIT-1, GIT-3, GIT-6, RUN-1 (их требования контраста не менялись). Контракт плагинов и светлая тема не менялись.

## Слово владельца

«Посмотри, какая цветовая схема сейчас у меня в настройках IDE [эталонной], используй эти цвета для тёмной темы» (2026-12-14). Оркестратор прочитал настройки: схема редактора — встроенная «Dark» без правок цвета (свои только шрифт JetBrains Mono 14 и межстрочный интервал 1,1), тема интерфейса — «Islands Dark».

## Источник

Открытый репозиторий платформы эталона, IntelliJ IDEA Community Edition, <https://github.com/JetBrains/intellij-community>, коммит `6d897c3622f6f81ebe38609652c94453d115b8fa` (2026-12-14). Четыре файла тем (`ManyIslandsDark.theme.json`, `expUI_dark.theme.json`, `IslandSchemeDark.xml`, `expUI_darkScheme.xml`) скачал оркестратор, остальные станция читала через `raw.githubusercontent.com` и API GitHub без входа, без сведений о владельце и проекте; из установленной программы и закрытых источников (плагин JavaScript и TypeScript эталона) не взято ничего.

| Файл | Что это | Что взято |
| --- | --- | --- |
| `platform/platform-resources/src/themes/expUI/expUI_darkScheme.xml` | Схема редактора «Dark» (схема владельца), родитель — Darcula | Фон и текст редактора, каретка, `DIFF_SEPARATORS_BACKGROUND`, `FILESTATUS_*`, консоль, полоса прокрутки, атрибуты кода `DEFAULT_*`, `HTML_TAG_NAME` |
| `platform/platform-resources/src/DefaultColorSchemesManager.xml` | Схемы «Default» и «Darcula» | Из Darcula: `SELECTION_BACKGROUND`, `BLOCK_TERMINAL_*` (16 цветов терминала), `HTML_ATTRIBUTE_NAME` |
| `platform/platform-resources/src/themes/islands/ManyIslandsDark.theme.json` | Тема интерфейса «Islands Dark» (родитель `expUI/expUI_dark.theme.json`) | Панели, заголовок, строка состояния, вкладки, строки, всплывающие окна, рамки, акцент, ошибки и предупреждения, шкалы `gray-N`, `blue-N`, … |
| `platform/platform-resources/src/themes/islands/IslandSchemeDark.xml` | Схема редактора «Islands Dark» | Ничего: сравнена со «Dark» (ниже) |
| `plugins/terminal/src/org/jetbrains/plugins/terminal/block/ui/BlockTerminalColorPalette.kt`, `TerminalUi.kt` | Палитра нового терминала платформы | Только какие ключи схемы терминал читает: ANSI — `BLOCK_TERMINAL_*`, фон — `BLOCK_TERMINAL_DEFAULT_BACKGROUND`, иначе `CONSOLE_BACKGROUND_KEY`; текст — `…DEFAULT_FOREGROUND`, иначе `CONSOLE_NORMAL_OUTPUT` |
| `platform/vcs-log/impl/shared/src/com/intellij/vcs/log/graph/DefaultColorGenerator.kt`, `platform/vcs-log/impl/src/com/intellij/vcs/log/graph/GraphColorManagerImpl.kt` | Цвета графа журнала | Ничего: по ним видно, что постоянных цветов графа у эталона нет (ниже) |

### Лицензия

Проверено по репозиторию на том же коммите:

- исходные файлы (`.kt`, `.java`) несут заголовок «Copyright 2000-20xx JetBrains s.r.o. and contributors. Use of this source code is governed by the Apache 2.0 license» (видел в `BlockTerminalColorPalette.kt`, `GraphColorManagerImpl.kt`, `DefaultColorGenerator.kt`);
- корневой `LICENSE.txt` — не текст лицензии, а «JetBrains Open-Source Build Terms» (версия 1.3 от 2026-06-15): условия сборок, которые, по его словам, «consist of open source software subject to the Apache 2.0 license»;
- `NOTICE.txt`: «This software includes code from IntelliJ IDEA, Copyright (C) JetBrains s.r.o.»;
- API GitHub определяет лицензию репозитория как `NOASSERTION` («Other», файл `LICENSE.txt`); в README лицензия не названа; текста Apache 2.0 в корне нет;
- у самих файлов тем и схем (XML, JSON) заголовка нет.

**На чём основано использование.** Файлы — часть репозитория, исходный код которого по заголовкам файлов и по условиям сборок распространяется под Apache 2.0; WebCyclone тоже под Apache 2.0. Взяты только значения цветов (и как они разложены по ролям). По разделу 4 лицензии `NOTICE` получил раздел: откуда, какие файлы, коммит, чьи права, текст `NOTICE.txt` эталона, что изменено.

**Что остаётся неясным.** Лицензия файлов тем и схем выведена, а не сказана: в них нет заголовка, GitHub лицензию репозитория не распознаёт, корневой файл — условия сборок, а не лицензия кода. Охраняются ли отдельные значения цветов вообще, я не оцениваю. Названия схем и тем («Darcula», «Islands», «Dark») в продукте не используются: тема называется по-прежнему «WebCyclone Dark», источник назван только в `NOTICE` и здесь. Показать юристу вместе с прежним вопросом о `NOTICE` раскладок (`0017`, вопрос 4).

## Что решено

| Решение | Почему | Отвергнуто |
| --- | --- | --- |
| Цвета редактора — из схемы «Dark» (`expUI_darkScheme.xml`), фон `#1E1F22` | Её назвал оркестратор как схему владельца. Схема «Islands Dark» отличается от неё только фонами: `TEXT`/`CONSOLE_BACKGROUND_KEY` `#191A1C` вместо `#1E1F22`, `CARET_ROW_COLOR`, `DOCUMENTATION_COLOR`, `LOOKUP_COLOR`, направляющие отступов, фон блоков Markdown; цвета кода у них одни | Фон «Islands Dark» `#191A1C` — вопрос владельцу (отчёт) |
| Цвета интерфейса — из темы «Islands Dark», по смыслу роли; цвет с прозрачностью — как он виден над своим фоном | Тема интерфейса владельца; роли WebCyclone непрозрачны (`ui5_a_theme_has_one_opaque_color_for_each_role`) | Тема-родитель «Dark» (`expUI_dark.theme.json`): владелец её не выбирал |
| Цвета кода — данные ядра для тёмного вида (`crates/ui/src/themes/syntax.rs`), а не плагина тем | В контракте тем ролей кода нет, правку контракта задание запрещает. Ядро и раньше красило код своими цветами (цвета gpui-kit по виду темы): теперь в тёмном виде это цвета схемы, в светлом — прежние gpui-kit. Значит, их получает и тёмная тема стороннего плагина | Цвета кода по id темы `themes.dark` в ядре (ядро узнаёт плагин); заплатка темы по умолчанию gpui-kit в `third_party` (новая заплатка ради данных); новые роли контракта — вопрос владельцу с вариантами (отчёт) |
| Код красится по общим атрибутам схемы `DEFAULT_*`; для разметки (`tag`, `attribute`) — `HTML_TAG_NAME`, `HTML_ATTRIBUTE_NAME` | Цвета JavaScript и TypeScript эталона — в его закрытом плагине; общие атрибуты — открытые и те, к которым эти цвета сводятся. Для тегов `DEFAULT_TAG` равен цвету текста, а HTML у эталона открытый | `JS.REGEXP` `#42C3D4` (он есть в открытом файле схемы, но это ключ языка): регулярные выражения пока цвета строки — вопрос в отчёте |
| Терминал: 16 цветов — `BLOCK_TERMINAL_*` (передний план) схемы-родителя; фон — `CONSOLE_BACKGROUND_KEY`, текст — `CONSOLE_NORMAL_OUTPUT`, курсор — `CARET_COLOR`, выделение — `SELECTION_BACKGROUND` | Их читает новый терминал платформы (`BlockTerminalColorPalette.kt`, `TerminalUi.kt`); своего фона и текста у схемы «Dark» для него нет, поэтому берутся ключи консоли | `CONSOLE_*_OUTPUT` старого терминала: блеклые цвета Darcula, три из 16 не проходят требования (`CONSOLE_GRAY_OUTPUT` `#808080` 4,17 вместо 4,5, `CONSOLE_DARKGRAY_OUTPUT` 2,35 вместо 3) |
| Граф журнала — восемь шкал темы на ступени 100 (ступень её цветов текста): blue, green, orange, purple, teal, red, yellow, gray | Постоянных цветов графа у эталона нет: `DefaultColorGenerator` вычисляет цвет по номеру (оттенок из номера, насыщенность и яркость 0,6 из темы). Первые восемь номеров дают `#3D8A99 #573D99 #3D5499 #3D9982 #743D99 #3D3D99 #3D993D #4A993D`: четыре синих и фиолетовых не проходят 3:1 даже на панели (1,93–2,43), ни один — на выбранной строке; оттенки повторяются. Ступени 100 всех шкал имеют одну яркость и проходят 3:1 везде (4,76–6,83) | Цвета генератора с поднятой яркостью: синие оттенки при насыщенности 0,6 не проходят на выбранной строке и при яркости 1,0 — пришлось бы менять и насыщенность |
| Цвет источника, который не проходит требование контраста тестов, заменяется ближайшей ступенью той же шкалы темы, которая проходит; тест не ослаблен | Задание; таблица отступлений ниже. Тест `ui12_the_dark_theme_has_the_colors_of_the_scheme` проверяет, что каждое отступление нужно: с цветом источника требование падает | Ослабить требования тестов |
| Название темы остаётся «WebCyclone Dark», шрифт не трогается | Задание: чужие продукты в продукте не называются; шрифт — не часть темы | — |

## Таблица ролей

«Тема» — `ManyIslandsDark.theme.json`, «схема» — `expUI_darkScheme.xml`, «родитель» — схема Darcula. Цепочки имён темы раскрыты до ступени шкалы.

| Роль | Имя в источнике | Значение источника | В теме |
| --- | --- | --- | --- |
| `background` | схема `TEXT`, фон | `#1E1F22` | `#1E1F22` |
| `foreground` | схема `TEXT`, текст | `#BCBEC4` | **`#C3C5CB`** (gray-120) |
| `muted-foreground` | тема `text-muted` = gray-100 | `#9FA2A8` | `#9FA2A8` |
| `border` | тема `Borders.color` = `dialog-border` = gray-30 | `#26282C` | `#26282C` |
| `accent` | тема `accent-brand-bg` = blue-80 | `#3871E1` | `#3871E1` |
| `accent-foreground` | тема `text-over-accent` = white | `#FFFFFF` | `#FFFFFF` |
| `focus-border` | тема `focusColor` = `control-brand-border` = blue-80 | `#3871E1` | `#3871E1` |
| `selection` | родитель `SELECTION_BACKGROUND` | `#214283` | `#214283` |
| `caret` | схема `CARET_COLOR` | `#CED0D6` | `#CED0D6` |
| `link` | тема `text-link` = blue-100 | `#71A1FE` | `#71A1FE` |
| `panel-background` | тема `ToolWindow.background` = `tool-window-bg` = gray-10 | `#191A1C` | `#191A1C` |
| `panel-foreground` | тема `foreground` = `text-default` = gray-130 | `#D1D3D9` | `#D1D3D9` |
| `title-bar-background` | тема `MainToolbar.background` = `main-window-bg` = gray-30 | `#26282C` | `#26282C` |
| `status-bar-background` | тема `StatusBar.background` = `main-window-bg` = gray-30 | `#26282C` | `#26282C` |
| `tab-bar-background` | тема `EditorTabs.background` = `editor-bg` = gray-10 | `#191A1C` | `#191A1C` |
| `tab-active-background` | тема `EditorTabs.underlinedTabBackground` = `tab-selected-bg-active` = blue-40 | `#233558` | `#233558` |
| `tab-active-foreground` | тема `foreground` = `text-default` | `#D1D3D9` | `#D1D3D9` |
| `row-hover-background` | тема `List.hoverBackground` = `selection-bg-hovered` = `#FFFFFF10` над `tool-window-bg` | `#27282A` | `#27282A` |
| `row-selected-background` | тема `selectionBackground` = `selection-bg-active` = blue-50 | `#2A4371` | **`#233558`** (blue-40) |
| `popup-background` | тема `Popup.background` = `popup-bg` = gray-30 | `#26282C` | `#26282C` |
| `popup-foreground` | тема `foreground` = `text-default` | `#D1D3D9` | `#D1D3D9` |
| `input-border` | тема `Component.borderColor` = `control-border` = gray-50 | `#40434A` | `#40434A` |
| `scrollbar` | схема `ScrollBar.Mac.thumbColor` `#FFFFFF26` над фоном `TEXT` | `#404043` | `#404043` |
| `error` | тема `text-error` = red-100 | `#F57E84` | `#F57E84` |
| `warning` | тема `text-warning` = yellow-100 | `#D59637` | `#D59637` |
| `success` | тема `text-success` = green-100 | `#6DB083` | `#6DB083` |
| `info` | тема blue-100 — ступень `text-link`, `text-error`, `text-warning`, `text-success` (своего `text-info` нет) | `#71A1FE` | `#71A1FE` |
| `muted-background` | схема `DIFF_SEPARATORS_BACKGROUND` (свёрнутое в разнице) | `#2B2D30` | `#2B2D30` |
| `vcs-added` | схема `FILESTATUS_ADDED` | `#73BD79` | `#73BD79` |
| `vcs-modified` | схема `FILESTATUS_MODIFIED` | `#70AEFF` | `#70AEFF` |
| `vcs-deleted` | схема `FILESTATUS_DELETED` | `#6F737A` | **`#9FA2A8`** (gray-100) |
| `vcs-renamed` | схема `FILESTATUS_RENAMED` | `#70AEFF` | `#70AEFF` |
| `vcs-untracked` | схема `FILESTATUS_UNKNOWN` | `#E88F89` | `#E88F89` |
| `vcs-ignored` | схема `FILESTATUS_IDEA_FILESTATUS_IGNORED` | `#D69A6B` | `#D69A6B` |
| `vcs-conflicted` | схема `FILESTATUS_IDEA_FILESTATUS_MERGED_WITH_CONFLICTS` | `#DE6A66` | **`#F57E84`** (red-100) |
| `graph-1` … `graph-8` | тема blue-100, green-100, orange-100, purple-100, teal-100, red-100, yellow-100, gray-100 | `#71A1FE #6DB083 #E18C71 #A894F6 #6AAEA6 #F57E84 #D59637 #9FA2A8` | те же |
| `terminal-foreground` | схема `CONSOLE_NORMAL_OUTPUT` | `#BCBEC4` | `#BCBEC4` |
| `terminal-background` | схема `CONSOLE_BACKGROUND_KEY` | `#1E1F22` | `#1E1F22` |
| `terminal-cursor` | схема `CARET_COLOR` | `#CED0D6` | `#CED0D6` |
| `terminal-selection` | родитель `SELECTION_BACKGROUND` | `#214283` | `#214283` |
| `ansi-black` … `ansi-white` | родитель `BLOCK_TERMINAL_BLACK`, `_RED`, `_GREEN`, `_YELLOW`, `_BLUE`, `_MAGENTA`, `_CYAN`, `_WHITE` | `#000000 #F27481 #6BCC62 #E0CE70 #5594FA #C092FA #47CCBD #CED0D6` | те же |
| `ansi-bright-black` | родитель `BLOCK_TERMINAL_BLACK_BRIGHT` | `#4E5157` | **`#73767C`** (gray-80) |
| `ansi-bright-red` … `ansi-bright-white` | родитель `BLOCK_TERMINAL_RED_BRIGHT` … `_WHITE_BRIGHT` | `#FF6B7A #67FF59 #FFEC1A #3399FF #D970FF #40FFE9 #FFFFFF` | те же |

Эта таблица записана в тесте `crates/app/tests/builtin/themes.rs` (`SCHEME`, `STEPS`, `DEVIATIONS`), значения палитры с именами источника — в комментариях `crates/builtin/themes/src/palette.rs`.

## Отступления

| Роль | Цвет источника | Взят | Какое требование | Было → стало |
| --- | --- | --- | --- | --- |
| `foreground` | `TEXT` `#BCBEC4` | gray-120 `#C3C5CB` | GIT-3: изменённые слова в разнице (`success`/`error` 0,3 над 0,12 над фоном), 4,5 | 4,32 и 4,35 → 4,65 и 4,68 |
| `row-selected-background` | blue-50 `#2A4371` | blue-40 `#233558` (это и `selection-bg-active-muted` темы) | UI-5, GIT-1: текст на выбранной строке, 4,5 | `muted-foreground` 3,84 → 4,77; `vcs-added` 4,34 → 5,39; `vcs-modified`/`renamed` 4,29 → 5,34; `vcs-untracked` 4,08 → 5,07; `vcs-ignored` 4,06 → 5,05 |
| `vcs-deleted` | `#6F737A` | gray-100 `#9FA2A8` | GIT-1: имя файла на панели, вкладках, строках, 4,5 | панель 3,66 → 6,81; активная вкладка 2,56 → 4,77; строка под указателем 3,10 → 5,77 |
| `vcs-conflicted` | `#DE6A66` | red-100 `#F57E84` | GIT-1: на активной вкладке и строках, 4,5 | 3,69 → 4,76; под указателем 4,47 → 5,76 |
| `ansi-bright-black` | `#4E5157` | gray-80 `#73767C` | RUN-1: то, что программы приглушают, 3 на фоне терминала | 2,07 → 3,62 |

**Линии на всплывающих окнах (26.12.2026).** `border` и `popup-background` — один цвет, `#26282C`: черт между группами меню и краёв списков не было видно. Роли не меняются. Линия на поверхности цвета `border` рисуется цветом `input-border` (`Look::line_on` в `crates/view_api/src/theme.rs`): в тёмной теме это `#40434A`, в светлой всё по-прежнему.

Ступень — ближайшая из шкалы темы (`gray-N`, `blue-N`, `red-N`), которая проходит: для `#6F737A` gray-90 даёт 3,7 на активной вкладке, для `#DE6A66` (≈ red-90) red-100 — следующая; для `#4E5157` (≈ gray-60) gray-70 даёт 2,67.

## Цвета кода

`crates/ui/src/themes/syntax.rs`, применяются в `apply` для темы с тёмным видом. Имя — захват подсветчика gpui-kit; уточнённые имена грамматик (`function.method`, `constant.builtin`, `string.special`) берут цвет своего начала.

| Имя gpui-kit | Атрибут схемы | Цвет |
| --- | --- | --- |
| `keyword`, `boolean` | `DEFAULT_KEYWORD` | `#CF8E6D` |
| `string` | `DEFAULT_STRING` | `#6AAB73` |
| `string.regex`, `string.special` (регулярное выражение JavaScript и TypeScript) | `JS.REGEXP` (открытый файл схемы, по слову владельца — см. «Дополнение») | `#42C3D4` |
| `string.escape` | `DEFAULT_VALID_STRING_ESCAPE` | `#CF8E6D` |
| `number` | `DEFAULT_NUMBER` | `#2AACB8` |
| `comment` | `DEFAULT_LINE_COMMENT`, `DEFAULT_BLOCK_COMMENT` | `#7A7E85` |
| `comment.doc` | `DEFAULT_DOC_COMMENT` | `#5F826B`, курсив |
| `function` (и `function.method`) | `DEFAULT_FUNCTION_DECLARATION` | `#56A8F5` |
| `constant` (и `constant.builtin`) | `DEFAULT_CONSTANT` | `#C77DBB`, курсив |
| `property` | `DEFAULT_INSTANCE_FIELD` | `#C77DBB` |
| `preproc` | `DEFAULT_METADATA` | `#B3AE60` |
| `tag` | `HTML_TAG_NAME` | `#D5B778` |
| `attribute` | `HTML_ATTRIBUTE_NAME` (родитель) | `#BABABA` |
| `emphasis`, `emphasis.strong` | — (своего цвета в схеме нет) | курсив, полужирный, как у gpui-kit |
| остальные: `variable`, параметры, `type`, `constructor`, `operator`, `punctuation.*`, `embedded`, `label`, `enum`, `title`, … | `DEFAULT_IDENTIFIER`, `DEFAULT_OPERATION_SIGN`, `DEFAULT_BRACES`, `DEFAULT_CLASS_REFERENCE` и др. — в схеме это цвет текста | цвет текста редактора |

Где эталон красит иначе, потому что грамматика WebCyclone не различает (не исправлено, в отчёте): константы прописными (`MAX_ITEMS`) выходят цветом текста: правило грамматики с `#match?` в редакторе своего захвата не даёт (так было и с цветами gpui-kit, см. снимок «до»), у эталона глобальная переменная — `#C77DBA` курсивом; `true`, `false`, `null`, `undefined` в грамматике — `constant.builtin` и выходят фиолетовым курсивом, у эталона — цвет ключевого слова; `this` — `variable.builtin`, выходит цветом текста; встроенные типы TypeScript (`string`, `number`) — `type.builtin`, цвет текста; комментарий JSDoc — просто `comment` (`#7A7E85`), у эталона `#5F826B` курсивом. Контраст на фоне `#1E1F22`: комментарии 4,04, JSDoc 3,84 — ниже 4,5; требования контраста для кода в тестах нет, цвета схемы не тронуты (вопрос в отчёте).

## Тесты

- `builtin themes::ui12_the_dark_theme_has_the_colors_of_the_scheme` — палитра равна таблице роль за ролью, каждая роль один раз, каждое отступление взято из названной ступени и нужно (с цветом источника требование падает).
- `ui themes::syntax::tests::ui12_the_highlighter_has_the_styles_of_the_list` — подсветчик находит каждый стиль списка под его именем, остальные имена без цвета.
- `application themes::ui12_the_dark_theme_colors_the_code_with_the_colors_of_the_scheme` — редактор открытого файла TypeScript в тёмной теме красит ключевое слово, число, комментарий, строку, функцию, свойство, константу цветами атрибутов; имена и скобки — цветом текста.
- `application themes::ui12_the_light_theme_keeps_the_colors_of_the_code` — в светлой теме цвета кода прежние, gpui-kit.
- Прежние `ui5_text_stands_out_from_what_is_behind_it` и `git3_ui5_the_lines_of_a_difference_can_be_read_in_both_themes` разнесены на тест и функцию проверки (`contrast_problems`, `difference_problems`), требования те же.

## Что не сделано

- Шрифт и интервал владельца: настроек шрифта у WebCyclone нет (отчёт, раздел «Шрифт»).
- Светлая тема по той же схеме — вопрос владельцу.
- Номера строк, строка каретки, цвета разницы и меток полей редактора — не роли темы; остались как были (номера строк — gpui-kit, строка каретки — `foreground` с прозрачностью 0,06).

## Проверка оркестратора и ответы владельца (2026-12-14)

Оркестратор: прочитал отчёт и запись, раздел `NOTICE`, посмотрел снимок `theme-after.png`; свой прогон `CARGO_INCREMENTAL=0 sh scripts/ci.sh` на ветке с влитым `main` — все шаги, 3375 тестов из 3375, 19 пропущено. Не повторял: мутации станции, сверку каждого значения таблицы с файлами источника (её держит тест станции по значениям, записанным в нём же).

Настройки владельца читал оркестратор, по слову владельца: имя схемы и темы интерфейса и файл его схемы (в нём только шрифт и интервал). Сами значения цветов взяты не из настроек и не из установленной программы, а из открытого репозитория.

Владелец на вопросы отчёта: «по вопросам как рекомендуешь, шрифт добавь».

| Вопрос отчёта | Решение |
| --- | --- |
| 1. Фон редактора | Как сделано: схема «Dark», `#1E1F22` |
| 2. Светлая тема | Остаётся своей |
| 3. Цвета кода и контракт | Данные ядра; роли в контракте — когда появится сторонняя тема |
| 4. Текст редактора на ступень светлее | Остаётся `#C3C5CB` |
| 5. Грамматика ближе к эталону | Отдельной задачей шага 6а |
| 6. Комментарии ниже 4,5 | Цвета схемы остаются |
| 7. Регулярные выражения | Взять `#42C3D4` |
| 8. Граф журнала | Как сделано |
| 9. Шрифт | Настройки семейства, размера и межстрочного интервала редактора — UI-15, запись `0141` |

## Дополнение: регулярные выражения (2026-12-14)

По ответу владельца на вопрос 7 (вариант «б») регулярные выражения тёмной темы — цветом `JS.REGEXP` `#42C3D4` из того же открытого файла схемы (`expUI_darkScheme.xml`, тот же коммит): `string.regex` и `string.special` списка `crates/ui/src/themes/syntax.rs`. Грамматики JavaScript и TypeScript gpui-kit называют регулярное выражение `string.special`, Kotlin — `string.regex`; другие встроенные грамматики `string.special` не дают. Это единственный ключ языка среди цветов кода; источник и коммит те же, раздел `NOTICE` не менялся. Тест `application themes::ui12_the_dark_theme_colors_the_code_with_the_colors_of_the_scheme` проверяет `/^a+$/u` в файле TypeScript; юнит-тест `ui12_the_highlighter_has_the_styles_of_the_list` — что `string.special.symbol` по-прежнему цвета строки.

## Дополнение: правила подсветки ближе к эталону (2026-12-15)

По ответу владельца на вопрос 5 («отдельной задачей шага 6а»). Отчёт — `docs/plans/stage-6a/report-grammar.md`. Цвета не менялись: правила дают коду имена, которым `syntax.rs` уже даёт цвета общих атрибутов схемы.

| Что | Чем | Почему |
| --- | --- | --- |
| `true`, `false`, `null`, `undefined` → `keyword` (`DEFAULT_KEYWORD` `#CF8E6D`) | `[(true) (false) (null) (undefined)] @keyword` | У эталона — цвет ключевого слова; грамматика зовёт их `constant.builtin`, это фиолетовый курсив константы |
| `this`, `super` → `keyword` | `[(this) (super)] @keyword` | У эталона — ключевое слово; у грамматики `variable.builtin` — цвет текста |
| Свои типы TypeScript (`string`, `number`, `boolean`, `void`, `any`, `unknown`, `never`, `object`, `symbol`; `bigint` грамматика читает как имя типа — он остаётся цветом текста) → `keyword` | `(predefined_type) @keyword`, только TypeScript и TSX | У эталона — ключевое слово; у грамматики `type.builtin` — цвет текста. В грамматике JavaScript такого узла нет |
| Константа прописными (`MAX_ITEMS`, не `Max`, не одна буква) → `constant` (`DEFAULT_CONSTANT` `#C77DBB`, курсив) | `((identifier) @constant (#match? … "^_*[A-Z][A-Z\\d_]+$"))` и то же для имени в `variable_declarator` | У эталона глобальная константа — этот цвет курсивом. Своё правило грамматики есть, но не выигрывает (ниже) |
| `/** … */` → `comment.doc` (`DEFAULT_DOC_COMMENT` `#5F826B`, курсив); `/**/` и `/* */` — обычный комментарий | `((comment) @comment.doc (#match? … "^/\\*\\*[^/]"))` | У эталона — цвет документирующего комментария |

**Куда и почему туда.** Правила — в `crates/editor/src/grammars.rs` (`SCRIPT_HIGHLIGHTS`, `TYPESCRIPT_HIGHLIGHTS`), запросы грамматик gpui-kit не правятся. Подсветчик gpui-kit даёт узлу **первое** совпавшее правило: совпадения идут по началу узла шаблона, на одном узле — по номеру правила. Его запрос склеен как `injections + locals + highlights`, и выключены только `injections`: правила `locals` тоже красят. В JavaScript `locals` начинается с `(identifier) @local.reference` и `(variable_declarator name: (identifier) @local.definition)` — поэтому у JavaScript любой идентификатор получал имя `local.*` (без цвета), а правило констант грамматики не выигрывало никогда. Наши правила стоят в самом начале склеенного запроса — перед `locals` (`GrammarConfig::locals` = наши правила + `locals` грамматики); для имени в объявлении — правило от того же `variable_declarator`, иначе правило `locals` от родителя начинается раньше. Так в TypeScript, TSX, JavaScript и JSX; те же грамматики подсвечивают вставки JavaScript в HTML и в Markdown — правила действуют и там (отдельно не проверено).

**Светлая тема** красит те же имена своими цветами gpui-kit: литералы, `this`, `super` и свои типы TypeScript — синим ключевого слова (было: литералы красным константы, `this` цветом текста, типы фиолетовым типа), константы прописными — красным константы (было — цветом текста), JSDoc — как и был (у светлой темы gpui-kit `comment.doc` = `comment`). Это вид эталона в его светлой схеме (ключевые слова там тоже одного цвета).

**Отвергнуто.** Правка запросов gpui-kit в `third_party` (заплатка ради данных, бриф: «не правкой чужих грамматик»); пустой `locals` у JavaScript (убрал бы лишние `local.*`, но перекрасил бы в светлой теме все имена с заглавной буквы — `@type` — и встроенные `require`, `console`); правило-шаблон `(_ (identifier) @constant …)` от любого родителя (выигрывало бы, но запускало бы состояние сопоставления на каждом узле дерева).

**Не как у эталона.** Теги JSDoc (`@param`, `@returns`) не выделены: у эталона `DEFAULT_DOC_COMMENT_TAG` `#67A37C` с подчёркиванием (открытый общий атрибут), но тег внутри комментария — не узел грамматики TypeScript; нужна грамматика JSDoc (фича `tree-sitter-jsdoc` gpui-kit — новая зависимость), а цвета тега в `syntax.rs` нет. Вопрос владельцу в отчёте. Встроенные имена JavaScript (`console`, `window`, `require`) по-прежнему цветом текста из-за `locals` — не трогалось.

**Скорость.** Разбор не изменился; стили всего файла в 552 КБ (сборка тестов, gpui-kit с `opt-level = 3`, лучший из пяти): TypeScript 66 → 76 мс, JavaScript 109 → 122 мс (+14 %; вероятно, регулярное выражение констант на каждом идентификаторе — по правилам не разбиралось). Редактор спрашивает стили только видимых строк.

## Проверка оркестратора: правила подсветки (2026-12-15)

Оркестратор: прочитал `docs/plans/stage-6a/report-grammar.md`; влил в ветку `main` с окном Project (`0140`) — без конфликтов — и прогнал `CARGO_INCREMENTAL=0 sh scripts/ci.sh`: все шаги, 3421 тест из 3421, 19 пропущено. Не повторял: мутации станции и её замер скорости. Не проверено никем: настоящее окно.

| Вопрос отчёта | Решение |
| --- | --- |
| 1. Теги JSDoc — грамматика JSDoc, новая зависимость | Ждёт слова владельца |
| 2. Светлая тема тоже изменилась | Остаётся: те же имена, цвета светлой темы; сказано владельцу |
| 3. +14 % ко времени стилей всего файла | Принято: редактор считает только видимые строки |
