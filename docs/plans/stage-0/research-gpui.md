# Исследование: GPUI и gpui-component (этап 0)

Дата: 2026-11-23. Ничего не собиралось и не запускалось: все выводы сделаны чтением исходников, документации и метаданных crates.io.

## 0. Источники и обозначения

| Источник | Ревизия |
|---|---|
| `longbridge/gpui-component` (переименован в `longbridge/gpui-kit`, старый URL клонируется) | `59d2accb8d55555842071833ddec3c242a609cdd`, 2026-11-24 (+08:00) |
| `zed-industries/zed`, только Apache-крейты `gpui*`, `collections`, `refineable`, `sum_tree`, `scheduler`, `util`, `http_client` | `6501df15765d66d6c2a2b66b1eb22434ccef3f86`, 2026-11-23 |
| Опубликованные крейты с crates.io | `gpui-kit`, `gpui-component`, `gpui-base` 0.11.0; `gpui-pre*` 0.3.14 |
| Граф зависимостей | `cargo metadata` и `cargo tree --target aarch64-apple-darwin` на пробном проекте во временной папке (только разрешение версий, без компиляции) |

- **[П]** — проверено по исходникам, документации или метаданным.
- **[?]** — предположение, требует проверки в прототипе.
- Пути вида `crates/...`, `examples/...`, `website/...` относятся к репозиторию gpui-kit на указанном SHA.
- GPL-крейты Zed (editor, workspace, project и т. п.) не открывались.

## A. Подключение

### Что сейчас опубликовано

| Факт | Статус | Источник |
|---|---|---|
| `gpui` на crates.io: 0.2.2 от 2025-10-22, с тех пор не обновлялся. В Zed `main` версия та же (0.2.2) | [П] | crates.io API; `crates/gpui/Cargo.toml` в zed@6501df1 |
| `gpui_platform` под своим именем на crates.io отсутствует (404) | [П] | crates.io API |
| `gpui-pre` 0.3.14 (2026-11-23) — снимок `zed@f126950f9d3b62666f97437ae5d4ccac2272c4db` (коммит от 2026-11-22). Публикует аккаунт `huacnlee`, тот же, что публикует gpui-component. Имя библиотеки внутри — `gpui` | [П] | `Cargo.toml.orig` крейта `gpui-pre` 0.3.14, раздел `[package.metadata.gpui-pre]`; crates.io API |
| `gpui-kit`, `gpui-component`, `gpui-base` — 0.11.0 (2026-11-23) | [П] | crates.io API |
| Релизы еженедельные, с ломающими минорными версиями: 0.9.0 (02.11), 0.9.1 (09.11), 0.10.0 (16.11), 0.11.0 (23.11) | [П] | crates.io API |
| gpui-component 0.11.0 требует ровно `gpui-pre = "=0.3.14"` (точная привязка, CI проверяет её скриптом) | [П] | корневой `Cargo.toml`, комментарий у `gpui = { package = "gpui-pre", ... }` |
| Рекомендуемая точка входа — один крейт `gpui-kit`: реэкспортирует GPUI (`gpui_kit::*`), `component`, `base`, `assets`, `platform` | [П] | `crates/kit/src/lib.rs`; `website/docs/installation.md` |
| README в репозитории отстаёт: пишет `gpui-kit = "0.7"` при актуальной 0.11.0 | [П] | `README.md` |
| Есть альтернативный движок `gpui-fast` (форк Longbridge), включается feature `gpui-fast`. По умолчанию выключен | [П] | `crates/kit/Cargo.toml`; `cargo tree` (в дереве отсутствует) |

### Варианты подключения

| Вариант | Оценка |
|---|---|
| `gpui-kit = "=0.11.0"` | **Рекомендуется.** Одна зависимость, GPUI подтягивается согласованно |
| `gpui-pre` + `gpui-pre-platform` напрямую | Только если gpui-component не нужен. На macOS обязательна feature `font-kit` у `gpui-pre-platform`, иначе текст не рисуется [П] (`website/docs/getting-started.md`) |
| git-зависимость на `zed-industries/zed` | Не подходит: gpui-component привязан к пакету `gpui-pre`, типы из git-версии `gpui` с ним несовместимы; Cargo скачает весь репозиторий Zed |

### Минимальная версия Rust

