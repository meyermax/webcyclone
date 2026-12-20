# Отчёт станции «вид разницы» (шаг 6б, часть Д, UI-28)

Дата: 2026-12-19. Ветка `s6a-theme` (до станции равнялась `main`, коммит `ed0f75c3`). Запись решения — `docs/decisions/0154-diff-view.md`. План — `docs/plans/stage-6b.md`, «Дополнение от 2026-12-19», решения 55, 61, 62.

**Главное.** Номера строк посередине и флажок со стрелкой отката в средней полосе (пункты (1)–(2) снимка) без правки копии библиотеки не делаются — сначала я остановился на них и не правил `third_party` (варианты с ценой — вопрос 1). **2026-12-20 владелец выбрал вариант А** (решения 63–65 плана): сделан патч `0009` копии gpui-kit — номера обеих сторон посередине, одна полоса между ними с флажком и стрелкой, высота строки редактора; во вкладке коммита у изменения и флажок, и стрелка отката; у Revert Difference — клавиши из данных. Всё остальное из задания сделано раньше.

## Шаг 0: разведка

Подробно — `0154`, раздел «Разведка». Коротко:

| Пункт | Без правки копии | Почему |
| --- | --- | --- |
| (1) Номера обеих сторон посередине | нет | `Diff` собирает каждую ячейку раскладки «рядом» одинаково: `[номера][полоса маркеров][знак][текст]` (`third_party/gpui-component/src/diff/mod.rs`, `code_line`); номера старой стороны всегда у левого края. Порядок не настраивается |
| (2) Флажок и стрелка у изменения посередине | нет (частично есть) | Полоса маркеров — квадрат в строку в ячейке своей стороны, один маркер на строку. Флажок или стрелка уже стоят в полосе новой стороны — у середины, но справа от её номеров, и только что-то одно |
| (3) Свернуть неизменённое | да | `DiffState::set_context_lines` |
| (4) Заголовки сторон | да | свой ряд над видом |

## Что сделано

### После решения владельца (2026-12-20, решения 63–65)

1. **Патч `0009` копии gpui-kit** (`third_party/patches/0009-diff-numbers-in-the-middle.patch`, 185 строк правки в `diff/mod.rs` и `diff/state.rs`): `Diff::middle_gutters(true)` — в раскладке «рядом» старая колонка зеркальна, её номера у её правого края, между номерами сторон одна полоса шириной в две строки, она показывает маркер любой стороны строки и стоит и там, где у новой стороны строки нет (удалённые строки); в одной колонке номера остаются слева, как у эталона. `Diff::row_height(px)` — высота строки снаружи. Без настроек вид прежний (тест). Уведомления двух файлов — в патче `0001`, строка таблицы `third_party/README.md`, заголовок патча, черновик предложения авторам `docs/plans/stage-2/upstream/08-diff-numbers-in-the-middle.md`, свои тесты `crates/editor/tests/fork/diff.rs`; `scripts/update-third-party.sh --check` проходит.
2. **Строки разницы — высотой строки редактора** (`0141`): новая функция API видов `elements::code_line_height` (ядро даёт её `crate::code_line_height`); без ядра — прежняя высота.
3. **Вкладка коммита: флажок и стрелка у изменения** в средней полосе (решение 64); стрелка и Revert Difference откатывают изменение рабочего файла с теми же проверками, что во вкладке рабочего файла; изменение уходит, его флажок с ним, «N differences, M included» и окно Commit следуют. Во вкладке рабочего файла — стрелка, во вкладке двух ревизий — метка текущего изменения.
4. **Клавиши Revert Difference** — `diff.applyLeftSide` данных: ⌃⌘→ на macOS, Ctrl+Alt+R на Windows и Linux (решение 65).
5. **Снимки пересняты** с номерами посередине: `diff-split-dark.png`, `diff-split-light.png`, `diff-unified-dark.png`, `diff-commit-dark.png` (во вкладке коммита у каждого изменения флажок и стрелка, одно изменение вне коммита, флажок файла частичный, «3 differences, 2 included»).

### До решения владельца (2026-12-19)

