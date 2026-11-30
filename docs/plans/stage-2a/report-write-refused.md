# Отчёт: отказ в записи (дополнение к этапу 2а)

Дата: 2026-11-30. Станция «Отказ в записи», ветка `s2a-refused`. Решение — `docs/decisions/0047`. Требования: ED-5, REL-1, REL-3, QA-4, AR-4. Основание — `docs/decisions/0046`.

## Итог

Когда система отказывает в записи, приложение теперь говорит правду, не теряет текст молча и объясняет, что делать:

- у документа, который не записался, — красная полоса во вкладке с тем, что сказала система, и кнопками «Try Again» и «Copy Text» (весь текст в буфер обмена); перед именем на вкладке — «!»; автосохранение пробует снова через 10, 20, 40 с, потом раз в минуту; полоса уходит, когда запись прошла;
- одна карточка на причину, а не на попытку; совет следует из кода ошибки: «make room on the disk» — только при нехватке места;
- если система отказывает **процессу** (EPERM/EACCES там, где права разрешают, или «не разрешено» в документе проекта и в своём файле подряд), каждое окно показывает одно сообщение «WebCyclone cannot write files» со словами из задания; оно снимается, когда запись снова проходит;
- выход и Close Project при отказе не выходят и не закрывают: вопрос называет документы и причину, говорит, как сохранить текст, а кнопки называют потерю: «Go Back», «Quit and Lose the Changes» / «Close and Lose the Changes», «Try Again»;
- набор открытых проектов, недавние, доверие и настройки говорят о неудаче по причине; набор пробует снова всё реже (до раза в минуту) — раньше при отказе он делал 1800 попыток в час и в покое;
- ничего в обход: ни другого процесса, ни записи на месте вместо переименования.

`sh scripts/ci.sh` проходит (см. «Проверки»). Тесты — `crates/core/src/writes.rs`, `crates/editor/tests/documents/refused.rs`, `crates/app/tests/application/refused.rs`, `crates/app/tests/restore/refused.rs`, по одному в `settings_window.rs`; каждый проверен возвратом кода.

## Как подставляется отказ в тестах

`webcyclone_core::writes::refuse(<каталог>, <код>)` (только с признаком `testing` или в тестах ядра): создание и переименование файла в этом каталоге и ниже завершается ошибкой системы с этим кодом (1 — EPERM «Operation not permitted», 13 — EACCES, 28 — ENOSPC), права на диске не трогаются. Через это место идут все записи приложения (`writes::create`, `create_new`, `open`, `rename`). Каталог без права записи — настоящий `chmod 555`. `Refusal::calls()` считает созданные и переименованные файлы — на нём числа ниже.

## Таблица «до» (8ac4ff7 + только подстановка отказа, EPERM)

| Путь | Что видит пользователь | Текст | Повтор |
| --- | --- | --- | --- |
| Автосохранение при потере фокуса | Карточка «document a.ts: the file cannot be written: Operation not permitted (os error 1). To fix it: check the permissions of the file and of its directory, and the space on the disk», исчезает сама; полосы нет; на вкладке только `*` | В редакторе, на диске старый | Нет: за 2 мин одна попытка |
| Автосохранение при уходе с вкладки | То же | То же | Нет |
| Cmd+S | Та же карточка (такая же заменяет прежнюю) | То же | Только по новому Cmd+S |
| Save All | То же | То же | То же |
| Закрытие вкладки | Вопрос «Save the changes of a.ts?», «They are not saved: … Operation not permitted …», кнопки Save / Do Not Save / Cancel; вкладка остаётся | Не теряется, пока не нажать Do Not Save | «Save» пробует снова |
| Выход, «Save All» | Вопрос «a.ts (the file cannot be written: …)», Save All / Do Not Save / Cancel; Save All пробует, снова вопрос, приложение не выходит | «Do Not Save» выходит и теряет — потеря не названа | «Save All» |
| Close Project | То же с «Save the changes before closing the project?» | То же | То же |
| Переименование сервером (`apply`, неоткрытый файл) | Вызов кончается `documents.unwritable`, совет про права и место; на диске ничего не меняется (всё или ничего) | Не затрагивается | Нет |
| Набор проектов | Карточка «…session.toml: the projects that are open cannot be remembered: Operation not permitted (os error 1); WebCyclone tries again every two seconds. To fix it: make room on the disk or let WebCyclone write to the directory…» — один раз; остаётся и после того, как запись прошла | — | Каждые 2 с, **и в покое**: 30 отказов в минуту |
| Недавние проекты | Ничего; палитра Recent Projects показала бы «The list of recent projects cannot be **read** (…)» | — | Нет |
| Доверие | Карточка «…trusted-projects.lock: the project cannot be remembered as trusted: Operation not permitted (os error 1). To fix it: free the disk or give the user the permission to write there; the project is trusted until the application quits.» Проект доверен до выхода | — | Нет |
| Настройка из окна настроек | Значение возвращается (14 вместо 18), строка: «Operation not permitted (os error 1)» без совета | — | Нет |

