# Этап 3, шаг 1: псевдотерминал без `unsafe`

Дата: 2026-11-30. Ветка `s3-probe-pty`. Машина: Mac16,8 (M4 Pro), macOS 26.2, Rust 1.100.0; загрузка во время замеров 3,5–6 (соседние станции). Требования: RUN-1, REL-1, SEC-2, QA-3. Окон не открывал: только байты и процессы.

Код: `prototype/stage3/pty` (свой `Cargo.toml` и `Cargo.lock`, `#![forbid(unsafe_code)]` в библиотеке и в примере). Два кандидата за одним типажом `Terminal`: `src/native.rs` — `pty-process` + `rustix` (это и есть набросок модуля ядра), `src/portable.rs` — `portable-pty` + `rustix`. Проверки — `examples/probe.rs`, полный прогон — `scripts/run-all.sh`, выход приложения и `kill -9` — `scripts/abandon.sh`. Сырой вывод: `docs/plans/stage-3/evidence/step-1-pty-runs.txt`.

## Итог

**Вариант Б делается без `unsafe` в нашем коде целиком.** Остаток `unsafe` у нас — 0 строк. Беру `pty-process` 0.5.4, а не `portable-pty`. Единственный небезопасный шаг (`setsid` и `TIOCSCTTY` между `fork` и `exec`) делает `pre_exec` внутри крейта; всё остальное — безопасные вызовы `rustix`, который уже есть в продукте. Каталог чужого процесса на macOS даёт `sysinfo`. На macOS прошли все проверки образца: оболочка входа, свой сеанс, Ctrl+C, размер, окружение, код выхода, падение, закрытие вкладки, выход приложения и `kill -9`. `portable-pty` проходит их тоже, но у него три подтверждённых дефекта (ниже), и он приводит 7 новых пакетов против одного.

## 1. Вопросы задания