| Факт | Статус |
|---|---|
| `rust-version` не объявлен ни в `gpui-pre*`, ни в `gpui-kit`, `gpui-component`, `gpui-base` | [П] |
| Документация: «Use Rust 1.92 or later» (`website/docs/installation.md`) | [П] |
| Максимальный объявленный `rust-version` среди зависимостей для macOS — 1.91 (`notify-types` 2.3.1) | [П] |
| Zed на коммите снимка закрепляет toolchain 1.98.1 (`rust-toolchain.toml` @f126950), в `main` уже 1.100.0. CI gpui-kit собирает на текущем stable без привязки | [П] |
| Локальный rustc 1.97.1 формально выше заявленных 1.92, но ниже 1.98.1, под которым писался снимок GPUI. Соберётся ли — не проверено | **[?]**, см. риск 1 |

Все крейты на edition 2024.

### Фрагмент Cargo.toml

```toml
[package]
name = "webcyclone"
version = "0.0.0"
edition = "2024"

[dependencies]
# Точная версия: релизы еженедельные, API меняется между минорными версиями.
# runtime_shaders и font-kit gpui-kit включает сам.
gpui-kit = { version = "=0.11.0", features = [
    "tree-sitter",             # движок подсветки, JSON входит сюда
    "tree-sitter-typescript",
    "tree-sitter-tsx",
    "tree-sitter-javascript",  # JSX разбирается этой же грамматикой
    "tree-sitter-css",
    "tree-sitter-html",
    "tree-sitter-markdown",
] }
# Та же версия и feature, что у gpui-component: типы lsp-types стоят в сигнатурах трейтов-провайдеров.
lsp-types = { version = "0.97.0", features = ["proposed"] }
anyhow = "1"

# Ускоряет работу отладочной сборки (рекомендация из website/docs/installation.md).
[profile.dev.package]
gpui-pre = { opt-level = 3 }
gpui-pre-platform = { opt-level = 3 }
gpui-component = { opt-level = 3 }
gpui-kit = { opt-level = 3 }
taffy = { opt-level = 3 }
tree-sitter = { opt-level = 3 }
ropey = { opt-level = 3 }
```

`Cargo.lock` коммитить. Этот набор features разрешается Cargo без ошибок [П]; компиляция не проверялась [?].

## B. Сборка на macOS без полного Xcode

**Вывод: блокера нет [П по build.rs, ? до первой реальной сборки].** Полный Xcode нужен только без feature `runtime_shaders`, а `gpui-kit` включает её безусловно.

| Вопрос | Ответ | Источник |
|---|---|---|
| Где компилируются Metal-шейдеры | В `build.rs` крейта `gpui-pre-apple` (в Zed — `crates/gpui_apple/build.rs`). У самого `gpui` в `build.rs` шейдеров больше нет | [П] `gpui-pre-apple` 0.3.14 `build.rs`; `crates/gpui/build.rs` в zed |
| Без `runtime_shaders` | `build.rs` вызывает `xcrun -sdk macosx metal` и `xcrun metallib`. Локально `xcrun --find metal` падает, то есть сборка бы не прошла | [П] `build.rs`, функция `compile_metal_shaders`; локальная проверка |
| С `runtime_shaders` | `build.rs` только склеивает `scene.h` с `shaders.metal` в `stitched_shaders.metal`. Шейдеры компилирует сама программа при запуске через `newLibraryWithSource` (системный Metal) | [П] `build.rs`, функция `emit_stitched_shaders`; `gpui-pre-apple/src/metal_renderer.rs:265` |
| Кто включает `runtime_shaders` | `gpui-kit` 0.11.0 подключает `gpui-pre-platform` с features `font-kit`, `wayland`, `runtime_shaders` как обязательную зависимость | [П] `Cargo.toml` опубликованного `gpui-kit` 0.11.0 |
| Нужен ли cmake | Нет: в дереве для macOS нет крейтов `cmake`, `bindgen`, `pkg-config`. В документации cmake требуется только для Windows | [П] `cargo tree`; `website/docs/installation.md` |
| Другие вызовы Xcode в build-скриптах | Из 46 крейтов с `build.rs` в дереве `xcrun` упоминает только `gpui-pre-apple` | [П] поиск по `build.rs` всех крейтов дерева |
| Что нужно из системы | Command Line Tools (clang компилирует C-код tree-sitter через `cc`), macOS 15+ по документации | [П] `website/docs/installation.md`; `cargo tree -i cc` |
| `cbindgen` | Сборочная зависимость `gpui-pre-apple`, чистый Rust, генерирует `scene.h` из приложенных исходников `vendor/gpui` | [П] |