Выход по воле системы (Dock, конец сеанса) — без вопроса и без ожидания документов (`0030`): текст, который автосохранение не смогло записать, теряется. Так и осталось (GPUI не даёт отказаться); сообщение окна поэтому говорит скопировать текст сразу.

## Таблица «после»

| Путь | Что видит пользователь | Тест |
| --- | --- | --- |
| Автосохранение (фокус, уход с вкладки) | Полоса «Not saved: <причина>. The changes are only in this window; Copy Text puts the whole text on the clipboard.» с Try Again и Copy Text; «!» перед именем вкладки; при отказе процессу — сообщение окна, без карточки документа; попытки через 10, 20, 40, 60, 60 с; запись прошла — полоса ушла, документ сохранён, сообщение окна снято | `ed5_rel1_a_refused_autosave_is_shown_in_its_tab_and_tried_again_until_it_is_written`, `rel1_the_window_says_once_that_the_system_refuses_the_process_until_a_write_works` |
| Одна карточка на причину | Два документа при полном диске — одна карточка «…To fix it: make room on the disk, then save again.»; попытки после неё — ни одной; причина снова говорится, когда ни у одного документа её не осталось | `ed5_rel1_a_failure_is_told_once_for_each_reason_not_for_each_try`, `ed5_a_reason_is_told_again_once_no_document_has_it` |
| Cmd+S, Save All, Try Again | Полоса; Try Again пишет, когда можно | `ed5_save_and_save_all_that_are_refused_show_the_bar_and_try_again_writes` |
| Copy Text | Весь текст в буфере, файлов не создано; кнопка «Text Copied» до следующей правки | `ed5_copy_text_puts_the_whole_text_on_the_clipboard` |
| Текст снова как на диске | Полоса уходит, попыток нет | `ed5_the_bar_goes_when_the_text_is_the_one_on_the_disk_again` |
| Закрытие вкладки | «The changes of a.ts cannot be written», причина, «…Closing the tab now loses them.», Go Back / Close and Lose the Changes / Try Again; автосохранение вкладок не закрывает | `ed5_rel1_a_tab_whose_text_is_not_written_is_never_closed_without_naming_the_loss` |
| Выход | «Some changes cannot be written», список с причиной, «…Quitting now loses them.», Go Back / Quit and Lose the Changes / Try Again; Try Again не выходит | `ed5_rel1_quitting_with_a_document_that_cannot_be_written_names_the_loss` |
| Close Project | «Some changes of the project cannot be written», «…Closing the project now loses them.», Close and Lose the Changes | `ui8_rel1_closing_a_project_with_a_document_that_cannot_be_written_names_the_loss` |
| Переименование сервером | Ничего не меняется; совет ошибки по причине | `pl7_rel1_a_rename_that_cannot_be_written_changes_nothing` |
| Отказ процессу по двум местам подряд | Каталог документа и каталог данных без права записи (`chmod`): сообщение окна; без второго места — только карточка с советом про права | `rel1_not_permitted_in_a_document_and_a_file_of_the_user_in_a_row_is_a_refusal_of_the_process`, `rel1_rel3_not_permitted_for_a_document_and_the_set_is_said_by_the_window_only` |
| Набор проектов | При отказе процессу — только сообщение окна; при прочих причинах — одна карточка с советом по причине; попытки всё реже, до раза в минуту, и в покое; запись прошла — набор записан, сообщение снято | `rel3_rel1_a_refused_set_is_tried_less_often_said_by_the_window_and_written_when_it_can_be`, `rel3_what_to_do_about_a_set_that_is_not_written_follows_from_why`, `kept::rel3_a_set_that_cannot_be_written_is_said_once_and_written_again` (ожидание поправлено под паузу) |
| Недавние проекты | Карточка «…cannot be remembered among the recent ones: <причина>; the list of this run has them. To fix it: …» один раз на причину | `ui8_rel1_recent_projects_that_cannot_be_written_are_said_once_for_each_reason`, `ui8_recent_projects_in_a_directory_that_cannot_be_written_say_it_is_the_permissions` |
| Доверие | Карточка с советом по причине и «until then the project is trusted only until the application quits»; в файле доверия ничего нет | `sec2_rel1_a_trust_that_cannot_be_written_says_so_and_lasts_this_run_only` |
| Настройка | Значение прежнее и в действии, и в строке; строка «Not written, the value stays as it was: …. To fix it: …» | `ui6_rel1_a_value_that_cannot_be_written_stays_as_it_was_and_its_row_says_why` |
| Ядро | Причина по коду ошибки и `access(2)`; правило отказа процессу; «один раз на причину» | `writes::tests::rel1_*` (6 тестов) |

