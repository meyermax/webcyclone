# Этап 6, шаг 10: исправления по независимым проверкам А и Б

Дата: 2026-12-14. Ветка `s6-fixes` от `main` (`8f9f6807`). Требования: AG-13, AG-14, AG-15, AG-16, AG-5, SEC-1, AG-1, AG-7, AG-12. Решения — `docs/decisions/0135-stage-6-review-fixes.md`. Находки — `docs/plans/stage-6/review-a.md` (Н1–Н6, замечание, вопрос 4) и `docs/plans/stage-6/review-b.md` (Н1–Н19). Машина: macOS, Rust 1.100.0, тулчейн тестов `rust-1.100.0-aarch64-apple-darwin`; рядом работала станция «Приёмка», средняя загрузка 6–65.

Часть 1 — проверка А (продукт). Часть 2 — проверка Б (документация) и метод события окна плагина.

## Часть 1. Проверка А

### 1. Правки общих файлов

| Файл | Правка |
| --- | --- |
| `crates/core/src/error.rs` | Новый код `port.recording-of-other-code` (`ALL` — 257) |
| `crates/core/src/rust_build.rs`, `rust_build/sandbox.rs`, `rust_build/watchdog.rs` | Замок копии, `Built::sources`, `sources_fingerprint` и `read_within` в ядре; профиль: `/dev/fd`, часовой пояс; контрольный запуск — дескриптор; `Stop::stopped` |
| `crates/plugin_host/Cargo.toml`, `Cargo.lock` | `rand_core = "0.10.1"` (без возможностей по умолчанию) — уже в дереве через `wasmtime-wasi`; +1 строка в `Cargo.lock` (ребро хоста) |
| `crates/plugin_host/src/recording/clock.rs`, `replay/player.rs` | `SeedStream`; часы воспроизведения идут после записанных чтений |
| `crates/plugin_host/src/lifecycle/{port,replays,project,lazy}.rs` | `FELL_BACKS`, `recordings_of_other_code`, `ModuleTested::{not_of_the_snapshot, passed}`, отпечаток — правило ядра; удалён неиспользуемый `sources_unreadable` |
| `crates/app/src/control/plugins/{gate,check}.rs`, `crates/app/src/{port,plugin}.rs`, `crates/app/locales/en.toml` | Отказ ворот по записям другого кода, `failed_before`, уведомление `app.port-turned-on-failed-before` |
| `crates/control_api/src/{codes.rs,methods/plugins.rs}`, `methods.stamp` | Текст нового кода; поле `failed_before`, текст `plugins.port-activate`; штамп дополнен на 0.10.0 (версия поднималась на время `update-plugin-api.sh` и возвращена, как на шаге 6) |
| `crates/config_repository/src/rules.rs` | `port-fell-backs/` в комментарии и в тесте правила |
| `docs/agent/{port,errors,methods}.md`, `plugin-sdk/README.md` | Что проверяют ворота; страницы — скриптом |
| Тесты | Сняты три `#[ignore]` ядра и три хоста; утверждения Н1 и Н2 переписаны на `ModuleTested::passed` и `not_of_the_snapshot`; новые тесты — раздел 2; `fallback.rs` копирует и `port-fell-backs/` |

### 2. Находка → что сделано → тест → мутация

Мутации — копия файла, правка, прогон теста своего слоя на настоящем тулчейне, возврат из копии с новым временем (сценарий `mutate.py` в scratchpad станции, журнал `logs/mutations.log`); «красный» — тест упал.