1. **Полоса кнопок эталона** (Toolbar «Difference»): Previous Difference, Next Difference, Jump to Source, `|`, Compare Previous File, счётчик «1 file» / «2/3 files», Compare Next File, `|`, Collapse Unchanged Fragments; справа — подсказка полосы, «3 differences» (во вкладке коммита «3 differences, 2 included»), две кнопки раскладки рисунками «две колонки» и «одна колонка». Каждая кнопка — команда реестра, подсказка с клавишами, как пишет Find Action; недоступная — выключена; переключатели отмечены и для читателя экрана. Слова — эталона (`DiffBundle.properties` открытого `intellij-community`). Прежние «Change 2 of 3», кнопка отката и строка «HEAD x vs Working Tree» из полосы ушли (откат — стрелкой у изменения и командой, что это за стороны — в заголовках).
2. **Переход по файлам в той же вкладке** (решение 62). Список вкладки — тот, откуда её открыли, по тому, что она сравнивает: окно Commit (его файлы в его порядке, следует за окном), файлы коммита журнала, Show Diff with Working Tree дерева веток; Show Diff редактора и окна Project — без списка и без стрелок. Заголовок вкладки идёт за файлом, на краях стрелки выключены, Find Action предлагает только ту сторону, где есть файл (ключи контекста `git-diff-previous-file`, `git-diff-next-file`). Плагин помнит, какая вкладка какой файл показывает (`diff/tabs.rs`): открыть файл ещё раз — вывести вкладку, которая его показывает, или вернуть к нему вкладку, открытую с ним, а не открыть вторую.
3. **Next Difference на последнем изменении — как в эталоне: спрашивает.** Посмотрел в открытом репозитории эталона (`platform/diff-impl/.../DiffRequestProcessor.java`, класс `DiffNavigator`: `prepareGoNext` показывает подсказку и взводит состояние, `canGoNextNow` — второе нажатие идёт; настройка `GO_TO_NEXT_FILE_ON_NEXT_DIFFERENCE` по умолчанию включена). У нас так же: первое нажатие — в полосе «Press again to go to the next file», второе — первое изменение следующего файла; Previous Difference на первом — «…previous file», затем последнее изменение предыдущего. Вкладка одного файла ходит по кругу, как раньше.
4. **Заголовки сторон**: слева — замок, ревизия (`HEAD 1a2b3c4`, `Commit …`, `Index`) и приглушённо путь; справа — «Current version» для рабочего файла, иначе ревизия с замком; «New file» слева, «Deleted» / «Renamed from …» справа. Во вкладке коммита у правого заголовка — **флажок всего файла в трёх состояниях**, согласованный с флажками изменений и с флажком файла в окне Commit (щелчок делает то же, что флажок в окне).
5. **Свернуть неизменённое**: кнопка и команда; по умолчанию свёрнуто (3 строки вокруг изменения, как было), выбор помнится, как раскладка.
6. **Перейти к исходнику** (F4, ⌘↓): рабочий файл в редакторе на первой строке текущего изменения; со стороны-ревизии — на строке рабочего файла, которая там сейчас (плагин сравнивает ревизию с рабочим файлом и переносит строку). Файла в рабочем дереве нет — кнопка выключена или полоса говорит почему.
7. **Клавиши** — из данных раскладки OpenIDEA: Jump to Source F4 / ⌘↓ (F4 на Windows и Linux), Compare Next/Previous File ⌃⇧→/← (Alt+Shift+→/← на Windows и Linux). Свернуть и раскладка — без клавиш (в данных нет).
8. **Прежнее поведение**: Space во вкладке коммита, Revert Difference, флажки изменений, место прокрутки при обновлении сторон, обе раскладки — как были; тесты GIT-3 и GIT-2 проходят без ослабления (одна проверка сменила слова «1 change» → «1 difference»; строки `summary` вкладок со списком получили « file i/n», вкладок без свёртки — « whole»).
9. **Снимки** (кадры отрисовщика, пример `crates/app/examples/diff_pictures`, данные выдуманные): `docs/plans/stage-6b/evidence/diff-split-dark.png`, `diff-split-light.png` (Show Diff with Working Tree ветки `main`: «2/3 files», вторая разница текущая, заголовки, «1 unchanged lines» внизу — файл короткий), `diff-unified-dark.png`, `diff-commit-dark.png` (окно Commit слева, вкладка первого файла: одна группа оставлена вне коммита, флажок файла частичный, «3 differences, 2 included», «1/4 files»).

## Тесты и мутации

Новые тесты:

| Тест | Что держит |
| --- | --- |
| `git::diff::tabs::tests::ui28_the_tab_for_a_file_is_the_one_that_shows_it` | вкладка, ушедшая к файлу, — та, что выводится для него; вкладке, открытой с файлом, велено вернуться; новый файл — своя вкладка |
| `git::diff::tabs::tests::ui28_a_tab_made_again_shows_what_it_showed` | вид, сделанный ядром заново, показывает то, что вкладка показывала или что ей велено; закрытая забыта |
| `git::diff::tests::ui28_a_line_of_the_old_side_on_the_new_one` | перенос строки со стороны-ревизии на рабочий файл |
| `git::diff::files::tests::ui28_the_list_of_the_window_commit` | список окна Commit: порядок окна, свёрнутая папка не прячет файлы, без папок неотслеживаемых |
| `builtin git::diff::ui28_the_lists_of_the_differences_and_jump_to_source` | на настоящем репозитории: списки коммита журнала, рабочего дерева против ревизии, окна Commit; у одного файла — нет; Jump to Source на строку и с переносом со стороны-ревизии; нет файла — ошибка |
| `builtin git::view::ui28_the_bar_is_the_one_of_the_reference` | порядок и имена кнопок полосы, `Toolbar`, отметки переключателей, правая часть справа |
| `builtin git::view::ui28_the_count_of_the_files` | «1 file», «2 files» для ушедшего из списка, нет счётчика и стрелок без списка |
| `builtin git::view::ui28_the_files_of_the_list_in_the_same_tab` | соседний файл в той же вкладке, заголовок и стороны следуют, края выключены, ключи контекста |
| `builtin git::view::ui28_next_difference_goes_to_the_next_file_when_pressed_again` | «нажмите ещё» и переход к первому (последнему) изменению соседнего файла; шаг внутри файла забывает первое нажатие |
| `builtin git::view::ui28_the_headers_of_the_sides` | заголовки: роль, замок/«read-only», «Current version», «New file» |
| `builtin git::view::ui28_the_flag_of_the_whole_file_and_the_count_of_the_included` | флажок файла в трёх состояниях согласован с флажками изменений и окном Commit; «N differences, M included» |
| `builtin git::view::ui28_collapse_unchanged_fragments` | свёртка по умолчанию, переключение, память для следующих вкладок |
| `builtin git::view::ui28_jump_to_source_goes_to_the_line_of_the_current_group` | строка текущего изменения; удалённый файл — некуда, кнопка выключена |
| `builtin git::view::ui28_a_tab_shows_the_file_the_plugin_opens_again` | вкладка возвращается к файлу по слову плагина |
| `application diff::ui28_the_files_of_the_window_commit_from_the_bar_the_keys_and_find_action` | в приложении: файлы окна Commit кнопкой, клавишами данных и из Find Action, одна вкладка, повторное открытие из окна |
| `application diff::ui28_jump_to_source_opens_the_working_file_at_the_line_of_the_difference` | в приложении: F4 открывает рабочий файл с кареткой на строке изменения |
| `editor::fork diff::ui28_the_numbers_of_both_sides_are_in_the_middle` | патч `0009`: старая сторона зеркальна, полоса между номерами в две строки, маркеры обеих сторон в ней, и там, где новой строки нет |
| `editor::fork diff::ui28_without_the_setting_the_numbers_are_at_the_left_of_each_side` | патч `0009`: без настройки вид прежний |
| `editor::fork diff::ui28_the_height_of_a_row_is_given_from_outside` | патч `0009`: высота строки снаружи; без неё — 1,6 размера |
| `editor::fork diff::ui28_one_column_keeps_its_numbers_at_the_left` | патч `0009`: в одной колонке номера слева, полоса в две строки |
| `builtin git::view::ui28_a_tab_of_a_commit_has_the_flag_and_the_arrow_between_the_numbers` | вкладка коммита: номера посередине, флажок и стрелка между ними, стрелка — Revert Difference через реестр, откат идёт, изменение и его флажок уходят, счётчик следует |
| `builtin git::view::ui28_the_arrow_between_the_numbers_and_the_rows_of_the_editor` | вкладка рабочего файла: только стрелка между номерами; строки высотой строки редактора, когда ядро её даёт |
| `application diff::ui28_revert_difference_by_the_keys_of_the_data` | ⌃⌘→ откатывает текущее изменение; строки разницы высотой строки редактора ядра |

Каждая мутация — одно место, прогон одного теста, возврат файла из копии с новым временем (`touch`); скрипт — `mut.py` в scratchpad станции.

Итог: 29 мутаций (24 по коду плагина и вида, 4 по приложению, 1 повтор); 28 убиты с первого раза, M13 выжила — тест «нажмите ещё» не проверял, что шаг внутри файла забывает первое нажатие; тест усилен, повтор M13b убит.

