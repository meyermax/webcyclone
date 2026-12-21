# Отчёт станции «фильтры журнала Git» (шаг 6б, часть Б, UI-26)

Дата: 2026-12-20–21. Ветка `s6a-theme` (до станции равнялась `main`, коммит `a3201c55`). Запись решения — `docs/decisions/0151-git-log-filters.md`. План — `docs/plans/stage-6b.md`, решения 49–51.

## Что сделано

1. **Полоса над журналом** (решение 49): поле «Text or hash» (значок поиска, `.*`, `Cc`, крестик очистки), Branch, User, Date, Paths, справа Refresh и число коммитов. Фильтр без выбора — «Branch» со стрелкой, выбранный — «Branch: main» на плашке и «×» сброса. Каждая кнопка — команда реестра (`git.log-choose-*`, `git.log-reset-*`, `git.log-toggle-regex`, `git.log-toggle-match-case`, `git.refresh-log`); прежние кнопки Branch и User раньше открывали списки мимо реестра — теперь тоже команды. «×» в Find Action есть только при выбранном фильтре (ключи контекста `git-log-branch` и др.). Состояние — `LogState` плагина: помнится, пока проект открыт.
2. **Поиск**: тема и тело сообщения; без `Cc` — без регистра в любом письме, с `Cc` — с регистром; `.*` — выражение крейта `regex` (строки сообщения, `^`/`$`), неверное — «This is not a regular expression: …»; 4+ шестнадцатеричных знака — и начало хеша. Каждый знак — новое чтение в фоне на `git.log`, прежнее останавливается; пока читается — «N commits found, searching…». Отдельной кнопки «перейти к хешу или ветке» нет: это делает поле (хеш) и фильтр Branch.
3. **Date**: Any Date, Last 24 Hours, Last 7 Days, Last 30 Days (назад от времени чтения на N × 24 часа, как у эталона), Select… — поле ядра (`dialogs.ask-text`) «2026-12-01..2026-12-15», «2026-12-01..», «..2026-12-15» или один день; ошибка — то же поле с причиной. Сутки — в поясе пользователя; дата — автора (её видно в строке).
4. **Paths**: список ядра с папками и файлами проекта из индекса git (до 50 000); отбор — как `git log --full-history -- <path>` (запись пути отличается от записи у какого-нибудь родителя). **User**: сверху «me (Имя)» — `user.name` конфигурации git, если у него одно значение; авторы — всех пройденных коммитов.
5. **Фильтры складываются**; любой, кроме ветки, даёт плоский список без графа (как фильтр автора в `0050`).
6. **Строка**: граф, тема, **за ней** метки приглушёнными плашками; при нехватке места ужимаются метки (доля сжатия ×1000), тема — только когда меток не осталось; слияние — приглушённым цветом; «Today 14:30», «Yesterday 14:30», иначе как прежде; после полуночи слова пересчитываются. Читатель экрана слышит «тема, метки, автор, дата».
7. **Панель коммита** (решение 50): полоса Show Diff, Expand All, Collapse All; файлы под корнем «папка 8 files», папки «src/components 4 files» (без ветвления склеены), стрелки, значок типа файла ядра, имя цветом состояния; папки выбираются и открываются/закрываются Left/Right/Enter/двойным щелчком; Collapse All оставляет корень открытым. Правая кнопка на файле — меню окон инструментов (`0147`): Show Diff, Jump to Source (у удалённого неактивен), Copy Path (абсолютный путь). Copy у хеша — команда Copy Revision Number.
8. **Клавиши** из данных раскладки: ⌘F / Ctrl+F (`vcs.log.goToRef`) — фокус в поле с выделением; ⌘D / Ctrl+D (`vcs.log.changes.showDiff`) — разница выбранного файла; ⌥⇧⌘C / Ctrl+Alt+Shift+C (`vcs.log.copyRevision`); после слияния с частью Г — F4/⌘↓ для Jump to Source (ниже). Остальным в данных клавиш нет — `WITHOUT_SHORTCUT`.
9. **Агенты**: списки фильтров — `asks` в `policy::CLOSED` (вместо — `git.log-branch`, `git.log-author`, `git.log-date`, `git.log-date-range`, `git.log-path`, `git.log-text`), Copy Path и Copy Revision Number — `control.clipboard`; `docs/agent/closed.md` обновлён.
10. **Тексты** — в ресурсах плагина; чтение с экрана: полоса `Toolbar` «Filters of the log», поле «Text or hash», кнопки с выбранным значением («Branch: side», «Reset Branch»), строки журнала с метками, дерево файлов — `TreeItem` «src, folder, 3 files».
11. **Что найдено при отсеве, приходит по ходу обхода**: каждые 1000 пройденных коммитов найденное уходит в вид, не дожидаясь полной части (100 строк). Без этого единственное совпадение показывалось только в конце обхода — так показал замер (ниже).
12. **Снимки** (кадры отрисовщика, окно скрыто, `crates/app/examples/git_log`, задача `filters`): `docs/plans/stage-6b/evidence/log-filters-dark.png`, `log-filters-light.png` — в поле «catalog», выбраны User «Chen Wu» и Date «Last 7 Days» с «×», метки `feature/catalog`, `v1.1-rc`, `main` за темой, «Today 09:15» и «Yesterday 14:30», панель коммита: «project-dark 5 files», «docs 1 file», «src 4 files», «catalog 3 files», «filters 2 files»; `log-date-filter-dark.png` — открытый список Date с «Last 7 Days (shown)» и Select…. Данные выдуманные; два коммита примера датированы вчера и сегодня в поясе компьютера, поэтому слова на снимке верны в день съёмки.

