# Проба шага 1 этапа 4: языки

Справочный одноразовый код станции «Проба языков» (PL-8, PL-11). Отчёт: `docs/plans/stage-4/report-step-1-languages.md`.
Каталоги `target` и собранные `.wasm` не коммитятся.

## grammar — грамматика tree-sitter в WASM

```sh
cd prototype/stage4/languages/grammar
./build-grammars.sh                       # clang из wasi-sdk 34 → target/grammars/*.wasm
PATH="$PWD/tools/bin:$PATH" cargo build --release   # tools/bin/cmake — заглушка для wasmtime-c-api-impl 36
./target/release/webcyclone-stage4-grammar-probe target/grammars 11
cargo build --release --no-default-features          # тот же код без загрузчика WASM-грамматик (размер, число крейтов)
```

Что печатает: загрузка грамматики (`WasmStore` tree-sitter 0.26.13, внутри wasmtime 36), разбор файла в 10 000 строк
нативной грамматикой и WASM, память, подсветка gpui-kit через `LanguageRegistry::register_parser_factory`,
вариант A′ (весь tree-sitter с грамматикой и запросом в одном модуле под wasmtime 51, `src/guest.rs`,
`guest/highlight.c`), прерывание грамматики, сканер которой не возвращается (`javascript-hang.wasm`).

## lsp-described — встроенный клиент LSP по описанию сервера

```sh
cd prototype/stage4/languages/lsp-described
python3 -I fetch-json-server.py <каталог>   # vscode-json-languageserver 1.3.4 и 21 зависимость, sha512 из json-server.lock
JSON_SERVER=<каталог> cargo test --release -- --nocapture
diff -ru ../../../../crates/builtin/lsp/src src   # объём обобщения клиента
```

`src/` — копия `crates/builtin/lsp/src` с правками под `Description` (программа, аргументы, языки, настройки,
`initializationOptions`), диагностикой, которую сервер присылает сам, и сниппетами как простым текстом.
`LSP_TRACE=1` печатает сообщения клиента и сервера (только в пробе).