## Сколько создаётся и переименовывается файлов (пункт 6)

Измерено тестом на исполнителе GPUI со сдвигаемыми часами (`restore`, пробы в начале работы), `Refusal::calls`:

| Что | В покое | Каретка движется (набор) |
| --- | --- | --- |
| Набор `session.toml.<pid>.<n>.partial` → `session.toml`, диск в порядке | 0 за минуту | 30 записей в минуту = **1800 созданий и 1800 переименований в час** |
| Набор при отказе, до | **30 отказанных созданий в минуту = 1800 в час, и в покое** | столько же |
| Набор при отказе, после | ~1 в минуту (попытки на взглядах 0, 2, 5, 10, 19, 36, 67, 98… по 2 с) ≈ 60 в час | столько же |
| Документ `.<имя>.webcyclone-<pid>-<n>.tmp` → `<имя>` | 0 | по событию: уход фокуса окна, уход с вкладки, закрытие вкладки, Cmd+S — одно создание и одно переименование на изменённый документ; сам набор текста ничего не пишет |
| Документ при отказе, после | — | попытки через 10, 20, 40 с, потом раз в минуту: не больше 60 в час на документ (до — ни одной) |

Наш порядок записи похож на то, за что такие программы наказывают: файл с другим именем и расширением (`.partial`, `.tmp`) переименовывается на место настоящего. Набор при наборе текста делает это до 1800 раз в час. Что уменьшено: попытки при отказе (1800 → ~60 в час, и в покое). Что предлагаю (вопрос 2 ниже): каретку и прокрутку писать в набор не чаще раза в минуту — 1800 → ~60 в час. Способ записи документа не менялся (вопрос 1).

## Проверки