Цена `runtime_shaders`: шейдеры компилируются при каждом запуске приложения. Величина задержки не измерялась [?]. Для релизных сборок позже можно собирать с предкомпилированными шейдерами на машине с Xcode [?].

## C. Окно и dock

### Типы и модули

| Задача | Тип / функция | Модуль |
|---|---|---|
| Приложение | `application()`, `init(cx)`, `open_window(options, cx, build)` — окно сразу оборачивается в `Root` | `gpui_kit` (`crates/kit/src/lib.rs`) |
| Область dock | `DockArea`, создаётся через `DockSkin::dock_area(id, version, window, cx)` → `(Entity<DockArea>, Rc<DockSkin>)` | `gpui_kit::component::dock` (`crates/component/src/dock/mod.rs:197`) |
| Описание раскладки | `DockLayout::h_split()`, `v_split()`, `tabs()`, `.child(layout, Option<Pixels>)`, `.panel_view(handle, cx)` | `crates/base/src/dock/layout/builder.rs` |
| Размещение | `DockArea::set_center`, `set_dock(DockPlacement::{Left,Right,Bottom}, ...)`, `set_dock_size`, `toggle_dock`, `set_dock_collapsible`, `add_panel` | `crates/base/src/dock/dock_area.rs` |
| Панель | трейты `BasePanel` (обязателен `panel_name`) и `Panel` (заголовок, кнопки; всё по умолчанию), плюс `EventEmitter<PanelEvent>`, `Focusable`, `Render`. Обёртка `panel_handle(entity)` | `crates/base/src/dock/panel.rs:21`; `crates/component/src/dock/panel.rs:71,325` |
| Сохранение раскладки | `DockArea::dump(cx)` → `DockAreaState` (serde), `load(state, window, cx)`, `register_panel(cx, name, factory)`, событие `DockEvent::LayoutChanged` | `crates/base/src/dock/dock_area.rs:817,895`; `registry.rs:111` |
| Дерево файлов | `tree(&state, render_item)`, `TreeState`, `TreeItem`, `TreeEvent` | `gpui_kit::component::tree` (`crates/base/src/tree.rs`, `crates/component/src/tree.rs`) |
| Редактор | `Editor::new(&state)`, `EditorState` | `gpui_kit::component::input` |

Логика dock (дерево раскладки, перетаскивание, сериализация) живёт в `gpui-base`, оформление — в `gpui-component`.

### Готовые примеры

| Файл | Что показывает |
|---|---|
| `examples/dock/src/main.rs` (608 строк) | Полный каркас: заголовок, центр с вкладками, левый, нижний и правый dock, сохранение раскладки в JSON, строка состояния с кнопками сворачивания |
| `examples/editor/src/main.rs` (1208 строк) | Редактор с деревом файлов, диагностикой и фиктивными LSP-провайдерами |
| `website/component/dock.md`, `website/base/dock.md` | Документация |

### Набросок

API сверен с `examples/dock/src/main.rs` и сигнатурами в исходниках. Код не компилировался [?].