| Находка | Что сделано | Тест | Мутация → итог |
| --- | --- | --- | --- |
| А-Н1, часы | `Player::reading`: после записанных чтений — последнее показание плюс прошедшее время | хост `port_review_a::ag14_review_a_a_module_that_passes_the_gate_does_in_its_work_what_its_typescript_does` (без `ignore`): двойник теперь расходится в воспроизведении, ворота отказывают | A8: прошедшее время × 0 (часы стоят) → красный, «every recording replayed against the module without a difference, and in its work it gives what its TypeScript never gives» |
| А-Н1, случайные байты | `SeedStream`: зерно, затем блоки SHA-256 | хост `recording::clock::tests::ag14_ag11_the_random_bytes_of_a_replay_begin_with_the_seed_and_do_not_repeat` (первые байты и числа — как у `Deterministic`; нет цикла 16/32/64; блоки не повторяются; одно зерно — один поток) | A9: байт после зерна — снова зерно по кругу → красный |
| А-Н1, прежние записи | — | хост `port_review_a::ag14_ag11_the_recording_of_the_repository_replays_as_before`: запись репозитория `port_gate/every-handler.json` на замороженном TypeScript, трижды, все 72 вызова, без расхождений; тест приложения `port_gate::ag14_ag1_ag4_sec1_…` включает `acme.todo` с этой записью | — |
| А-Н2 | `test_module`: сначала все записи на замороженном TypeScript; не прошедшие — `not_of_the_snapshot`, модуль не воспроизводится; ворота — отказ `port.recording-of-other-code` | хост `port_review_a::ag14_ag15_review_a_the_gate_takes_only_recordings_its_frozen_typescript_passes` (без `ignore`, + имя записи и «модуль не воспроизводился»); приложение `port_gate::ag14_ag1_ag4_sec1_…`: запись `other-code.json`, изменённая рукой, — отказ с её именем через сокет | A10: проверка снимка выключена → красный; A13: ворота отвечают `port.replay-differs` → тест приложения красный |
| А-Н3 | Профиль: `(deny … (subpath "/dev/fd"))`; контрольный запуск: `cat /dev/fd/0` с «чужим» файлом на входе должен получить отказ | ядро `review_a::sec1_review_a_a_build_reads_no_descriptor_the_application_holds` (без `ignore`); новый `review_a::sec1_the_control_run_refuses_a_sandbox_that_lets_a_descriptor_be_read` (песочница системы с профилем без этой строки — `port.no-sandbox` «…descriptor…») | A1: строка профиля убрана → красный; A2: проверка контрольного запуска убрана → красный |
| А-Н4 | Замок копии на всю сборку; `Built::sources` — отпечаток копии под замком; ворота записывают его | ядро `review_a::sec1_ag14_review_a_a_build_gives_the_module_of_its_own_sources` (без `ignore`, + отпечаток первой сборки = её исходники); новый `review_a::sec1_ag14_a_build_gives_the_fingerprint_of_the_sources_it_copied` (сборка ждёт замок, исходники меняются — она собирает и называет новые) | A4: замок убран → красный; A5 (отпечаток с папки сразу после копии) выжила на первой версии теста, правившей исходники во время компиляции: оба варианта снимают отпечаток в один миг. Тест переписан на правку во время ожидания замка; A5b (отпечаток до замка, как делали ворота) → красный («the sources when it was asked for are not what it built») |
| Замечание: огромный `.rs` | `read_within`: размер до чтения, читается не больше размера и байта — в копии и в отпечатке | ядро `review_a::sec1_the_sources_are_measured_before_they_are_read` (разреженный файл 128 МиБ без прав на чтение: отказ говорит о размере, значит файл не открывался) | A6: проверка размера до чтения убрана → красный («Permission denied» вместо размера) |
| А-Н5 | Профиль: `/private/etc/localtime`, `/private/var/db/timezone` | ядро `review_a::sec1_review_a_the_time_zone_of_the_person_does_not_reach_a_build` (без `ignore`) | A3: строки убраны → красный |
| А-Н6 | `port-fell-backs/<id>.toml` | хост `port_review_a::ag16_review_a_the_gate_of_another_plugin_does_not_take_the_memory_of_a_fall_back_away` (без `ignore`) | A7: память снова `port-gates/<id>.fell-back.toml` → красный |
| Вопрос 4 | `failed_before` в ответе; уведомление `app.port-turned-on-failed-before` | приложение `port_fallback::ag16_ag15_acme_todo_falls_back_in_its_work_and_a_person_turns_it_on_again`: тот же модуль включает агент — `failed_before.code` = `plugin.trap` с текстом паники, падает снова; включает человек — уведомление «…failed in its work before…»; исправленный — обычное | A11: `failed_before` всегда пусто → красный (`left: Null, right: "plugin.trap"`); A12: человеку обычное уведомление → красный («turned on again by the person, told why» не дождался) |

### 3. Числа

<!-- part 1 numbers -->