| № | Мутация | Файл: было → стало | Тест | Итог |
| --- | --- | --- | --- | --- |
| M1 | tabs: tab_for does not tell the tab to come back | `diff/tabs.rs`: `tab.wanted = Some(key.clone());` → `(удалено)` | `diff::tabs::tests::ui28_the_tab_for_a_file_is_the_one_that_shows_it` | тест упал |
| M2 | tabs: a tab made again shows the key it is made with | `diff/tabs.rs`: `if let Some(wanted) = entry.wanted.take() {⏎ entry.shown = wanted;⏎ }⏎ entry.shown.clone()` → `if let Some(wanted) = entry.wanted.take() {⏎ entry.shown = wanted;⏎ }⏎ let _ = &entry.shown;⏎ DiffKey::decode(…` | `diff::tabs::tests::ui28_a_tab_made_again_shows_what_it_showed` | тест упал |
| M3 | line_on_new: a line of a group is not at the start of its group | `diff/mod.rs`: `if old_line < group.old.end {⏎ line = group.new.start;⏎ break;⏎ }` → `(удалено)` | `diff::tests::ui28_a_line_of_the_old_side_on_the_new_one` | тест упал |
| M4 | list of the window Commit: collapsed folders hide files | `diff/files.rs`: `tree.rows(&state.choice, state.is_locked(), &BTreeSet::new())` → `tree.rows(&state.choice, state.is_locked(), &state.collapsed)` | `diff::files::tests::ui28_the_list_of_the_window_commit` | тест упал |
| M5 | list of a commit of the log: none | `diff/files.rs`: `self.files_of_commit(id).await` → `{ let _ = id; None }` | `builtin git::diff::ui28_the_lists_of_the_differences_and_jump_to_source` | тест упал |
| M6 | jump from a revision: the line is not carried to the working file | `diff/files.rs`: `(path, difference.line_on_new(line))` → `{ let _ = difference; (path, line) }` | `builtin git::diff::ui28_the_lists_of_the_differences_and_jump_to_source` | тест упал |
| M7 | bar: no room between the left and the right | `views/diff.rs`: `.child(div().flex_1())⏎ .children(self.hint.clone()` → `.children(self.hint.clone()` | `builtin git::view::ui28_the_bar_is_the_one_of_the_reference` | тест упал |
| M8 | count of files: one file as a position | `views/diff.rs`: `(Some(_), 1) => Message::new("diff.files_one"),` → `(удалено)` | `builtin git::view::ui28_the_count_of_the_files` | тест упал |
| M9 | no key context of the neighbors | `views/diff.rs`: `.when_some(context, \|this, context\| this.key_context(context))` → `.when_some(context, \|this, _context\| this)` | `builtin git::view::ui28_the_files_of_the_list_in_the_same_tab` | тест упал |
| M10 | next file: no file at the end of the list is not checked | `views/diff.rs`: `true => at.checked_add(1)?,` → `true => (at + 1) % files.len(),` | `builtin git::view::ui28_the_files_of_the_list_in_the_same_tab` | тест упал |
| M11 | Next Difference at the end goes at once | `views/diff.rs`: `if self.armed == Some(forward) {` → `if true {` | `builtin git::view::ui28_next_difference_goes_to_the_next_file_when_pressed_again` | тест упал |
| M12 | the next file does not go to its first difference | `views/diff.rs`: `if let Some(forward) = self.pending.take() {` → `if let Some(forward) = self.pending.take().filter(\|_\| false) {` | `builtin git::view::ui28_next_difference_goes_to_the_next_file_when_pressed_again` | тест упал |
| M13 | a step in the file does not forget the first press | `views/diff.rs`: `self.armed = None;⏎ self.hint = None;⏎ if count == 0 {` → `if count == 0 {` | `builtin git::view::ui28_next_difference_goes_to_the_next_file_when_pressed_again` | **выжила** — тест усилен, см. M13b |
| M14 | header: a revision at the right is not read-only | `views/diff.rs`: `let working = is_new && self.key.is_working();` → `let working = is_new;` | `builtin git::view::ui28_the_headers_of_the_sides` | тест упал |
| M15 | header: a new file says nothing | `views/diff.rs`: `Change::Added => (change, None),` → `Change::Added => (None, change),` | `builtin git::view::ui28_the_headers_of_the_sides` | тест упал |
| M16 | flag of the file: partly as checked | `views/diff.rs`: `Check::Partial => (self.view_host.text("commit.partial"), Toggled::Mixed),` → `Check::Partial => (self.view_host.text("commit.partial"), Toggled::True),` | `builtin git::view::ui28_the_flag_of_the_whole_file_and_the_count_of_the_included` | тест упал |
| M17 | flag of the file: a click does nothing | `views/diff.rs`: `commit.toggle(&file_id(&self.key.path));` → `let _ = file_id(&self.key.path);` | `builtin git::view::ui28_the_flag_of_the_whole_file_and_the_count_of_the_included` | тест упал |
| M18 | the included are not counted | `views/diff.rs`: `let Some(chosen) = self.chosen_groups() else {⏎ return differences;⏎ };` → `let Some(chosen) = self.chosen_groups().filter(\|_\| false) else {⏎ return differences;⏎ };` | `builtin git::view::ui28_the_flag_of_the_whole_file_and_the_count_of_the_included` | тест упал |
| M19 | the folding is not remembered | `views/diff.rs`: `self.source.set_collapsed(collapsed);` → `(удалено)` | `builtin git::view::ui28_collapse_unchanged_fragments` | тест упал |
| M20 | the folding does not change | `views/diff.rs`: `collapsed.then_some(CONTEXT_LINES)` → `let _ = collapsed;⏎ Some(CONTEXT_LINES)` | `builtin git::view::ui28_collapse_unchanged_fragments` | тест упал |
| M21 | jump: always the first group | `views/diff.rs`: `let group = groups.get(self.current.unwrap_or(0));` → `let group = groups.first();` | `builtin git::view::ui28_jump_to_source_goes_to_the_line_of_the_current_group` | тест упал |
| M22 | jump: a deleted file has somewhere to go | `views/diff.rs`: `if compared.sides.new.is_absent() {⏎ return None;⏎ }⏎ let groups` → `let groups` | `builtin git::view::ui28_jump_to_source_goes_to_the_line_of_the_current_group` | тест упал |
| M23 | the tab does not listen to the plugin | `views/diff.rs`: `if let Some(key) = tabs.take_wanted(&view.tab) {` → `if let Some(key) = tabs.take_wanted(&view.tab).filter(\|_\| false) {` | `builtin git::view::ui28_a_tab_shows_the_file_the_plugin_opens_again` | тест упал |
| M24 | the tab does not tell the plugin what it shows | `views/diff.rs`: `if let Some(tabs) = self.source.tabs() {⏎ tabs.showing(&self.tab, &key);⏎ }` → `(удалено)` | `builtin git::view::ui28_a_tab_shows_the_file_the_plugin_opens_again` | тест упал |
| A1 | open_diff does not ask which tab | `diff/commands.rs`: `let tab = self.diff_tabs.tab_for(key);` → `let tab = key.encode();` | `application diff::ui28_the_files_of_the_window_commit_from_the_bar_the_keys_and_find_action` | тест упал |
| A2 | Compare Previous File without the key of its neighbor | `diff/commands.rs`: `Some(WITH_A_PREVIOUS_FILE),` → `Some(IN_A_DIFF),` | `application diff::ui28_the_files_of_the_window_commit_from_the_bar_the_keys_and_find_action` | тест упал |
| A3 | Jump to Source without F4 | `keys.rs`: `&["f4", "cmd-down"],` → `&["cmd-down"],` | `application diff::ui28_jump_to_source_opens_the_working_file_at_the_line_of_the_difference` | тест упал |
| A4 | Jump to Source does not open the editor | `diff/files.rs`: `self.host.commands.execute(OPEN_FILE.into(), arguments)` → `let _ = (OPEN_FILE, arguments);⏎ Ok(())` | `application diff::ui28_jump_to_source_opens_the_working_file_at_the_line_of_the_difference` | тест упал |
| M13b | a step in the file does not forget the first press (test made stronger) | `views/diff.rs`: `self.armed = None;⏎ self.hint = None;⏎ if count == 0 {` → `if count == 0 {` | `builtin git::view::ui28_next_difference_goes_to_the_next_file_when_pressed_again` | тест упал |