```rust
use gpui_kit::component::{
    dock::{BasePanel, DockArea, DockLayout, DockPlacement, DockSkin, Panel, PanelEvent, panel_handle},
    input::{Editor, EditorState},
    list::ListItem,
    tree::{TreeItem, TreeState, tree},
};
use gpui_kit::*;
use std::rc::Rc;

// Одна панель; FilesPanel и BottomPanel устроены так же.
struct EditorPanel {
    focus: FocusHandle,
    editor: Entity<EditorState>,
}

impl EditorPanel {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("typescript")
                .line_number(true)
                .folding(true)
        });
        Self { focus: cx.focus_handle(), editor }
    }
}

impl EventEmitter<PanelEvent> for EditorPanel {}
impl Focusable for EditorPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle { self.focus.clone() }
}
impl BasePanel for EditorPanel {
    fn panel_name(&self) -> &'static str { "EditorPanel" }
}
impl Panel for EditorPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { "main.ts" }
}
impl Render for EditorPanel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Editor::new(&self.editor).size_full()
    }
}

struct Workspace {
    dock_area: Entity<DockArea>,
    _skin: Rc<DockSkin>,
}

impl Workspace {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (dock_area, skin) = DockSkin::dock_area("main", Some(1), window, cx);

        let files = cx.new(|cx| FilesPanel::new(cx));     // внутри: TreeState + tree(...)
        let editor = cx.new(|cx| EditorPanel::new(window, cx));
        let bottom = cx.new(|cx| BottomPanel::new(cx));

        let center = DockLayout::h_split()
            .child(DockLayout::tabs().panel_view(panel_handle(editor), cx), None);
        let left = DockLayout::v_split()
            .child(DockLayout::tabs().panel_view(panel_handle(files), cx), None);
        let bottom = DockLayout::v_split()
            .child(DockLayout::tabs().panel_view(panel_handle(bottom), cx), None);

        dock_area.update(cx, |area, cx| {
            area.set_center(center, window, cx);
            area.set_dock(DockPlacement::Left, left, window, cx);
            area.set_dock_size(DockPlacement::Left, px(260.), window, cx);
            area.set_dock(DockPlacement::Bottom, bottom, window, cx);
            area.set_dock_size(DockPlacement::Bottom, px(200.), window, cx);
        });

        Self { dock_area, _skin: skin }
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().flex_col()
            .child(div().flex_1().min_h_0().child(self.dock_area.clone()))
    }
}

fn main() {
    application().with_assets(assets::Assets).run(|cx| {
        init(cx);
        open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| Workspace::new(window, cx))
        })
        .expect("failed to open window");
    });
}
```

Дерево файлов внутри `FilesPanel`:

```rust
let state = cx.new(|cx| TreeState::new(cx).items(vec![
    TreeItem::new("src", "src").expanded(true)
        .child(TreeItem::new("src/main.ts", "main.ts")),
]));
// в render:
tree(&state, |ix, entry, selected, _window, _cx| {
    ListItem::new(ix).selected(selected).child(entry.item().label.clone())
})
```

## D. Редактор кода

Редактор — `EditorState` + `Editor` из `gpui_kit::component::input`; движок в `crates/base/src/input/` (около 40 тыс. строк), подсветка в `crates/component/src/highlighter/`. Это текстовый виджет: файлового ввода-вывода, понятия «документ на диске» и состояния «изменён» в нём нет [П].

### Что есть сейчас

