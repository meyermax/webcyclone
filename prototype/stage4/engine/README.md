# Проба движка (этап 4, шаг 1)

Справочный одноразовый код. Отчёт с числами и выводами — `docs/plans/stage-4/report-step-1-engine.md`.

| Каталог | Что это |
| --- | --- |
| `wit/probe.wit` | Урезанный мир пробы: четыре вида типов контракта 0.3.0, миры `engine-sync` и `engine-async` (Д1), `plugin-sync` и `plugin-async` (Д2) |
| `guest/` | Д1: модуль-движок на Rust (`rquickjs` 0.15.0 + `wit-bindgen` 0.63.0), цель `wasm32-wasip2` |
| `host/` | Хост на `wasmtime` 51.0.0: все замеры Д1, Д2, Д3, мост типов (`--features contract`) |
| `minimal/` | Самый маленький хост: цена wasmtime (размер, время сборки, первое использование) |
| `d2/` | Д2: сборщик компонента плагина на `componentize-qjs` 0.6.1 |
| `d3/provider/` | Д3: общий модуль-поставщик на `javy-plugin-api` 7.1.0 (`wasm32-wasip1`) |
| `d3/build/` | Д3: Wizer для поставщика и `javy-codegen` 4.0.1 для модуля плагина |
| `plugins/sample/` | Плагин-образец на JavaScript из двух файлов (Д1; Д2 — тот же текст с другой шапкой) |
| `plugins/d3/` | Тот же образец для Javy: один файл и свой протокол |

## Как повторить

Нужны цель `wasm32-wasip2` и `wasm32-wasip1` закреплённого Rust 1.100.0 и `wasi-sdk` 34 (`WASI_SDK`, по умолчанию — путь на машине владельца). Всё, что собирается, кладётся в `build/` и `target/` (не в git).

```sh
cd prototype/stage4/engine
sh scripts/build-engine.sh                      # build/engine-sync.wasm, build/engine-async.wasm и их SHA-256
(cd host && cargo build --release)
export PROBE_SCRATCH=/tmp/engine-probe           # кэш wasmtime и сборки Д2/Д3 — вне репозитория
B=host/target/release/webcyclone-stage4-engine-host
$B d1-compile; $B d1-activate 100; $B d1-memory; $B d1-call; $B d1-isolation
$B d1-limits; $B d1-stack; $B d1-epoch; $B d1-fuel; $B d1-drop
$B d1-bytecode; $B d1-reload; $B d1-errors; $B d1-big; $B d1-async

# Д2
(cd d2 && cargo build --release)
$B d2; $B d2-async; $B d2-full

# Д3
(cd d3/provider && WASI_SDK=... cargo build --release --target wasm32-wasip1)
(cd d3/build && cargo build --release)
cp d3/provider/target/wasm32-wasip1/release/webcyclone_stage4_engine_d3_provider.wasm build/d3-provider-raw.wasm
d3/build/target/release/webcyclone-stage4-engine-d3-build init build/d3-provider-raw.wasm build/d3-provider.wasm
$B d3

# Мост типов и весь мир контракта на стороне хоста
(cd host && cargo build --release --features contract) && $B contract

# Весь мир контракта на стороне гостя
(cd guest && WASI_SDK=... cargo check --release --target wasm32-wasip2 --features full-world)

# Цена wasmtime
(cd minimal && cargo build --release) && minimal/target/release/webcyclone-stage4-engine-minimal build/engine-sync.wasm plugins/sample /tmp/engine-cache

# cargo deny по каждому пакету
ROOT=$(git rev-parse --show-toplevel)
for p in guest host minimal d2 d3/provider d3/build; do (cd $p && cargo deny --manifest-path Cargo.toml --config $ROOT/deny.toml check); done
```

`cargo deny` для `d2` не проходит: лицензия CDLA-Permissive-2.0 у `webpki-roots` (сборочная зависимость `componentize-qjs` через `ureq`); исключение не добавлено (Д2 не рекомендован, раздел 5 отчёта).