### Мутации патча и средней полосы (2026-12-20)

Итог: 16 мутаций (7 патча копии, 6 вида и API видов, 2 приложения, 1 повтор); 15 убиты с первого раза, A6 выжила — без своего интервала высота строки редактора совпадала с высотой gpui-kit, и тест не видел, даёт ли её ядро; тест задаёт интервал 2, повтор A6b убит. Мутации копии библиотеки правили `third_party/gpui-component` и возвращали его из копии; `--check` после них проходит.

| № | Мутация | Файл: было → стало | Тест | Итог |
| --- | --- | --- | --- | --- |
| P1 | patch: the original numbers before its text | `third_party/gpui-component/src/diff/mod.rs`: `if mirrored {⏎ this.child(indicator)⏎ .child(source)⏎ .children(numbers.into_iter().flatten())` → `if mirrored {⏎ this.children(numbers.into_iter().flatten())⏎ .child(indicator)⏎ .child(source)` | `editor::fork diff::ui28_the_numbers_of_both_sides_are_in_the_middle` | тест упал |
| P2 | patch: no lane where the modified side has no line | `third_party/gpui-component/src/diff/mod.rs`: `let lane = (code.middle && side == DiffSide::Modified)⏎ .then(` → `let lane = (code.middle && side == DiffSide::Modified && false)⏎ .then(` | `editor::fork diff::ui28_the_numbers_of_both_sides_are_in_the_middle` | тест упал |
| P3 | patch: the lane one row wide | `third_party/gpui-component/src/diff/mod.rs`: `let lane_cells = if props.middle_gutters { 2. } else { 1. };` → `let lane_cells = if props.middle_gutters { 1. } else { 1. };` | `editor::fork diff::ui28_the_numbers_of_both_sides_are_in_the_middle` | тест упал |
| P4 | patch: the lane looks at its own side only | `third_party/gpui-component/src/diff/mod.rs`: `positions.extend(other_ix.map(\|other\| code.position(file, side.other(), other)));` → `let _ = other_ix;` | `editor::fork diff::ui28_the_numbers_of_both_sides_are_in_the_middle` | тест упал |
| P5 | patch: the height of a row from outside is not taken | `third_party/gpui-component/src/diff/mod.rs`: `let row_height = props.row_height.unwrap_or(font_size * 1.6);` → `let row_height = props.row_height.map(\|_\| font_size * 1.6).unwrap_or(font_size * 1.6);` | `editor::fork diff::ui28_the_height_of_a_row_is_given_from_outside` | тест упал |
| P6 | patch: the numbers in the middle without the setting | `third_party/gpui-component/src/diff/mod.rs`: `middle_gutters: false,⏎ row_height: None,` → `middle_gutters: true,⏎ row_height: None,` | `editor::fork diff::ui28_without_the_setting_the_numbers_are_at_the_left_of_each_side` | тест упал |
| P7 | patch: one column with a lane of one row | `third_party/gpui-component/src/diff/mod.rs`: `let lane_cells = if props.middle_gutters { 2. } else { 1. };` → `let lane_cells = if middle { 2. } else { 1. };` | `editor::fork diff::ui28_one_column_keeps_its_numbers_at_the_left` | тест упал |
| V1 | view: no numbers in the middle | `crates/builtin/git/src/views/diff.rs`: `.middle_gutters(true)` → `(удалено)` | `builtin git::view::ui28_a_tab_of_a_commit_has_the_flag_and_the_arrow_between_the_numbers` | тест упал |
| V2 | view: the height of the editor is not given | `crates/builtin/git/src/views/diff.rs`: `.when_some(row_height, \|diff, height\| diff.row_height(height))` → `(удалено)` | `builtin git::view::ui28_the_arrow_between_the_numbers_and_the_rows_of_the_editor` | тест упал |
| V3 | view: no arrow in a tab of a commit | `crates/builtin/git/src/views/diff.rs`: `let can_revert = self.key.is_working();` → `let can_revert = self.key.is_working() && !self.key.for_commit;` | `builtin git::view::ui28_a_tab_of_a_commit_has_the_flag_and_the_arrow_between_the_numbers` | тест упал |
| V4 | view: a tab of a commit does not revert | `crates/builtin/git/src/views/diff.rs`: `if !self.key.is_working() {⏎ return;⏎ }⏎ let group = self.current.unwrap_or(0);` → `if !self.key.is_working() \|\| self.key.for_commit {⏎ return;⏎ }⏎ let group = self.current.unwrap_or(0);` | `builtin git::view::ui28_a_tab_of_a_commit_has_the_flag_and_the_arrow_between_the_numbers` | тест упал |
| V5 | view: the arrow before the flag | `crates/builtin/git/src/views/diff.rs`: `.children(flag)⏎ .when(has_flag \|\| can_revert \|\| is_current, \|this\| this.child(arrow))` → `.when(has_flag \|\| can_revert \|\| is_current, \|this\| this.child(arrow))⏎ .children(flag)` | `builtin git::view::ui28_a_tab_of_a_commit_has_the_flag_and_the_arrow_between_the_numbers` | тест упал |
| V6 | API of views: no height of the editor | `crates/view_api/src/elements.rs`: `let line_height = core.line_height.clone()?;⏎ line_height(window, cx)` → `let _line_height = core.line_height.clone()?;⏎ let _ = (window, cx);⏎ None` | `builtin git::view::ui28_the_arrow_between_the_numbers_and_the_rows_of_the_editor` | тест упал |
| A5 | Revert Difference without its keys | `crates/builtin/git/src/keys.rs`: `&["ctrl-cmd-right"],⏎ &["ctrl-alt-r"],` → `&[],⏎ &["ctrl-alt-r"],` | `application diff::ui28_revert_difference_by_the_keys_of_the_data` | тест упал |
| A6 | the core does not give the height of the editor | `crates/ui/src/native_views/mod.rs`: `.with_line_height(crate::code_line_height));` → `);` | `application diff::ui28_revert_difference_by_the_keys_of_the_data` | **выжила** — тест усилен, см. A6b |
| A6b | the core does not give the height of the editor (test made stronger) | `crates/ui/src/native_views/mod.rs`: `.with_line_height(crate::code_line_height),` → `(удалено)` | `application diff::ui28_revert_difference_by_the_keys_of_the_data` | тест упал |