| Возможность | Состояние | Источник |
|---|---|---|
| Буфер | `ropey::Rope`, версия закреплена точно: `=2.0.0-beta.1` (бета). Смещения — байты UTF-8 | [П] корневой `Cargo.toml`; `crates/base/src/input/base/rope_ext.rs` |
| Подсветка tree-sitter | tree-sitter 0.26.13, грамматики включаются features. Запросы `highlights`, `injections`, `locals`. Свои грамматики регистрируются через `LanguageRegistry::singleton().register(name, &GrammarConfig)` | [П] `crates/component/src/highlighter/registry.rs:561` |
| TS, JS, JSON, HTML, Markdown | Есть, со своими запросами подсветки и инъекциями (HTML → JS, CSS; Markdown → HTML; JS, TS → JSON, CSS, HTML) | [П] `highlighter/languages.rs` |
| TSX | Грамматика есть, но запрос подсветки — только стандартный `tree_sitter_typescript::HIGHLIGHTS_QUERY`, без инъекций. Качество не проверено | [П] `languages.rs:538`; качество [?] |
| JSX | Отдельного языка и алиаса `jsx` нет. Грамматика JavaScript разбирает JSX; в запросе `languages/javascript/highlights.scm` нет правил с `jsx` | [П] `languages.rs:213`; поиск по `.scm` |
| CSS, SCSS | CSS есть. `scss` — алиас на грамматику CSS: вложенность, `$переменные`, `@mixin` она не разбирает | [П] `languages.rs:195`; последствия [?] |
| Разбор больших файлов | Синхронный разбор только до 256 КБ и с бюджетом 2 мс, иначе фоновый разбор с задержкой 150 мс. Строки длиннее 10 000 символов не подсвечиваются | [П] `highlighter/input_adapter.rs:33-35`; `base/element.rs:64` |
| Заявленный предел | README: «Stable performance at 200K lines». Тестов и бенчмарков на это в репозитории нет; пример `examples/large-text` — 10 тыс. строк в `Textarea` | [П] `README.md:45`; `crates/base/benches/` |
| Файл в 100 тыс. строк | Не проверено. TS-файл такого размера (3–4 МБ) пойдёт по фоновому пути разбора | [?] |
| Мультикурсор | Есть: `AddCursorAbove`, `AddCursorBelow`, Option+клик, `add_selection(range, cx)`; правки применяются ко всем курсорам, undo — одной транзакцией | [П] `base/state.rs:105,3841`; `website/component/editor.md` |
| Колоночное выделение | Есть мышью: Option+Shift+перетаскивание. Это мультикурсор, а не постоянный блочный режим | [П] `website/component/editor.md`, раздел «Keyboard shortcuts and column selection» |
| Расширение выделения по синтаксису | Нет | [П] поиск по `crates/base`, `crates/component` |
| «Выделить следующее вхождение» | Нет | [П] список действий `base/state.rs:83-133` |
| Undo, redo | Есть: транзакции, склейка набора, до 1000 транзакций, Cmd+Z, Cmd+Shift+Z. Публичных методов `undo()`, `redo()` и группировки транзакций нет, только действия `Undo`, `Redo` | [П] `base/undo_manager.rs`; `base/state.rs:308-310` |
| Поиск и замена | Есть панель (Cmd+F), замена текущего и всех, API для своей панели (`set_search_query`, `next_search_match`, `replace_all_search_matches`). Поиск только буквальный (Aho-Corasick), регистр игнорируется только для ASCII. Регулярных выражений и «слова целиком» нет | [П] `crates/base/src/input/editor/search.rs:2,31,354` |
| Сворачивание | Есть: кандидаты из дерева tree-sitter, значки в поле слева, `set_folded`, `fold_all`, `unfold_all`, `fold_at_level`. Действий и клавиш для сворачивания нет | [П] `base/state.rs:13930-14028`; `editor/display_map/README.md` |
| Номера строк | Есть: `.line_number(true)`, настройка `GutterStyle` | [П] `website/component/editor.md` |
| Отступы | `TabSize { tab_size, hard_tabs }`, `set_tab_size` на лету, направляющие отступов, умный отступ по Enter, автозакрытие скобок | [П] `editor/indent.rs:502-511`; `editor.md` |
| `.editorconfig` | Нет | [П] поиск по репозиторию |
| Перенос строк | Есть: `soft_wrap` | [П] `base/state.rs:13773` |
| Автосохранение, слежение за файлом | Нет. Есть события `InputEvent::Blur`, `InputEvent::Change`, `InputEditsEvent` (пошаговые правки) и `Context::observe_window_activation` в GPUI. `notify` 8.2 есть в дереве, но используется только для тем | [П] `base/state.rs:141-163`; `gpui-pre/src/app/context.rs:410`; `component/src/theme/registry.rs` |
| Замена текста из кода | `set_value` (сбрасывает undo, выделение, прокрутку), `replace_all` (сохраняет undo, сбрасывает выделение и прокрутку), `insert`, `replace` (у курсора), `apply_lsp_edits(&Vec<TextEdit>)` (правки по диапазонам, применяются по очереди к уже изменённому тексту). Атомарный `replace_text_in_ranges` — только `pub(crate)` | [П] `base/state.rs:1312-1400,4525`; `editor/lsp/mod.rs:143` |
| Форматирование | Нет ни действия, ни провайдера | [П] поиск; структура `Lsp` в `editor/lsp/mod.rs` |
| IME | Есть: реализация `EntityInputHandler` с marked text и позицией окна кандидатов; тесты на композицию, undo композиции | [П] `base/state.rs:4813`, тесты `test_ime_*` |
| Unicode | Курсор и удаление по графемам (`unicode-segmentation`), пересчёт в UTF-16 для платформы, тесты с CJK | [П] `base/rope_ext.rs`; `base/state.rs:11595` |
| Декорации | Есть: текстовые, диапазонные, в поле слева, на полосе прокрутки; диапазоны следуют за правками | [П] `editor/decorations.rs`; `editor.md` |
| Переход к строке, комментирование строки, парная скобка, перемещение и дублирование строки | Нет | [П] поиск по `crates/base/src/input`, `crates/component/src/input` |