## Замер (п. 6 задания)

Тем же способом, что журнал этапа 3: история `git fast-import` (как `long_history` тестов плагина), чтение через `LogSource` плагина. Пример `git_log measure` (кадры окна) рассчитан на выпускную сборку, а её станциям собирать нельзя; поэтому замер — тестом `qa1_ui26_the_filters_on_100_thousand_commits` (под `#[ignore]`) **в отладочной сборке тестов**, рядом работала соседняя станция. 100 000 коммитов одной ветки, у каждого — `f.txt`.

| Фильтр | Найдено | `read` вернулся | Первая часть | Всё | С commit-graph: первая часть | Всё |
| --- | --- | --- | --- | --- | --- | --- |
| без фильтра | 100 000 | 0,03 мс | 2 599 мс | 4 248 мс | 4 мс | 2 498 мс |
| текст, один коммит («commit 54321») | 1 | 0,02 мс | 3 133 мс | 3 953 мс | 1 083 мс | 2 358 мс |
| текст без регистра («COMMIT 9») | 11 111 | 0,01 мс | 2 481 мс | 4 010 мс | 4 мс | 2 371 мс |
| выражение `^commit 1[0-9]{4}$` | 10 000 | 0,01 мс | 3 762 мс | 4 084 мс | 1 965 мс | 2 447 мс |
| начало хеша (8 знаков HEAD) | 1 | 0,01 мс | 2 504 мс | 4 067 мс | **26 мс** | 3 155 мс |
| последние 7 дней (таких нет) | 0 | 0,01 мс | — | 3 991 мс | — | 3 526 мс |
| путь `f.txt` (все) | 100 000 | 0,01 мс | 2 495 мс | 4 967 мс | 12 мс | 4 701 мс |

- **Набор не ждёт**: десять чтений подряд, как при наборе «commit 9999» по знаку, каждое бросает прежнее, — вызов `read` занял от 0,000 до 0,014 мс; пока шло последнее, подробности коммита и ссылки ответили через 1,3 мс (поток `git.read`, AR-4). Вид ничего не ждёт по устройству: чтение — задача на потоке `git.log`, части приходят в вид по одной; тест `ar4_ui26_typing_does_not_wait_for_the_reading` проверяет, что каждый знак сразу начинает новое чтение и останавливает прежнее, пока окно рисует кадры.
- Без commit-graph (`git fast-import` его не пишет) `gix` проходит всю историю до первой строки — так было и на этапе 3 (`history.rs`); `git gc` и `git fetch` пишут commit-graph, и тогда первая строка — через миллисекунды.
- До правки п. 11 начало хеша с commit-graph показывалось через 2,4 с (в конце обхода), после — через 26 мс.
- **Прокрутку и кадры окна** с фильтром на 100 тысячах я не мерил: их мерит пример `git_log measure` в выпускной сборке. Список — тот же `uniform_list` (рисуются только строки в поле зрения), что и без фильтра.

## Тесты и мутации

Новые тесты:

| Тест | Где | Что держит |
| --- | --- | --- |
| `ui26_the_text_is_in_the_subject_or_the_body`, `ui26_the_start_of_a_hash_finds_its_commit`, `ui26_the_date_and_the_filters_add_up` | `crates/builtin/git/src/log/history.rs` | текст в теме и теле, регистр, выражение, хеш от 4 знаков, сроки, сложение фильтров, плоский список |
| `ui26_the_field_reads_again_only_when_its_filter_changes` | `crates/builtin/git/src/log/mod.rs` | поле из пробелов — не фильтр, кнопки пустого поля не перечитывают, Show Commit снимает всё |
| `ui26_each_filter_takes_what_git_log_takes` | `crates/app/tests/builtin/git/log.rs` | текст, регистр, выражение (`git log --grep -F/-E/-i`), хеш, путь (`--full-history`), всё вместе, плоский список, неверное выражение, `git.log-text` |
| `ui26_the_days_are_whole_days_in_the_zone_of_the_user` | там же | секунда до полуночи пояса пользователя и полночь, последний день целиком, 24 часа, поле Select… и его ошибки, список Date |
| `ui26_paths_across_a_rename_and_the_list_of_paths` | там же | старый и новый путь, папка, куда перенесён файл, против `git`; список Paths |
| `ui26_me_is_the_one_name_of_the_configuration` | там же | «me» сверху, «(shown)»; с двумя значениями — нет |
| `ar4_ui26_what_is_found_comes_before_the_walk_ends` | там же | найденное приходит по ходу обхода |
| `qa1_ui26_the_filters_on_100_thousand_commits` (`#[ignore]`) | там же | замер |
| `ui26_today_and_yesterday_are_words`, `ui26_the_labels_give_their_room_before_the_subject`, `ui26_a_merge_is_muted`, `ui26_the_folders_of_the_files_open_and_close_by_keys`, `ar4_ui26_typing_does_not_wait_for_the_reading`, `ui26_show_commit_clears_every_filter` | `crates/app/tests/builtin/git/log_view.rs` | вид без приложения: дата словами, место меток, слияние, папки клавишами, набор не ждёт, вниз из поля, неверное выражение, Show Commit |
| `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons`, `ui26_the_bar_and_the_rows_for_a_reader_of_the_screen` | `crates/app/tests/application/git_log_filters.rs` | каждое новое действие — кнопкой, из Find Action, клавишами; чтение с экрана |