## Что не сделано и не проверено

- Ширина содержимого в раскладке «рядом» с общей полосой (половина полосы на сторону, `measured_lane`) тестом не держится: длинные строки обрезаются по колонке и прокручиваются, как раньше, это видно на снимках, но мутацию этого места тест не увидит.
- Вкладка коммита на Windows и Linux (Ctrl+Alt+R) не нажималась.
- **Настройки (шестерёнка) полосы эталона** — нет: своих настроек разницы нет (вопрос 6).
- Значки стрелок файлов и раскладок — не из набора `0143` (вопрос 4).
- Порядок списка коммита журнала — по путям, как `log::details`; панель коммита журнала показывает файлы папками — порядок может отличаться (папки первыми). Порядок окна Commit — как у окна с открытыми папками; когда станция Г сделает список без папок, `diff/files.rs::commit_window_files` должен взять её порядок.
- Shelf (станция Г): ключа разницы для отложенного ещё нет; список ему — одна строка в `Git::diff_files`.
- То, что ядро роняет вид вкладки при её закрытии (`Drop` убирает её из `DiffTabs`), в приложении не проверял; если вид не роняется, запись остаётся, и `DiffTabs::start` при новом открытии показывает то, что вкладка показывала последней или что ей велено, — это покрыто тестом.
- Клавиши Windows и Linux взяты из данных, на этих системах не нажимались.
- Снимки — кадры отрисовщика, не экран; светлая тема — только «рядом».
- В одной колонке заголовки — две половины, как и «рядом»; к колонкам они там не привязаны.