### Соответствие требованиям ТЗ

Доработка: S — до 2 дней, M — до 2 недель, L — больше. Оценки грубые.

| Требование | Итог | Чем подтверждено | Доработка | Снаружи или форк |
|---|---|---|---|---|
| **ED-1.** Подсветка tree-sitter: TS, TSX, JS, JSX, JSON, CSS, SCSS, HTML, Markdown | **Частично.** TS, JS, JSON, CSS, HTML, Markdown — есть. TSX — упрощённый запрос. JSX — через язык `javascript`, имя сопоставляем сами. SCSS — на деле грамматика CSS | `highlighter/languages.rs:195,213,247,538` | S–M: зарегистрировать `tree-sitter-scss` (1.0.0, MIT, на crates.io) и свои запросы для TSX, JSX | Снаружи: `LanguageRegistry::register`. Совместимость `tree-sitter-scss` 1.0.0 с tree-sitter 0.26 [?] |
| **ED-2.** Мультикурсор, колоночное выделение, расширение и сужение по синтаксису | **Частично.** Мультикурсор и колоночное выделение мышью — есть. Расширения и сужения по синтаксису нет | `base/state.rs:105-106,3841`; `editor.md`; поиск | M | Снаружи возможно [?]: дерево редактора наружу не отдаётся, но `SyntaxHighlighter::tree()` и `set_highlighter_factory` публичны — либо свой адаптер подсветки, либо отдельный разбор по команде, затем `set_selected_range`. Чище — правка в форке или PR |
| **ED-3.** Undo, redo, поиск и замена с regex | **Частично.** Undo, redo, буквальный поиск и замена — есть. Regex нет, регистр только ASCII (кириллица без учёта регистра не ищется) | `base/undo_manager.rs`; `editor/search.rs:2,354` | M | Снаружи: `searchable(false)`, свой поиск крейтом `regex` по `Rope`, подсветка декорациями, замена через `apply_lsp_edits`. Одна ли это запись undo при «заменить всё» [?]. Иначе форк: regex-режим в `SearchMatcher` |
| **ED-4.** Сворачивание, номера строк, отступы по `.editorconfig` | **Частично.** Сворачивание и номера строк — есть. `.editorconfig` нет | `base/state.rs:13930-14028`; `editor/indent.rs:511` | S | Снаружи: разбор `.editorconfig` своим кодом, `set_tab_size`; обрезка пробелов, финальный перевод строки, кодировка — в нашем слое сохранения. Клавиши сворачивания привязать самим |
| **ED-5.** Автосохранение при потере фокуса, подхват внешних изменений | **Нет** (вне зоны виджета) | Отсутствие файлового кода в `crates/base/src/input`; события в `base/state.rs:141` | M | Снаружи: своя модель документа, `InputEvent::Blur` и `observe_window_activation`, `notify` для слежения. Мягкая перезагрузка без потери прокрутки — через diff и `apply_lsp_edits` [?] |
| **ED-6.** Форматирование через LSP или Prettier, по команде и при сохранении | **Нет** | Поиск; `editor/lsp/mod.rs` | M | Снаружи: `textDocument/formatting` в нашем LSP-клиенте → `apply_lsp_edits`; Prettier — внешний процесс → diff → правки. Правки подавать от конца к началу (метод применяет их по очереди) |
| **ED-7.** IME и Unicode, кириллица, эмодзи | **Есть** по коду и тестам; вживую не проверено | `base/state.rs:4813`, тесты `test_ime_*`, `test_cursor_moves_and_deletes_whole_graphemes` | S (проверка) | Доработка не ожидается. Оговорки: поиск без учёта регистра только для ASCII; позиции LSP считаются в символах, а не в UTF-16 (см. раздел E) |

## E. LSP

**Готового LSP-клиента нет [П].** Редактор даёт только трейты-провайдеры и интерфейс к ним; запуск сервера, JSON-RPC, `initialize`, синхронизацию документа пишем сами. В `crates/base` и `crates/component` нет кода транспорта (поиск по `Content-Length`, `jsonrpc`). Пример `examples/editor` использует фиктивный `ExampleLspStore`.

### Точки интеграции