| Вопрос | Ответ | Чем проверено |
| --- | --- | --- |
| 1. `portable-pty` | 0.9.0, MIT, выпуск 2025-02-11 (до него — 0.8.1, 2023-03-13). 25 пакетов на четырёх целях `deny.toml` (macOS — 18); новых для `Cargo.lock` корня и для пробы терминала — 7: `portable-pty`, `nix` 0.28.0, `cfg_aliases` 0.1.1, `serial2` 0.2.39 (BSD-2-Clause OR Apache-2.0), `shell-words` 1.1.1, на Windows `shared_library` 0.1.9 и `winreg` 0.10.1. Linux — тот же `unix.rs`. Windows — ConPTY: `CreatePseudoConsole` из `kernel32.dll`, а если рядом лежит `conpty.dll`, то из неё | `cargo tree -p … --target <цель>` по четырём целям, сравнение с обоими `Cargo.lock`; даты — API crates.io; исходники `src/unix.rs`, `src/win/psuedocon.rs` |
| 1. `pty-process` | 0.5.4, MIT, 2026-10-19 (0.5.3 — 2025-07-12). Зависит только от `rustix`: 8 пакетов, новый — 1, сам крейт. Только Unix (`rustix::pty`: macOS, Linux, BSD), Windows нет. `Command` — обёртка `std::process::Command`: `arg0`, `env_remove`, `env_clear`, `current_dir`; `pre_exec` с `setsid` + `ioctl_tiocsctty` (оба async-signal-safe), больше ничего | Исходники `src/sys.rs`, `src/blocking/command.rs`; `cargo tree` |
| 1. `rustix` 1.1.6 | Уже в продукте (признаки `fs`, `std`); признаки `pty`, `termios`, `process`, `event`, `pipe` новых пакетов не приводят. Безопасно: `openpt`/`grantpt`/`unlockpt`/`ptsname`, `setsid`, `ioctl_tiocsctty`, `tcgetpgrp`, `tcsetwinsize`, `tcgetattr`, `kill_process_group`, `test_kill_process`, `poll`, `pipe`. Нет одного: выполнить `setsid` в ребёнке между `fork` и `exec` — `CommandExt::pre_exec` небезопасен, `CommandExt::setsid` нестабилен (`#![feature(process_setsid)]` на stable 1.100 — ошибка E0554). Это и закрывает `pty-process` | Исходники `rustix-1.1.6/src`; компиляция в scratchpad |
| 1. Прочие | `rustix-openpty` 0.2.0 (2025-03-06, уже приходит с `alacritty_terminal`) — безопасная пара master/slave, тот же пробел с `pre_exec`. `nix` 0.32.0: `forkpty` — `unsafe fn`. Для каталога: `sysinfo` 0.40.4 (MIT, 2026-11-16) и `libproc` 0.15.0 (MIT, 2026-11-04) — пункт 4; `darwin-libproc` 0.2.0 (2020, «experimental», `memchr ~2.3`) не брал | Исходники `nix-0.32.0/src/pty.rs:351`; API crates.io |
| 1. `cargo deny` | Граф пробы со всеми признаками: `advisories ok, bans ok, licenses ok, sources ok`. Предупреждений — 7, все «лицензия не встретилась»; исключений не добавлял | `cargo deny --manifest-path Cargo.toml --config ../../../deny.toml check` из `prototype/stage3/pty` |
| 2. Оболочка входа | Оба: `argv0=-zsh`, `[[ -o login ]]` — да. `pty-process`: любой `arg0`. `portable-pty`: дефис только у «программы по умолчанию» — это `$SHELL` из окружения построителя, аргументов к ней не добавить (`arg` паникует). У другой программы argv[0] — имя, как его передали | `probe checks native|portable`: PASS |
| 2. Сеанс и управляющий терминал | `ps`: pid = pgid, `Ss`, `/dev/ttys027`; `tcgetpgrp` мастера = оболочка. `sleep 30` — своя группа на переднем плане, Ctrl+C снимает её, оболочка снова на переднем плане через 2,1–2,5 мс | Там же |
| 2. Каталог, окружение | Добавленная переменная видна, убранная (`PROBE_REMOVED`, `TERM_PROGRAM`) — нет. Несуществующий каталог: `pty-process` — ошибка `No such file or directory`; **`portable-pty` молча запускает в домашнем каталоге** | Там же: у `portable` одна проверка FAIL |
| 2. Размер | `stty size` = `30 100` при старте, `40 120` после `resize(120, 40)` | Там же |
| 2. Ввод и вывод без блокировки | `write()` кладёт в очередь: ≤ 7,4 мкс; 1 МиБ в `sleep 30`, который не читает, — самый долгий вызов 10–115 мкс по прогонам. Во время `yes` вызовы главного потока (`foreground` + `resize` + `write`) — самый долгий 74–132 мкс. Чтение — своя нить. На macOS блокирующий `read` кончается сам: выход лидера сеанса закрывает терминал для всех (по наблюдению; `nohup`-задание при этом живёт). На Linux ядро так не делает для псевдотерминала (по памяти) — там нить ждёт в `poll` вместе с концом канала; запись в канал будит её за 2,5 мс без сигналов. У `portable-pty` дескриптор только «сырой», без `AsFd`, поэтому безопасного `poll` нет | `probe stuck`, `probe speed … yes`, `probe wake native` |
| 2. Конец, код, падение | `exit 3` → 3, `sh -c 'exit 7'` → 7, конец вывода виден; `kill -SEGV $$` → `signal: 11`, проба жива | `probe checks` |
| 3. Закрытие вкладки | SIGHUP группе оболочки и группе переднего плана (`tcgetpgrp`), через 500 мс SIGKILL тем же группам, нить чтения дочитывает и выбрасывает остаток. Оба кандидата: оболочка, `sleep 300 &` и задание переднего плана исчезли за 5–7 мс; нитей нет через 5–7 мс; в `ps` остался только `nohup sleep` (PPID 1), как в образце. Если оболочка игнорирует HUP (`trap '' HUP`): оболочка и задание переднего плана исчезают от SIGKILL через 503–562 мс, нитей нет через ≤ 562 мс. Фоновое задание выживает: от оболочки оно унаследовало игнорирование HUP и сидит в своей группе | `probe close native|portable`, `… trap`; `ps -o pid,ppid,pgid,stat,command` в выводе |
| 3. Выход приложения, `kill -9` | Оба кандидата: через 300 мс нет ни оболочки, ни заданий (0 из 4 в `ps`) | `sh scripts/abandon.sh` |
| 3. Что делает крейт сам | `pty-process`: ничего, только закрывает дескрипторы; ребёнок — обычный `std::process::Child`. `portable-pty`: `ChildKiller::kill` шлёт SIGHUP **одному** процессу, держит вызывающий поток до 200 мс, потом шлёт SIGKILL; `Drop` писателя пишет в терминал `\n` и VEOF. Сигналы группам — наши: `rustix::process::kill_process_group` (безопасный). Номер группы — номер оболочки (`Child::id`, после `setsid` она лидер); группа переднего плана — `rustix::termios::tcgetpgrp(&pty)` или `MasterPty::process_group_leader()` | Исходники; `src/native.rs::wait_for_end` |
| 3. Дефекты как у `alacritty_terminal::tty` | Ожидания `wait()` в `Drop`, `exit` процесса, обработчиков сигналов на весь процесс и `/usr/bin/login` нет ни у одного. **Новые у `portable-pty`**: (а) `Drop` писателя **выполняет набранную, но не введённую команду**: 3 из 3; при закрытии с сигналами гонка не поймана (0 из 10), а с писателем, который живёт до конца оболочки, — 0 из 10. (б) `pre_exec` закрывает все дескрипторы, включая канал, по которому `std` сообщает ошибку `exec`. Поэтому отказ `exec` превращается в «запуск удался», а ребёнок умирает от SIGABRT с текстом `fatal runtime error: assertion failed: output.write(&bytes).is_ok()` в терминале; у `pty-process` — ошибка `Bad CPU type in executable (os error 86)`. Ещё `close_random_fds` вызывает `read_dir` с выделением памяти между `fork` и `exec` (по исходникам). (в) несуществующий каталог → домашний. (г) Windows: `conpty.dll` ищется по относительному имени (по исходникам, не проверено). У `pty-process`: флаг `CLOEXEC` ставится отдельным `fcntl` после `openpt` — процесс, запущенный другим потоком в эти микросекунды, унаследует мастер (по исходникам); диспозиции сигналов в ребёнке не сбрасываются (`std` сбрасывает маску и SIGPIPE; `SIG_IGN` нет ни в GPUI, ни в `crates/` — `grep`) | `probe halfline portable drop|close|close-after`, `probe halfline native close`, `probe badexec native|portable` |
| 4. Группа переднего плана | `rustix::termios::tcgetpgrp(&Pty)` — безопасно (`Pty: AsFd`); у `portable-pty` — метод `process_group_leader()` | `probe checks` |
| 4. Каталог чужого процесса | macOS: `sysinfo` (`refresh_processes_specifics` по одному pid, `with_cwd`) — после `cd sub/dir` оболочка в `…/project/sub/dir`, подоболочка `(cd .. && sleep 2)` — `…/project/sub`; 50 вызовов: p50 24–33 мкс, максимум 33–75 мкс. `libproc`: `pidcwd` на macOS возвращает ошибку «not implemented»; обобщённый `pidinfo::<T: PIDInfo>` со своей обёрткой над `libc::proc_vnodepathinfo` работает (3,3–3,9 мкс). Но он обнуляет любой `T` (безопасно только для простых структур C), а `build.rs` на macOS вызывает `bindgen` и нужен libclang. Linux: `std::fs::read_link("/proc/<pid>/cwd")`, без крейта (не проверено). Небезопасных строк у нас — 0 | `probe checks` (сборка `--features libproc`) |
| 5. Первый вывод оболочки | `pty-process` — 15,6–47 мс, `portable-pty` — 16,8–55 мс (три серии по 10, разброс от загрузки); ответ на первую команду — 22–53 и 24–62 мс. Образец — 24–31 мс | `probe speed native|portable first` |
| 5. `cat` 100 МБ | Только байты, без разбора: `pty-process` с `poll` — 0,77–0,92 с (110–131 МиБ/с); он же с блокирующим `read` — 0,56–0,63 с (161–181 МиБ/с), первый холодный прогон — 0,81 с; `portable-pty` (блокирующий) — 0,61–0,79 с. Образец — 0,67 с вместе с разбором в окне. `poll` на macOS стоит ≈0,25 с на 100 МБ (чтение отдаёт ≤ 1 КиБ; склейка чтений в часть 64 КиБ не помогла: 0,88–0,92 с) | `probe speed … cat`, `PROBE_READ=blocking probe speed native cat` |
| 5. `yes` 3 с | 109–120 МиБ/с у обоих (сырые байты); образец — 86–88 МиБ/с разобранных | `probe speed … yes` |