**Прежние тесты журнала переведены**, ничего из того, что они держали, не снято:

- `git6_the_window_git_shows_the_log_and_the_files_of_a_commit`, `git6_a_new_reading_keeps_the_place_and_the_selection`, `ar4_git6_the_first_rows_show_while_the_rest_is_read` — текст строки (`LogView::row_text`) теперь в порядке экрана «тема [метки] — автор»; файл коммита — на уровень глубже (под корнем);
- `git6_the_filters_come_from_the_commands` — кнопки фильтров проверяются по запущенным командам (`git.log-choose-branch`, `git.log-choose-user`), а не по прямому показу списка (метод `LogSource::choose` и тип `Choice` удалены — кнопки идут через реестр);
- `git6_the_id_of_the_commit_is_copied` — кнопка запускает Copy Revision Number, буфер — делом команды;
- `git6_the_files_of_a_commit_are_a_tree` → `git6_ui26_the_files_of_a_commit_are_a_tree_with_counts` (корень, числа, закрытые папки);
- `git6_the_commits_of_an_author_have_no_graph` — отсев перенесён из `Reader` в `Selection`, проверяется то же; `git6_the_rows_go_by_parts_with_their_graph` — авторы для списка теперь отмечаются отдельно (`Reader::saw`);
- тесты плагина на репозиториях — `Filter { …, ..Filter::default() }`, разбор `Fed::WrongPattern`.

**Мутации** — скриптом (правка одного места, прогон одного названного теста, возврат файла из копии с новым временем; несобравшихся не было). **57 прогонов: 53 убиты с первого раза, 4 выжили** — во всех четырёх тест не проверял то, что ломала мутация; тесты усилены, и мутации тех же мест убиты повторно (строки `r…`):

- m3 (выражение всегда с регистром) — в тесте на репозитории сообщения в нижнем регистре; добавлено выражение в верхнем регистре без `Cc` против `git -E -i` (r3; модульный тест его тоже ловит — r3b);
- m13 (`has_graph` забывает текст) — тест на репозитории проверял плоскость только вместе с автором; добавлена проверка текста одного (r13);
- m15 (пустое поле — фильтр) — мутация не задевала ни один тест; добавлен модульный тест поля (r15, r15b);
- v10 («×» без выбора) — тест смотрел подпись самой кнопки «×», у которой подписи нет; теперь смотрит её место с подписью «Reset Date» (r10).