Настраиваются через `state.lsp_mut()` (структура `Lsp`, `crates/base/src/input/editor/lsp/mod.rs`).

| Возможность LSP | Точка в редакторе | Что делает редактор сам |
|---|---|---|
| `textDocument/completion` | `CompletionProvider`: `completions(text, offset, trigger, window, cx) -> Task<Result<CompletionResponse>>`, `is_completion_trigger`, `resolve_completions`, `inline_completion` | Меню, фильтрация по префиксу, вставка, действие `ShowCompletions` (клавиша по умолчанию не назначена) |
| `textDocument/hover` | `HoverProvider::hover -> Option<lsp_types::Hover>` | Всплывающее окно с задержкой |
| `textDocument/definition` | `DefinitionProvider::definitions -> Vec<LocationLink>` | Cmd+наведение, Cmd+клик, действие `GoToDefinition`. Переход внутри текущего документа; для другого файла вызывается хук `Lsp::show_document` (`ShowDocumentHandler`) |
| `textDocument/codeAction` | `CodeActionProvider`: `code_actions`, `perform_code_action` | Меню по Cmd+. |
| Диагностика | `state.diagnostics_mut()` → `DiagnosticSet` (`clear`, `extend`, `push`) | Подчёркивание, всплывающее окно |
| `textDocument/semanticTokens/range` | `DocumentRangeSemanticTokensProvider` | Раскраска поверх tree-sitter |
| `textDocument/documentColor` | `DocumentColorProvider` | Образцы цвета |
| Применение правок | `apply_lsp_edits(&Vec<TextEdit>)` | — |
| Signature help, rename, references, formatting, inlay hints, document symbols | Нет | — |

### Что нужно для автодополнения и перехода к объявлению через typescript-language-server

1. Свой LSP-клиент: запуск `typescript-language-server --stdio`, обрамление сообщений, `initialize` и `initialized`, сопоставление запросов и ответов. Писать самим или взять готовый крейт клиента (выбор — открытый вопрос; код LSP из Zed под GPL не использовать).
2. Синхронизация документа: `textDocument/didOpen`, затем `didChange` по событию `InputEditsEvent` (отдаёт упорядоченные правки и `Rope` после каждой), `didSave`, `didClose`.
3. Реализовать `CompletionProvider` и `DefinitionProvider`, положить в `state.lsp_mut().completion_provider` и `definition_provider`.
4. Задать `state.lsp_mut().show_document`: открывать целевой файл во вкладке dock и ставить выделение.
5. Назначить клавиши для `ShowCompletions` и `GoToDefinition`.
6. Пересчёт позиций: `RopeExt::position_to_offset` и `offset_to_position` считают колонку в символах Unicode (`crates/base/src/input/base/rope_ext.rs:331-344`) [П], а LSP по умолчанию — в единицах UTF-16. На строках с эмодзи позиции разойдутся, нужен свой пересчёт на границе клиента.
7. Провайдеры вызываются в главном потоке и возвращают `Task`; ввод-вывод сервера вести в фоне.

Типы `lsp-types` 0.97.0 стоят в сигнатурах трейтов, поэтому наша версия крейта должна совпадать.

## Лицензии

| Что | Лицензия | Статус |
|---|---|---|
| `gpui-pre` и все `gpui-pre-*` в дереве (apple, macos, platform, macros, collections, refineable, derive-refineable, sum-tree, scheduler, shared-string, util, http-client, ztracing, ztracing-macro) | Apache-2.0 | [П] `cargo metadata` |
| Соответствующие крейты в Zed (`crates/gpui*`, `collections`, `refineable`, `sum_tree`, `scheduler`, `util`, `http_client`) | Apache-2.0 | [П] поле `license` в `Cargo.toml` |
| `gpui-kit`, `gpui-component`, `gpui-base`, `gpui-component-macros`, `gpui-kit-assets` | Apache-2.0 | [П] |
| `zed-font-kit` | MIT OR Apache-2.0 | [П] |
| GPL-крейтов Zed в дереве зависимостей | Нет | [П] |

Дерево для `aarch64-apple-darwin` с features из раздела A — 418 крейтов. **Не под Apache-2.0, MIT или BSD:**