| Что | Команда | Результат |
| --- | --- | --- |
| Всё | `sh scripts/ci.sh` | Все шаги прошли с первого прогона на итоговом дереве: 1546 тестов, 7 пропущено (`#[ignore]`: масштабные и тесты настоящего окна для `--benchmark`); средняя нагрузка машины 6–8. Среди них приёмочный тест этапа `acceptance_2a::ui8_rel3_nav3_acceptance_two_projects_in_one_window_quit_and_start_again` и 53 теста `restore` |
| Новые тесты падают без своего кода | `/usr/bin/python3 <scratchpad>/mutate.py`: 26 возвратов кода (правило `access`, правило двух мест, «один раз на причину», причина в ошибке, совет документа, повтор, карточка на попытку, полоса, Copy Text, снятие полосы, вопросы закрытия, выхода и Close Project, сообщение окна и его снятие, совет доверия, недавние, строка настройки, паузы набора, карточка набора при отказе, совет набора, запись «сказано» после undo, карточка поверх сообщения окна, причина замка недавних); после каждого файл восстановлен из копии и `touch` | 26 из 26: названный тест падает с понятным сообщением (например «assertion `left == right` failed: said once, left: 2, right: 1», «after the first pause», «two places in a row, left: None») |
| Настоящее окно, обе темы | `sh scripts/window-pictures.sh refused` (пример `window_pictures` запускает приложение как `webcyclone`: `gpui_application` + `launch_any`, свой каталог конфигурации; новые шаги `read-only`, `writable`, `hide-application`, `show-application`): `chmod 555 src` → правка → уход с вкладки → полоса и карточка; `chmod 555` каталога конфигурации → потеря фокуса (Cmd+H) → сообщение окна; `app.quit` → вопрос | Снимки `evidence/write-refused-bar-*.png`, `write-refused-window-*.png`, `write-refused-quit-*.png`. Первый прогон нашёл две вещи: карточка закрывала кнопки полосы (кнопки перенесены влево) и карточка набора ложилась поверх сообщения окна (при отказе процессу карточек больше нет); в тёмной теме текст полосы был плохо виден (взят цвет фона окна) |
| Бинарник продукта | `WEBCYCLONE_CONFIG_DIR=<scratchpad>/real/config target/debug/webcyclone <проект>` с `chmod 555` каталога конфигурации, снимок окна по PID, завершение по PID | Нашёл ошибку: замок списка недавних создаётся мимо ядра, и причина была «Other» («check the disk»). Исправлено (`unwritten::why` в фоне), тест `ui8_recent_projects_in_a_directory_that_cannot_be_written_say_it_is_the_permissions`. Снимки `evidence/write-real-binary-before-fix-dark.png`, `write-real-binary-light.png` |

Ввода в бинарник продукта нет (разрешения «Универсальный доступ» у терминала нет), поэтому правка, автосохранение и выход проверены примером `window_pictures`, который запускает тот же код.

## Что не получилось или не проверено

- **Настоящий отказ агента защиты не воспроизведён** (журналы агента — только администратору, обходить нельзя): отказ процессу проверен подстановкой EPERM и двумя каталогами без права записи. Что `access(2)` при отказе агента отвечает «можно» — **не проверено** на машине владельца; если агент перехватывает и `access`, сработает второе правило (два места подряд).
- Два каталога без права записи (`chmod`) тоже дают «отказ процессу» — текст сообщения тогда неточен (вопрос 3).
- Выход по воле системы (Dock, выключение) в настоящем окне не проверялся; по коду — как в `0030`, текст, не записанный автосохранением, теряется.
- Метка «!» на вкладке проверена только снимками.
- Кнопки полосы недоступны с клавиатуры (как у полосы конфликта) — строка в `docs/backlog.md`.
- Windows и Linux: не запускалось. На Linux `access(2)` тот же (`rustix`); на Windows проверки прав нет, и «не разрешено» считается правами (`NotPermitted`), отказ процессу там — только по правилу двух мест.

## Вопросы владельцу

1. **Способ записи документа.** Сейчас: временный файл `.<имя>.webcyclone-<pid>-<n>.tmp` рядом, `fsync`, переименование на место файла (`0024`) — тот рисунок, который могут считать подозрительным. Оставить так (целостность при сбое), или писать на месте (усечение и запись: при сбое — половина файла)? Я ничего не менял.
2. **Частота записи набора.** Писать каретку и прокрутку не чаще раза в минуту (1800 → ~60 созданий и переименований в час при наборе), открытие и закрытие проектов и вкладок — как сейчас? После сбоя каретка может оказаться на минуту старше. Строка в `docs/backlog.md`.
3. **Правило «два места подряд».** Оно ловит отказ, который `access(2)` не видит, но и два каталога без права записи называет отказом процессу. Оставить?
4. Паузы попыток (документ 10 с → 1 мин, набор 2 с → 1 мин) — устраивают?

## Слияние с `main`

`git merge main` — «Already up to date»: `main` (8ac4ff7) не двигался с начала работы, конфликтов нет. Станция «Кнопка проекта» работает параллельно; из её файлов здесь тронуты только `crates/app/src/recent.rs` (сообщение об ошибке записи и причина ошибки, найденная в фоне, — одна ветка `match` и замыкание фоновой задачи) и строка вызова `follow_write_refusal` в `crates/app/src/application.rs` (не в её списке). `crates/ui/src/main_window*`, `welcome.rs`, `recent_palette.rs` не тронуты: сообщение окна подключено в `application.rs` и в `messages::show_messages`.