| № | Тест | Мутация (файл: было → стало) | Итог |
| --- | --- | --- | --- |
| m1 | `ui26_the_start_of_a_hash_finds_its_commit` | `log/history.rs`: `&& id.to_hex().to_string().starts_with(hash.as_str())` → `&& id.to_hex().to_string().ends_with(hash.as_str())` | тест упал |
| m1b | `ui26_each_filter_takes_what_git_log_takes` | `log/history.rs`: `&& id.to_hex().to_string().starts_with(hash.as_str())` → `&& id.to_hex().to_string().ends_with(hash.as_str())` | тест упал |
| m2 | `ui26_the_text_is_in_the_subject_or_the_body` | `log/history.rs`: `(Some(plain), false) => message.to_lowercase().contains(plain.as_str()),` → `(Some(plain), false) => message.contains(plain.as_str()),` | тест упал |
| m3 | `ui26_each_filter_takes_what_git_log_takes` | `log/history.rs`: `.case_insensitive(!filter.match_case)` → `.case_insensitive(false)` | выжила (см. ниже) |
| m4 | `ui26_the_text_is_in_the_subject_or_the_body` | `log/history.rs`: `.multi_line(true)` → `.multi_line(false)` | тест упал |
| m5 | `ui26_the_start_of_a_hash_finds_its_commit` | `log/mod.rs`: `let hex = query.len() >= 4 &&` → `let hex = query.len() >= 3 &&` | тест упал |
| m6 | `ui26_the_date_and_the_filters_add_up` | `log/mod.rs`: `Self::Last7Days => (Some(now - 7 * 24 * HOUR), None),` → `Self::Last7Days => (Some(now - 11 * 24 * HOUR), None),` | тест упал |
| m7 | `ui26_the_days_are_whole_days_in_the_zone_of_the_user` | `log/mod.rs`: `.and_then(\|until\| until.tomorrow().ok())` → `.map(\|until\| until)` | тест упал |
| m8 | `ui26_the_days_are_whole_days_in_the_zone_of_the_user` | `log/history.rs`: `\|\| self.until.is_some_and(\|until\| time >= until)` → `\|\| self.until.is_some_and(\|until\| time > until)` | тест упал |
| m9 | `git6_the_filters_by_branch_and_by_author` | `log/history.rs`: `.is_some_and(\|wanted\| wanted != author)` → `.is_some_and(\|wanted\| wanted.is_empty() && wanted != author)` | тест упал |
| m10 | `ui26_each_filter_takes_what_git_log_takes` | `log/history.rs`: `let mut changed = false;⏎` → `let mut changed = parents.len() == 1;⏎` | тест упал |
| m11 | `ui26_paths_across_a_rename_and_the_list_of_paths` | `log/history.rs`: `return Ok(own.is_some());` → `return Ok(true);` | тест упал |
| m12 | `ui26_the_text_is_in_the_subject_or_the_body` | `log/history.rs`: `flat: !filter.has_graph(),` → `flat: filter.author.is_some(),` | тест упал |
| m13 | `ui26_each_filter_takes_what_git_log_takes` | `log/mod.rs`: `self.author.is_none() && self.text.is_none() && self.date.is_none()` → `self.author.is_none() && self.date.is_none()` | выжила (см. ниже) |
| m14 | `git6_the_filters_by_branch_and_by_author` | `log/history.rs`: `self.seen.insert(name.to_owned());⏎` → `(удалено)` | тест упал |
| m15 | `ui26_show_commit_clears_every_filter` | `log/mod.rs`: `let text = (!self.query.trim().is_empty()).then(\|\| TextFilter {` → `let text = (!self.query.is_empty() \|\| self.regex).then(\|\| TextFilter {` | выжила (см. ниже) |
| m16 | `ui26_show_commit_clears_every_filter` | `log/mod.rs`: `inner.query.clear();⏎` → `(удалено)` | тест упал |
| m17 | `ui26_the_days_are_whole_days_in_the_zone_of_the_user` | `log/mod.rs`: `(Some(since), Some(until)) if since > until => Err(` → `(Some(since), Some(until)) if since > until && false => Err(` | тест упал |
| m18 | `ui26_the_days_are_whole_days_in_the_zone_of_the_user` | `log/commands.rs`: `"7d" => Some(DateFilter::Last7Days),` → `"7d" => Some(DateFilter::Last30Days),` | тест упал |
| m19 | `ui26_me_is_the_one_name_of_the_configuration` | `log/commands.rs`: `(Some(name), None) => Some(name.to_owned()),` → `(Some(name), _) => Some(name.to_owned()),` | тест упал |
| m20 | `ui26_paths_across_a_rename_and_the_list_of_paths` | `log/paths.rs`: `paths.insert(folder.to_owned(), true);⏎` → `(удалено)` | тест упал |
| m21 | `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons` | `log/commands.rs`: `RESET_DATE => {⏎ self.log.set_date(None);` → `RESET_DATE => {⏎ self.log.set_date(Some(DateFilter::Last24Hours));` | тест упал |
| m22 | `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons` | `log/commands.rs`: `CHOOSE_DATE => self.show_log_list(LOG_DATES),` → `CHOOSE_DATE => self.show_log_list(LOG_PATHS),` | тест упал |
| m23 | `ui26_the_days_are_whole_days_in_the_zone_of_the_user` | `log/commands.rs`: `Err(reason) => self.ask_dates(typed, Some(Message::new(reason))),` → `Err(_) => Ok(()),` | тест упал |
| m24 | `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons` | `keys.rs`: `&["cmd-f"],` → `&["cmd-g"],` | тест упал |
| v1 | `ui26_today_and_yesterday_are_words` | `views/log.rs`: `Some(today) if date == today => "log.date-today",` → `Some(today) if date == today && false => "log.date-today",` | тест упал |
| v2 | `ui26_today_and_yesterday_are_words` | `views/log.rs`: `Some(today) if today.yesterday().is_ok_and(\|yesterday\| yesterday == date) => {` → `Some(today) if today.tomorrow().is_ok_and(\|yesterday\| yesterday == date) => {` | тест упал |
| v3 | `ui26_the_labels_give_their_room_before_the_subject` | `views/log.rs`: `.flex_shrink(1000.)` → `.flex_shrink(1.)` | тест упал |
| v4 | `ui26_a_merge_is_muted` | `views/log.rs`: `true => theme.muted_foreground,⏎ false => theme.foreground,⏎ }⏎}` → `true => theme.foreground,⏎ false => theme.foreground,⏎ }⏎}` | тест упал |
| v5 | `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons` | `views/log.rs`: `folder: Some((String::new(), files.len())),` → `folder: Some((String::new(), 0)),` | тест упал |
| v6 | `ui26_the_folders_of_the_files_open_and_close_by_keys` | `views/log.rs`: `inside = Some(row.depth);⏎` → `inside = None;⏎` | тест упал |
| v7 | `ui26_the_folders_of_the_files_open_and_close_by_keys` | `views/log.rs`: `Some((path, _)) if !path.is_empty() && !self.collapsed.contains(&path) => {` → `Some((path, _)) if !self.collapsed.contains(&path) => {` | тест упал |
| v8 | `ui26_the_folders_of_the_files_open_and_close_by_keys` | `views/log.rs`: `.filter(\|path\| !path.is_empty())⏎ .collect();` → `.collect();` | тест упал |
| v9 | `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons` | `views/log.rs`: `.child(button(⏎ COLLAPSE_ALL,` → `.child(button(⏎ EXPAND_ALL,` | тест упал |
| v10 | `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons` | `views/log.rs`: `.when(value.is_some(), \|button\| {⏎ button.child(` → `.when(true, \|button\| {⏎ button.child(` | выжила (см. ниже) |
| v11 | `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons` | `views/log.rs`: `(filter.date.is_some(), DATE_CHOSEN),` → `(false, DATE_CHOSEN),` | тест упал |
| v12 | `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons` | `views/log.rs`: `Some(_) => format!("{FILES_KEY} {FILE_SELECTED}"),` → `Some(_) => FILES_KEY.to_owned(),` | тест упал |
| v13 | `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons` | `views/log.rs`: `field.select_all(window, cx);⏎` → `(удалено)` | тест упал |
| v14 | `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons` | `views/log.rs`: `"log.regex",⏎ TOGGLE_REGEX,` → `"log.regex",⏎ TOGGLE_MATCH_CASE,` | тест упал |
| v15 | `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons` | `log/source.rs`: `let path = location.workdir.join(path);` → `let path = std::path::PathBuf::from(path);` | тест упал |
| v16 | `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons` | `views/log.rs`: `if file.kind != ChangeKind::Deleted {` → `if file.kind == ChangeKind::Deleted {` | тест упал |
| v17 | `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons` | `views/log.rs`: `item(SHOW_DIFF, "log.menu.show-diff", true),⏎` → `(удалено)` | тест упал |
| v18 | `ar4_ui26_typing_does_not_wait_for_the_reading` | `views/log.rs`: `(false, false) => "log.searching",` → `(false, false) => "log.loading",` | тест упал |
| v19 | `ar4_ui26_typing_does_not_wait_for_the_reading` | `views/log.rs`: `self.problem = Some(Problem::WrongPattern(reason));` → `self.problem = Some(Problem::Failed(reason));` | тест упал |
| v20 | `ui26_show_commit_clears_every_filter` | `views/log.rs`: `.update(cx, \|field, cx\| field.set_value(query, window, cx));` → `.update(cx, \|_, _\| ());` | тест упал |
| v21 | `ar4_ui26_typing_does_not_wait_for_the_reading` | `views/log.rs`: `this.source.state().set_query(&query);` → `let _ = query;` | тест упал |
| v22 | `ar4_ui26_typing_does_not_wait_for_the_reading` | `views/log.rs`: `\|this, _: &MoveDown, window, cx\| {⏎ window.focus(&this.focus, cx);⏎` → `\|this, _: &MoveDown, window, cx\| {⏎` | тест упал |
| v23 | `ui26_the_bar_and_the_rows_for_a_reader_of_the_screen` | `views/log.rs`: `.with("labels", label_names.join(", "))` → `.with("labels", String::new())` | тест упал |
| v24 | `ui26_the_labels_give_their_room_before_the_subject` | `views/log.rs`: `.child(⏎ div()⏎ .id(SharedString::from(format!("log-subject:{row}")))⏎ .test_support()⏎…` → `.child(labels)⏎ .child(⏎ div()⏎ .id(SharedString::from(format!("log-subject:{row}")))⏎ …` | тест упал |
| r3 | `ui26_each_filter_takes_what_git_log_takes` | `log/history.rs`: `.case_insensitive(!filter.match_case)` → `.case_insensitive(false)` | тест упал |
| r3b | `ui26_the_text_is_in_the_subject_or_the_body` | `log/history.rs`: `.case_insensitive(!filter.match_case)` → `.case_insensitive(false)` | тест упал |
| r13 | `ui26_each_filter_takes_what_git_log_takes` | `log/mod.rs`: `self.author.is_none() && self.text.is_none() && self.date.is_none()` → `self.author.is_none() && self.date.is_none()` | тест упал |
| r15 | `ui26_the_field_reads_again_only_when_its_filter_changes` | `log/mod.rs`: `let text = (!self.query.trim().is_empty()).then(\|\| TextFilter {` → `let text = (!self.query.is_empty()).then(\|\| TextFilter {` | тест упал |
| r15b | `ui26_the_field_reads_again_only_when_its_filter_changes` | `log/mod.rs`: `if self.filter.text != text {⏎ self.filter.text = text;⏎ self.reload = generation;⏎ }` → `self.filter.text = text;⏎ self.reload = generation;` | тест упал |
| r10 | `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons` | `views/log.rs`: `.when(value.is_some(), \|button\| {⏎ button.child(` → `.when(true, \|button\| {⏎ button.child(` | тест упал |
| r25 | `ui26_each_filter_takes_what_git_log_takes` | `log/commands.rs`: `.set_query(&text(arguments, "text").unwrap_or_default());` → `.set_query("");` | тест упал |
| r26 | `ar4_ui26_what_is_found_comes_before_the_walk_ends` | `log/history.rs`: `if reader.flat⏎ && walked % FOUND_EVERY == 0` → `if reader.flat⏎ && walked % FOUND_EVERY == usize::MAX` | тест упал |