### Что нужно ядру → чем без `unsafe` → чем проверено

| Нужно | Чем | Проверено |
| --- | --- | --- |
| Открыть псевдотерминал, размер при старте | `pty_process::blocking::open`, `Pty::resize` | `stty size` = `30 100` |
| Свой сеанс, управляющий терминал | `pty_process::blocking::Command::spawn(pts)` (`pre_exec` крейта) | `ps`: `Ss`, tty; Ctrl+C |
| `argv0`, аргументы, каталог, добавить и убрать переменные | `Command::arg0`, `args`, `current_dir`, `env_remove`, `envs` | `-zsh`, `login-yes`, переменные |
| UTF-8 в строке ядра | `rustix::termios::tcgetattr`/`tcsetattr`, `IUTF8` | Вызывается; действие (Backspace по кириллице) не проверено |
| Чтение, запись, ошибки | Нити: блокирующий `read`/`write` по `&Pty` (macOS); `ioctl_fionbio` + `rustix::event::poll` + `rustix::pipe::pipe` (Linux) | `stuck`, `wake`, `speed` |
| `resize` | `Pty::resize` (`TIOCSWINSZ`) | `40 120` |
| Группа переднего плана | `rustix::termios::tcgetpgrp` | Ctrl+C, подоболочка |
| Её каталог | macOS — `sysinfo`; Linux — `/proc/<pid>/cwd` | `…/sub`, `…/sub/dir`; Linux не проверено |
| Закрытие: SIGHUP → 500 мс → SIGKILL группам | `rustix::process::kill_process_group`; жив ли процесс — `test_kill_process` | `close`, `close trap` |
| Конец и код | `std::process::Child::try_wait` в нити ожидания | `exit 3`, SIGSEGV |
| Оболочка пользователя | `$SHELL`; запасной путь из базы пользователей (`getpwuid`) в нашем графе безопасно не сделать: в `rustix` его нет | — (см. риски) |

