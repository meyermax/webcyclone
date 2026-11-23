# Независимая проверка шага 3 (LSP)

Дата: 2026-11-24. Панель `verify` в nodeterm: три рецензента (корректность, надёжность, тесты) и судья. Рецензенты не писали проверяемый код и не меняли файлы. Ниже вердикт судьи дословно; номера строк относятся к ветке `s0-lsp` на коммите `ccc0cdc`.

## Verdict: 4 defects and 5 test gaps survive; none of the three lenses came back empty

The suite is green as the report says (89 passed, 3 ignored — all three reviewers reran it). Two of the surviving defects contradict conclusions in `docs/plans/stage-0/report-lsp.md`, which matters more than the code for a stage 0 prototype.

Ranked by what shipping it would cost:

### 1. Queue overflow through a request deadlocks the main thread (AR-4, REL-1)
- **Found by:** correctness and reliability, independently, both by running it.
- **Where:** `client.rs:454` holds the mutex while the closure calls `enqueue` (`:460`); on overflow `enqueue` calls `fail` (`:431`), which locks the same mutex (`:385`).
- **Effect:** `client.request` is called on the main thread (`providers.rs:67`, `:110`), so the window freezes for good.
- **Evidence:** correctness got `request() call number Some(125) never returned` plus a `sample` stack ending in `Mutex::lock`; reliability got the same with `/bin/sleep 600` as the server.
- **Reach:** needs a hung server, 20 000 queued messages, and a request as the message that crosses the limit. Nobody reproduced it in the real window.
- **Report:** line 204 names this overflow as the only way a hung server gets killed, and line 7 says a hang never delays the app.
- **Why tests miss it:** `client_tests.rs:524` overflows with `notify` only.

### 2. A hung or stopped server outlives the app after Cmd+Q
- **Found by:** all three lenses.
- **Where:** `service.rs:94-102` awaits `client.shutdown()`, which waits up to 2 s for the reply and 2 s more before killing (`client.rs:88`, `:310-332`). GPUI gives quit handlers 200 ms (`gpui-pre-0.3.14/src/app.rs:80`).
- **Evidence:** correctness ran the real window: a fake hung server and the real `tsc --lsp` under `SIGSTOP` were both left with launchd as parent. Reliability got the same from an emulated quit; a healthy `tsc` exited in 3.2 ms.
- **Report:** line 111 ("после Cmd+Q, SIGTERM и SIGKILL процесс сервера не остаётся") holds only for a responding server. The comment at `client.rs:643` is wrong: `kill_on_drop` does not run on process exit.
- **No test guards it:** the tests reviewer removed both the quit-handler shutdown and `kill_on_drop`, and all 89 tests plus the two real-`tsc` tests still passed.
- **Not run:** the SIGTERM and SIGKILL cases with a hung server; the leak there is inferred from the code.

### 3. A lone `\r` shifts every later position against the server
- **Found by:** correctness and tests, both against real `tsc` 7.0.2.
- **Where:** `position.rs:29-35` and `:51-60` take line numbers from the rope, which splits on `\n` only; `tsc` also treats a lone `\r` as a line break.
- **Evidence:** for the same text the client says `0:27` and `tsc` says `1:4`; in the tests reviewer's probe, go to definition returned the wrong symbol.
- **Effect:** in a file with a lone CR, incremental `didChange` silently corrupts the server's copy. LF, CRLF and the other separators match.
- **Why tests miss it:** the reference model and the mock (`mock_server.rs:352-375`) make the same `\n`-only assumption.

### 4. The AR-4 typing test accepts a 300 ms stall per keystroke
- **Found by:** tests.
- **Where:** `ui_tests.rs:708-711` asserts only `slowest_frozen < 500 ms`; the live-server baseline is printed, not compared.
- **Evidence:** a 300 ms `thread::sleep` in `on_edits` left the suite green, printing `slowest keystroke 320 ms`.
- **Cost:** not a bug today, but the automated backing for the report's headline AR-4 claim would not catch a regression.

### 5. The definition request position is untested where units differ
- **Found by:** tests.
- **Where:** `ui_tests.rs:506-507` asserts column 7 on an ASCII prefix, identical in bytes, characters and UTF-16.
- **Evidence:** sending character columns from `providers.rs:113` left all 89 tests and both `tsc_` tests green. Only the manual Cmd+B check covers it.

### 6. `shutdown()` during `Starting` sometimes ends in `Failed { restartable: true }`
- **Found by:** correctness.
- **Where:** a race between `on_exit` (`client.rs:588-589`) and the handshake error path (`client.rs:735`).
- **Evidence:** 7 of 150 rounds ended `[Stopping, Failed]`.
- **Cost:** none today, because `shutdown` is only called on quit; it becomes a spurious restart once anything else calls it.

### 7. Stderr without newlines is buffered without limit
- **Found by:** reliability.
- **Where:** `client.rs:821`, `read_until(b'\n')` has no cap; the 200-line limit counts lines only.
- **Evidence:** a server writing 400 MB without a newline took the client from 2 MB to 348 MB RSS in a second. It needs a misbehaving server.

### 8. Smaller test gaps (tests lens)
- **Test cleanup guard leaks:** `KillOnDrop` (`ui_tests.rs:231-237`) only queues a kill. After a failed test, two stopped mock servers were left orphaned; the correctness reviewer saw the same two pids.
- **No non-ASCII incremental edit reaches the real server:** `tsc_tests.rs:157-175` claims a range "after lines with Cyrillic and emoji", but the edit is at `(10, 0)`.
- **"Delivered in order" is weaker than it reads:** `client_tests.rs:509-517` compares only the final text and last version. This one is traced from code, not run.

### 9. Two small items from reading the code, not run
- `client.rs:825-832` shows 199 stderr lines, not the "первые 200" of report line 214.
- `client.rs:773-778`: a failed stdin write ends the writer task without calling `fail`, so a live process would stay `Running` and every request would wait the full 5 s.

## Dropped
- **Non-`file://` URI in `show_document_hook` (`providers.rs:132`):** the correctness reviewer showed it is unreachable with `tsc` 7.0.2.
- **Same file opening twice (`workspace.rs:144-172`):** the reliability reviewer did not confirm that a double click fires the handler twice, and the race predates this step (`41ec218`).
- **Line-count mismatch in the report's size table (about 3 320 vs 3 336):** no consequence.

## What held up across lenses
- No `block_on` and no synchronous I/O outside background tasks in non-test code.
- UTF-16 conversion for Cyrillic, emoji, ZWJ and surrogate pairs.
- The report's per-module test counts and the real-`tsc` answers.

## Side effects
- The checkout is clean and no reviewer processes are left running.
- The correctness reviewer launched the app window three times, while the other two avoided it because the bench station was measuring on this machine. A bench run from that period may be disturbed.