## Что не сделано и не проверено

- **Не делалось** по решению 51: меню коммита (кроме Copy Revision Number), вкладка итога обновления, «+», сортировка и настройки вида; несколько путей и авторов сразу; граф при отсеве; выбор пути деревом.
- **Настоящее окно** не открывалось: снимки — кадры отрисовщика при скрытом окне; щелчки, правая кнопка, ⌘F, ⌘D и ⌥⇧⌘C проверены тестами приложения (события GPUI), живой мышью и клавиатурой — нет.
- **Клавиши Windows и Linux** (Ctrl+F, Ctrl+D, Ctrl+Alt+Shift+C) — только проверкой раскладки, не нажатием.
- **Прокрутка и кадры на 100 тысячах с фильтром** в окне — не мерил (см. «Замер»).
- **Слова «Today/Yesterday» после полуночи**: пересчёт при смене дня есть (`LogView::date`), тестом не проверен — нужна подмена часов, которой у вида нет; мутация этого места не делалась.
- Тексты — только английские (`en.toml`), как у всего плагина.

## Прогоны `ci.sh`

`CARGO_INCREMENTAL=0 sh scripts/ci.sh` с тулчейном тестов из брифа, через `caffeinate -i`, отсоединённо, из копии с `--no-fail-fast` у `cargo nextest` (копия удалена); рядом работала станция «окно Commit и Shelf».