### Набросок модуля ядра

`crates/core/src/processes/terminal.rs`, около 200 строк нового кода и около 150 строк тестов (проверки этой пробы, перенесённые в `#[test]`). Остальное использует то, что уже есть в `processes/child.rs`.

- `start_terminal(plan, columns, lines) -> io::Result<(Pty, std::process::Child)>`: `open`, `resize`, `IUTF8`, `Command` с `arg0`, `env_remove`, `envs` — около 40 строк (`native.rs::spawn`).
- Нить `process-pty-read`: на macOS — блокирующий `read` в `Shared::outputs[0]` (вывод один, `standard`), части ≤ 64 КиБ, как сейчас. На Linux (`cfg`) — `poll` с концом канала, около 40 строк (`read_output`, `ready`).
- Запись: существующий `Child::write_input` пишет в `&Pty` (`impl Write for &Pty`), нового кода нет.
- Завершение: в `Child::wait_for_end` вместо `process.kill()` — `kill_process_group(HUP)` группе оболочки и группе `tcgetpgrp`, после `GRACE` (500 мс; при выходе приложения — `QUIT_SILENCE`) — `kill_process_group(KILL)` тем же группам. Группу оболочки — только пока она не дождана. Правило `SILENCE` (12 с зависания `kill` в первые миллисекунды) остаётся. Около 30 строк.
- `resize(number, columns, lines)` и `foreground(number) -> Option<(u32, PathBuf)>`: около 30 строк; подготовка окружения терминала (отчёт терминала, раздел 2) — около 30.
- Попутно для git (`0050`, «убивать группу»): обычным процессам `CommandExt::process_group(0)` — он стабилен и безопасен (проверено компиляцией под `#![forbid(unsafe_code)]`) — и тот же `kill_process_group`.

**Linux** — без переделки: `pty-process`, `rustix`, `/proc/<pid>/cwd`; отличается только способ будить нить чтения (`poll`, уже написан). Не собирал: цели Linux в наборе инструментов нет. **Windows** не переносится: у `pty-process` ConPTY нет; там нужен либо `portable-pty::win` (`winapi`, `unsafe` внутри крейта), либо свой код с `windows-sys`, а значит `unsafe` у нас. Группы процессов там — объекты заданий (Job objects).

## 2. Что нужно от контракта 0.3.0

То же, что в отчёте терминала (раздел 2), с уточнениями:

- `argv0: option<string>` — любой; `pty-process` его умеет. С `portable-pty` поле пришлось бы сузить до флага «оболочка входа».
- Ошибки старта (нет каталога, `exec` отказан, нет программы) — `api-error` из `start`, а не процесс, который тут же умирает.
- Убрать переменные окружения — список имён в `process-command` (`0050` его уже просит). Оба крейта умеют.
- `foreground` отдаёт номер группы и каталог; вызов дешёвый: каталог — 24–75 мкс, `tcgetpgrp` — один системный вызов.

## 3. Правки форка

Не нужны: GPUI и gpui-kit проба не трогает.

## 4. Новые зависимости