## Прогоны `ci.sh`

`CARGO_INCREMENTAL=0 sh scripts/ci.sh` с тулчейном тестов из брифа, через `caffeinate -i`, отсоединённо; копия с `--no-fail-fast` у `cargo nextest` (и с путём рабочего дерева вместо `dirname "$0"`, она лежала в scratchpad станции и удалена).

1. 2026-12-19, до продолжения: 3564 из 3568, 4 падения. Три — мои и исправлены (`b956e80c`): точная строка `summary` вкладки коммита в приёмке этапа 3 (« file 2/2»), число привязок плагина, новый код `git.no-working-file` не был объяснён агентам (`crates/control_api/src/codes.rs`, `docs/agent/errors.md` через `scripts/update-plugin-api.sh`). Четвёртое — `plugin-host::lifecycle busy::rel1_a_version_made_since_gets_nothing_the_one_before_owed` — не моё (плагины-примеры и их долги, разницы не касается); в следующих прогонах прошло.
2. 2026-12-20, после слияния `main` и патча `0009`: шаг `format` — одна строка нового теста; исправлено (`e588a433`).
3. 2026-12-20, `e588a433`: **3599 из 3599, все шаги зелёные** (правки копий, формат, тесты, документация, политика зависимостей, лицензии, сборки и clippy без каждого встроенного плагина).


## Вопросы владельцу