1. Первый — остановлен на шаге clippy: `walked % FOUND_EVERY == 0` (`manual_is_multiple_of`) — правка после последнего прогона clippy; исправлено (`c34e5317`).
2. Второй — шаг тестов: 3597 из 3616, 11 упали и 8 сняты по пределу времени. Моё — одно: `webcyclone-builtin-git tests::ui1_every_binding_of_the_plugin_runs_an_action_of_it` считает привязки плагина (было 42, стало 48 — три команды журнала на двух видах систем); исправлено (`564d0682`). Остальные 18 (`agent_changes::ar4_ag4…`, `tests_terminal::rel1_a_shell…`, `plugin-host lifecycle limits::*`, `grammar *`, `interface::ui4_no_menu…_1..3`, `port_gate`, `port_fallback`, `replay::examples::ag11…`, `refused::rel3…`, `faces::ag1_ag2…`, `agent::ag12_ag18…`, `examples::pl16…`) отдельно — 18 из 18; часть из них уже в `docs/backlog.md` как нестабильные под нагрузкой.
3. Третий — **3616 из 3616, все шаги** («ci.sh: all steps passed»; шаг `--benchmark` не запускается без флага).

## После слияния с частью Г (2026-12-21)

Продолжение от оркестратора: `main` (`01955941`) с частью Г «окно Commit и Shelf» (`0153`) влит коммитом `7fcc377f`.