| Пакет | Версия | Лицензия | Приводит новых | Зачем |
| --- | --- | --- | --- | --- |
| `pty-process` | 0.5.4 | MIT | 1 (сам) | Псевдотерминал и сеанс ребёнка (Unix) |
| `rustix` (признаки `pty`, `termios`, `process`, `event`, `pipe`) | 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | 0 | Всё вокруг |
| `sysinfo` (`default-features = false`, `system`) | 0.40.4 | MIT | 2 (`sysinfo`, `objc2-io-kit` 0.3.2) | Каталог процесса на macOS |
| не беру: `portable-pty` | 0.9.0 | MIT | 7 | — |
| не беру: `libproc` | 0.15.0 | MIT | 6 (`bindgen`, `clang-sys`, `cexpr`, `nom`, `minimal-lexical`, `libproc`) + libclang при сборке | — |

`sysinfo` 0.31.4 уже записан в `Cargo.lock` корня как зависимость `zed-scap` из дерева GPUI, но не собирается (`cargo tree -i sysinfo` пуст). Для ядра 0.40.4 стала бы второй версией в файле.

## 5. Риски и что не проверено

- **Не проверено**: Linux (нет цели в наборе инструментов) и Windows. На Linux не проверено и то, что нить чтения `portable-pty` повисла бы на `nohup`-задании (по памяти о ядре Linux).
- **Не проверено**: Backspace по кириллице с `IUTF8`; оболочки кроме zsh; старт с личными файлами zsh владельца (`ZDOTDIR` — временный каталог, как в пробе терминала).
- **Оболочка пользователя без `$SHELL`.** Запасной путь через базу пользователей требует `getpwuid`: безопасно — `nix::unistd::User` (+2 пакета) или `dscl` (процесс). Есть ли `SHELL` у приложения, запущенного из Dock, — не проверено.
- **`poll` против блокирующего чтения на macOS**: с `poll` сырое чтение 110–131 МиБ/с — ниже 150 МиБ/с, на которых разбирал `cat` образец. Поэтому на macOS — блокирующее чтение. Оно кончается от отзыва терминала при выходе лидера сеанса; это наблюдение на macOS 26.2, документации не искал.
- **Гонка `CLOEXEC`** у `pty-process` (по исходникам): процесс, запущенный другим потоком между `openpt` и `fcntl`, унаследует мастер, и вкладка не «повесит трубку», пока он жив. Окно — микросекунды; не воспроизводил.
- **Задания с игнорируемым HUP в своей группе** (`trap '' HUP`, затем `cmd &`) переживают закрытие вкладки, как `nohup`. Убить весь сеанс можно перебором процессов по номеру сеанса (`sysinfo`), не делал: другие терминалы так не делают (по памяти).
- Числа сняты под загрузкой 3,5–6; первый вывод оболочки гуляет 16–55 мс от серии к серии. Агенты защиты на замерах заметно не мешали: закрытие с сигналами укладывалось в 5–7 мс, старт оболочки — в те же десятки миллисекунд, что у образца.

## 6. Вопросы владельцу

1. **Псевдотерминал в ядре без `unsafe`** (закрывает вопрос 7 из `0050`): берём `pty-process` 0.5.4 (MIT, +1 пакет; `unsafe` только в его `pre_exec`) вместо своего модуля с `#[allow(unsafe_code)]`? Рекомендую да. `portable-pty` — нет: 7 пакетов, `Drop` писателя выполняет набранную строку, ошибки `exec` теряются.
2. **Каталог процесса на macOS** (RUN-3, заголовок вкладки): `sysinfo` 0.40.4 (MIT, +2 пакета), `libproc` (+6 пакетов, `bindgen` и libclang при сборке) или 10 строк `unsafe` с `proc_pidinfo`? Рекомендую `sysinfo`.
3. **Windows**: решение о ConPTY откладываем до сборки под Windows (`portable-pty::win` или свой код с `unsafe`)? Рекомендую отложить; API `processes` от этого не зависит.

## Как воспроизвести

Из `prototype/stage3/pty`, `PROBE_ROOT` — временный каталог (в нём проект, пустой `ZDOTDIR`, файл 100 МБ):

```sh
cargo build --release --examples --features libproc
PROBE_ROOT=<каталог> sh scripts/run-all.sh          # всё, включая scripts/abandon.sh
PROBE_ROOT=<каталог> ./target/release/examples/probe checks native   # и portable; close [trap]; halfline; badexec; stuck; wake; speed first|cat|yes
cargo deny --manifest-path Cargo.toml --config ../../../deny.toml check
```

`sh scripts/ci.sh` из корня не запускал: так велит задание (рабочее пространство не тронуто, CI прогонит оркестратор). Код рабочего пространства, WIT, `third_party`, корневые `Cargo.toml` и `Cargo.lock` не менялись. `cargo clippy --release --examples --features libproc` по пробе — без предупреждений.