1. **Номера строк посередине и флажок со стрелкой там же.** — *Решено владельцем 2026-12-20: вариант А, сделано (патч `0009`).* Варианты были:
   - **А. Патч `0009` копии gpui-kit** (рекомендую): в `diff/mod.rs` — настройка `Diff::gutters_in_the_middle(true)`: в раскладке «рядом» ячейка старой стороны собирается зеркально `[знак][текст][номера]`, полоса маркеров одна — между номерами старой и новой стороны, шириной в две клетки (флажок и стрелка рядом), маркер ищется по обеим позициям строки (`render_cell` уже знает обе); ширина содержимого (`code_width`) — на одну полосу. По умолчанию поведение прежнее. Туда же — `Diff::row_height(px)`, чтобы высота строки была редактора (`0141`). Оценка: 60–90 строк в `mod.rs`, ~100 строк своих тестов (новый файл), уведомление в файле (патч `0001`), строка таблицы `third_party/README.md`, заголовок патча, черновик предложения наверх. Около дня станции.
   - Б. Свой вид разницы на двух редакторах только для чтения с общей прокруткой и своей средней полосой: строк 1500+, пустые строки-выравниватели редактору внове, теряются подсветка слов, свёртка и выделение gpui-kit. Не рекомендую.
   - В. Оставить: номера у сторон, флажок или стрелка — у номеров новой стороны.
2. **Откат во вкладке коммита.** — *Решено (решение 64), сделано по рекомендации а).* У эталона у изменения во вкладке коммита и флажок, и стрелка; у нас там только флажок (решение `0058`: вкладка коммита выбирает, а не откатывает). С вариантом А обе поместятся. Варианты: а) разрешить откат и во вкладке коммита (рекомендую — как эталон); б) оставить только флажок.
3. **Счётчик файлов** — *оркестратор: оставить «2/5 files»; оставлено.* Я написал как эталон — «2/5 files» (`diff.files.count.progress`), а не «2 of 5 files» из брифа. Варианты: оставить (рекомендую) / «2 of 5 files».
4. **Значки стрелок файлов и раскладок** — в наборе `0143` их нет; сейчас стрелки gpui-kit и два рисунка из рамок. Варианты: а) добавить имена в контракт (добавка, 0.4.x; файлы эталона `general/arrowLeft.svg`, `arrowRight.svg` и значки раскладок из `platform/icons`) — рекомендую вместе со следующей добавкой контракта; б) оставить.
5. **Клавиши Revert Difference.** — *Решено (решение 65), сделано по рекомендации.* В данных есть `diff.applyLeftSide` (⌃⌘→ на macOS, Ctrl+Alt+R на Windows и Linux) — у эталона это и есть откат изменения в разнице рабочего файла. Я их не поставил (бриф просил клавиши только кнопкам полосы). Варианты: поставить (рекомендую) / без клавиш, как сейчас.
6. **Шестерёнка настроек разницы** эталона (пропуск пробелов, подсветка слов, число строк вокруг, «переходить к следующему файлу»): своих настроек нет. Варианты: отдельной задачей (рекомендую начать с «переходить к следующему файлу» и числа строк) / не делать.

## Что нажать в окне

1. В проекте с репозиторием поменять два-три файла. Открыть окно Commit (⌘0), встать на файл, ⌘D: вкладка разницы. Сверху полоса: ↑ ↓ ✎ | ← «1/3 files» → | ⨯ … «N differences, M included» и две кнопки раскладки.
2. ⌃⇧→ (или стрелка →) — следующий файл в той же вкладке, заголовок вкладки меняется; ⌃⇧← — назад. На последнем файле → выключена, в Find Action «Compare Next File» серый.
3. F7 до последнего изменения, ещё F7 — в полосе «Press again to go to the next file», ещё F7 — первое изменение следующего файла.
4. Между номерами сторон — флажок изменения и стрелка; стрелка или ⌃⌘→ откатывает текущее изменение и во вкладке коммита, флажок уходит вместе с изменением. Флажок у «Current version» — весь файл в коммит или вон; флажки изменений и окно Commit следуют. Флажок у изменения — флажок файла становится частичным, число «included» меняется.
5. ✎ или F4 — файл в редакторе на строке текущего изменения.
6. ⨯ — показать все неизменённые строки и снова свернуть; новая вкладка открывается так же.
7. В окне Git (⌘9) в коммите открыть разницу файла — те же стрелки по файлам коммита; в дереве веток — Show Diff with Working Tree — по файлам, что отличаются.