1. **Споры слияния** — только числа и списки: `KEYS` плагина (21 и 24 → 27, затем 28 с Jump to Source), счётчик привязок `ui1_every_binding_of_the_plugin_runs_an_action_of_it` (48 и 55 → 61, затем 64), `policy::CLOSED` (81 и 78 → 84), `WITHOUT_SHORTCUT` (108 и 102 → 116, затем 115), `PRESSED_ELSEWHERE` (13 и 16 → 19, затем 20), `AVAILABLE_ELSEWHERE` (42 и 38 → 55) — строки обеих частей оставлены все, тексты счётчиков названы обе. Тесты части Г не тронуты.
2. **Клавиши пользователя сценария**: после слияния действий стало больше, чем клавиш, которые сценарий даёт пользователю (`ui1_ui4_every_action_has_a_title_of_its_own_and_may_have_a_shortcut`: «more keys are needed»); добавлен восьмой набор модификаторов `alt-shift` (F1–F35 с ними раскладки по умолчанию не заняты), как шестой и седьмой добавляли станции 6а и 6б.
3. **Место полосы фильтров — как на снимке владельца**: панель веток стоит слева на всю высоту окна, полоса фильтров — справа от неё, в одной строке с полем «Branch or tag»; под полосой — журнал и панель коммита. Ряд поля веток — той же высоты, что полоса (`BAR_HEIGHT`, 32 точки), с той же линией под ним (в `views/log/branches.rs` — только это). Свёрнутая панель веток — полоса начинается сразу за её столбцом кнопок. Тест `ui26_the_bar_of_the_filters_is_right_of_the_branches_in_a_row_with_their_field` (вид без приложения): панель веток левее полосы, верх и высота поля веток и полосы совпадают, панель веток ниже полосы, журнал под полосой и с её левого края; со свёрнутой панелью — полоса от правого края столбца кнопок. Снимки `log-filters-dark.png`, `log-filters-light.png`, `log-date-filter-dark.png` пересняты.
4. **Стык с частью Г по клавишам.** ⌘D / Ctrl+D: Show Diff файла коммита журнала (`tool-window == git.log && git-log-file`), Show Diff изменения окна Commit (`tool-window == git.commit-window && tool-window-tab == commit`), Show Diff отложенного во вкладке Shelf (`… tool-window-tab == shelf && git-shelf`) и Compare дерева веток (`git-branches`) — разные места; проверка раскладки (`keymap.conflicts() == []` в тесте сценария и тесты `keymap::*`) спора не видит. **Jump to Source**: часть Г взяла для изменений окна Commit F4 и ⌘↓ из кода дерева данных (`src/ui/Tree.tsx` сам ловит F4 и Meta+↓ для `onJumpToSource`). Файлы коммита журнала в данных — то же дерево с `onJumpToSource` (`CommitDetails.tsx`, `vcs.log.changes.jumpToSource`), поэтому Jump to Source журнала получил те же клавиши: F4 и ⌘↓ на macOS, F4 на Windows и Linux, условие — выбранный файл коммита в журнале; спора с окном Commit и с разницей (`view == git.diff && !tool-window`) нет. Вопрос 9 отчёта этим наполовину снят: остались Copy Path и Expand/Collapse All файлов коммита.
5. **Мутации после слияния**: l1 (полоса снова над панелью веток) — `ui26_the_bar_of_the_filters_is_right_of_the_branches_in_a_row_with_their_field` упал; l2 (ряд поля веток на 6 точек ниже полосы) — тот же тест упал; k1 (Jump to Source журнала на F6 вместо F4) — `ui26_the_actions_of_the_log_from_find_action_the_keys_and_the_buttons` упал. Тест приложения теперь нажимает F4 на файле коммита и ждёт файл в редакторе.
6. **Ребро к `regex`** (вопрос 8): оркестратор — не новая зависимость, оставлено; вопрос в отчёте остаётся с этой пометкой.
7. **`ci.sh` на слитой ветке** (`CARGO_INCREMENTAL=0`, тулчейн тестов из брифа, `caffeinate -i`, копия с `--no-fail-fast`, удалена; перед прогоном `cargo clean -p webcyclone-app` — 47 ГиБ; рядом работала станция удаления плагина npm):
   - первый — 3643 из 3644: `webcyclone-plugin-host::recording fallback::ag16_pl16_pl18_a_panic_a_loop_memory_and_the_stack_fall_back_and_a_soft_limit_does_not` (хост плагинов, не мой код); отдельно — прошёл;
   - второй — 3643 из 3644: `application commit_window::ui27_the_actions_of_the_shelf_from_find_action_the_keys_and_the_buttons` (часть Г: после Drop Shelved Changes… из Find Action нет вопроса); в первом прогоне он прошёл, отдельно `--stress-count 5` — 5 из 5; похоже на нестабильность под нагрузкой — стоит строки в `docs/backlog.md` у станции части Г;
   - третий — **3644 из 3644, все шаги** («ci.sh: all steps passed»).

## Вопросы владельцу

1. **Меню коммита** (решение 51: не делалось). Что из него просто и безопасно, и сколько работы:
   - Copy Revision Number — **сделано** командой `git.log-copy-revision` (кнопка Copy у хеша, ⌥⇧⌘C из данных);
   - New Branch… от коммита — просто: операция создания ветки уже принимает `from` (`git.create-branch`), нужны меню правой кнопки на строке журнала и команда; ~полдня;
   - New Tag… — просто: новая операция `git tag <имя> <коммит>` с полем ядра для имени; ~полдня–день;
   - Checkout Revision — переход в «HEAD без ветки»; безопасно для истории, но рабочее дерево меняется (сохранение документов перед, как у Checkout); ~полдня;
   - Cherry-Pick, Revert — меняют рабочее дерево и делают коммит, бывают конфликты (поток конфликтов `0059` уже есть); ~1–2 дня каждое;
   - Reset (soft/mixed/hard) — переписывает историю, hard теряет изменения; нужен диалог режимов и подтверждение; ~2 дня.
   Варианты: (а) сейчас меню строки с Copy Revision Number, New Branch…, New Tag…, Checkout Revision; Cherry-Pick и Revert — следующим шагом, Reset — последним; (б) только (а) без Checkout Revision; (в) ничего, пока не попросите. **Рекомендация: (а).**
