# Проба «TypeScript» (этап 4, шаг 1)

Справочный одноразовый код. Отчёт и выводы: `docs/plans/stage-4/report-step-1-typescript.md`.

| Каталог | Что |
| --- | --- |
| `probe/` | T1 (`oxc` 0.161.0) и для сравнения `swc_ts_fast_strip` 61.0.0; своё снятие типов пробелами на разборщике oxc (`blank.rs`); разрешение `import` плагина из нескольких файлов (`graph.rs`); QuickJS на машине (`rquickjs` 0.15.0) — проверить полученный JavaScript, места ошибок и заморозку в байткод; наблюдатель файлов (`notify` 8.2.2) |
| `wasm/guest/` | T3: тот же код oxc, собранный под `wasm32-wasip1` (`--no-default-features` — только разборщик и стирание) |
| `wasm/host/` | T3: исполняет модуль под wasmtime 51.0.0, новый экземпляр на каждое преобразование |
| `size/` | Прирост release-бинарника и время чистой сборки по каждому преобразователю |
| `jco-types/` | Объявления TypeScript, которые делает `js-component-bindgen` 2.20.2 (jco) из `crates/plugin_api/wit` |
| `sdk/` | Образец отображения WIT → TypeScript (`webcyclone.d.ts`), `tsconfig.json` папки плагина, три плагина-примера |
| `samples/` | Образцы: конструкции TypeScript (`features/`), ошибки (`errors/`), плагин из нескольких файлов (`plugin-multi/`) |
| `scripts/` | Воспроизведение чисел |

## Как воспроизвести

```sh
S=<пустой каталог вне репозитория>
sh scripts/get-tsc.sh "$S"        # TypeScript 7.0.2 с registry.npmjs.org, проверка sha512
sh scripts/numbers.sh "$S"        # все замеры и проверки, кроме размеров
sh scripts/size.sh "$S"           # чистые сборки: размер бинарника и время сборки
(cd jco-types && cargo run --release -- ../../../../crates/plugin_api/wit "$S/jco-guest" guest)
```

Отдельные команды пробы: `probe/target/release/webcyclone-stage4-typescript-probe` без аргументов печатает их список.