| Крейт | Лицензия | Замечание |
|---|---|---|
| `cbindgen` 0.28.0 | MPL-2.0 | Только сборочная зависимость `gpui-pre-apple`, в бинарник не попадает |
| `option-ext` 0.2.0 | MPL-2.0 | Попадает в бинарник (через `dirs-sys`). MPL — копилефт на уровне файлов; нужен учёт при распространении |
| 22 крейта ICU4X (`icu_*`, `zerovec*`, `yoke*`, `zerofrom*`, `tinystr`, `litemap`, `writeable`, `potential_utf`, `zerotrie`) | Unicode-3.0 | Разрешительная |
| 2 крейта | (MIT OR Apache-2.0) AND Unicode-3.0 | Разрешительная |
| `notify` 8.2.2 | CC0-1.0 | Общественное достояние |
| Остальные | Zlib, 0BSD, Unlicense, BSL-1.0 — как альтернатива или единственная (2 крейта Zlib, 2 крейта 0BSD) | Разрешительные |

Не проверено: лицензия набора иконок Lucide внутри `gpui-kit-assets`; деревья зависимостей для Linux и Windows; лицензии C-исходников внутри крейтов грамматик (сами крейты MIT) [?].

## F. Риски и открытые вопросы этапа 0

### Риски, по убыванию важности

1. **Версия Rust.** Локально 1.97.1; снимок GPUI писался под toolchain 1.98.1, `rust-version` нигде не объявлен, документация называет 1.92. Сборка не проверялась. Первое действие этапа 0 — `cargo check` на минимальном каркасе; если не соберётся, нужно обновление stable с согласия владельца.
2. **Пробелы редактора относительно ТЗ.** Нет: regex-поиска, расширения выделения по синтаксису, `.editorconfig`, автосохранения и перезагрузки, форматирования. Часть обходов упирается в закрытый API: нет публичной атомарной правки нескольких диапазонов, нет публичных `undo`, `redo` и группировки транзакций, дерево разбора наружу не отдаётся. Вероятен форк `gpui-base` или PR в апстрим.
3. **Нестабильность API и цепочка поставки.** Еженедельные релизы с ломающими изменениями; GPUI приходит неофициальными снимками `gpui-pre`, которые публикует один аккаунт; `ropey` закреплён на бета-версии; README отстаёт от кода. Смягчение: точные версии, `Cargo.lock` в репозитории, обновление по расписанию.
4. **LSP целиком на нас.** Клиент, синхронизация документа, пересчёт позиций из символов в UTF-16, переход между файлами. Это отдельный заметный объём, не «подключить и настроить».
5. **Большие файлы.** «200K lines» заявлено только в README, без тестов. Поведение на 100 тыс. строк (открытие, набор, прокрутка, фоновый разбор, поиск) нужно измерить в прототипе.
6. **Качество подсветки TSX, JSX, SCSS.** Для TSX упрощённый запрос, для JSX нет своих правил, SCSS разбирается как CSS. Нужна визуальная проверка и, вероятно, свои запросы и грамматика.
7. **`runtime_shaders`.** Обходит отсутствие Xcode, но компилирует шейдеры при каждом запуске. Влияние на время старта не измерено.

### Открытые вопросы

- Собирается ли `gpui-kit` 0.11.0 на rustc 1.97.1 и macOS 26.2 только с Command Line Tools?
- Время холодной сборки и размер бинарника с шестью грамматиками.
- Задержка запуска из-за `runtime_shaders`.
- Группирует ли `apply_lsp_edits` несколько правок в одну запись undo; сохраняет ли прокрутку и курсоры?
- Как редактор обращается с CRLF: сохраняет ли окончания строк исходного файла?
- Совместим ли `tree-sitter-scss` 1.0.0 (2024) со средой tree-sitter 0.26.13?
- Работает ли IME (в том числе русская раскладка, эмодзи-панель) в реальном окне на macOS 26.2?
- Какой крейт LSP-клиента брать и под какой лицензией; поддерживает ли typescript-language-server кодировку позиций, отличную от UTF-16?
- Нужен ли `gpui-fast` (отдельный форк движка от Longbridge): что он даёт редактору и насколько стабилен?
- Лицензия иконок Lucide в `gpui-kit-assets`.
- Готовы ли мейнтейнеры gpui-kit принимать PR с недостающими функциями редактора (regex-поиск, публичный API транзакций), или закладываемся на форк?