2. **Вкладка итога обновления и «+» (новые вкладки журнала)** — новые виды. Рекомендация: не делать, пока нет просьбы; механизм вкладок (`0150`) позволяет добавить их позже.
3. **Сортировка и настройки вида журнала (значок глаза)**: столбцы, порядок, «показывать ли граф». Рекомендация: не делать сейчас; если нужно — сначала «скрыть/показать столбцы автора и даты».
4. **Paths: что считать «трогал»**. Сделано как `git log --full-history -- <path>`: слияние, которое принесло изменение одной из сторон, тоже в списке. Варианты: (а) как сейчас; (б) прятать такие слияния (как `--simplify-merges`); (в) как `git log -- <path>` по умолчанию (упрощение истории — часть веток пропадает). **Рекомендация: (а)** — с `git` легко сверить, ничего не прячется.
5. **Paths: переименования и несколько путей.** Переименование не прослеживается (у нового пути — с коммита переименования). У эталона можно выбрать несколько путей и деревом. Варианты: (а) как сейчас — один путь списком; (б) несколько путей; (в) «следовать за переименованием» для одного файла (`--follow`, без графа). Рекомендация: (а), (в) — отдельной командой «История файла», если понадобится.
6. **Дата — автора**, а не коммитера (`git log --since` берёт дату коммитера). Видно в строке дату автора — по ней и отбор. Рекомендация: оставить.
7. **Граф при фильтрах.** Любой фильтр, кроме ветки, даёт плоский список (как фильтр автора с этапа 3). У эталона граф остаётся со свёрнутыми рёбрами. Рекомендация: оставить плоский; граф с пропусками — отдельная работа.
8. **`regex` у плагина git** (оркестратор 2026-12-21: ребро к крейту, который уже в сборке, — не новая зависимость; оставлено). Плагин получил крейт `regex` (тот же, что у плагинов search и terminal, уже в сборке) и строку в `ALLOWED_TO_PLUGINS` — для кнопки `.*`. Варианты: (а) оставить; (б) убрать `.*`. **Рекомендация: (а).** Если правило «новая зависимость — слово владельца» относится и к новому ребру к уже собранному крейту — прошу подтвердить.
9. **Клавиши Copy Path, Expand/Collapse All в файлах коммита** (Jump to Source после слияния с частью Г получил F4/⌘↓ — см. «После слияния с частью Г», п. 4). В данных раскладки у этих действий журнала клавиш нет; у тех же действий окна Project есть (F4/⌘↓ — `project.open`, ⌘⇧C — `project.copyAbsolutePath`, ⌘=/⌘- — `project.expandAll`/`collapseAll`, ядро уже даёт ⌘=/⌘- всем своим деревьям). Варианты: (а) дать их и файлам коммита; (б) как сейчас, без клавиш. Рекомендация: (а) — так работают деревья эталона; станция дерева веток задала тот же вопрос про ⌘=/⌘-.
10. **Значок Show Diff.** В наборе значков контракта (`0143`) значка разницы нет — взят `replace` gpui-kit (как у станции дерева веток для Compare). Варианты: (а) так; (б) добавить в контракт имя значка `diff` (правка контракта). Рекомендация: (а) сейчас, (б) — с другими значками, которые просили станции (вопрос 4 отчёта разницы).
11. **Пауза набора.** Каждый знак в поле сразу начинает новое чтение (прежнее останавливается). На больших историях можно ждать паузу ~150 мс, чтобы не начинать чтение на каждый знак. По замеру (ниже) вызов чтения возвращается мгновенно, а остановленное чтение бросается между коммитами. Рекомендация: без паузы.

## Что нажать в окне

1. Открыть проект в репозитории git, окно Git (⌘9), вкладка Log.
2. ⌘F — фокус в «Text or hash»; набрать часть темы или тела письма — журнал сужается по ходу набора, справа «N commits found, searching…», потом «N commits». Набрать 4+ знака хеша — его коммит. Стрелка вниз — в журнал.
3. Нажать `.*` и набрать `^fix|^feat`; нажать `Cc` — с регистром.
4. User → «me (…)» сверху; Date → Last 7 Days, затем Select… → `2026-12-01..2026-12-15` (неверное — то же поле с причиной); Paths → папка. У выбранных — «×»; Find Action «Reset Date Filter of Git Log» есть только при выбранной дате.
5. Строки: метки за темой; сузить окно — метки уходят раньше темы; слияния — бледнее; сегодня и вчера — словами.
6. Панель коммита: корень и папки с числами, Collapse All / Expand All на полосе, Left/Right на папке; ⌘D на файле — разница; F4 или ⌘↓ на файле — он в редакторе; правая кнопка — Show Diff, Jump to Source, Copy Path; Copy у хеша или ⌥⇧⌘C.
