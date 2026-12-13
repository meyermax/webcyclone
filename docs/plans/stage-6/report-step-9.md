# Этап 6, шаг 9: документация переноса для агента

Дата: 2026-12-14. Ветка `s6-docs`, начата на `main` (`0aca6328`, шаг 3 влит). Требования: AG-7, AG-8, AG-12…AG-17, AG-18. Запись решения — `docs/decisions/0132-port-docs.md`.

GATE_STATE

## 1. Правки общих файлов

| Файл | Правка | Почему |
| --- | --- | --- |
| `crates/plugin_api/bindgen/tests/bindings/sdk_pages.rs` (новый), `main.rs`, `sdk.rs` | Генератор страниц `rust-sdk.md` и `rust-api.md` и тест свежести `ar2_ag7_the_pages_of_the_rust_sdk_match_the_wit_files` (его запускает `update-plugin-api.sh`); `sdk::Handler` и `sdk::handlers` видны соседнему модулю | `0132`, разделы 1, 2 |
| `crates/control_api/src/pages.rs` | `port_parts`, `with_parts` — части `port.md` из задачи; название области `port` на странице ошибок | `0132`, разделы 1, 5 |
| `crates/control_api/src/port_task.rs` | Правило об ошибках плагина: `ApiError { … }` своей, когда TypeScript даёт и `expected` | Раздел 5 записи; найдено, когда писал страницу |
| `crates/control_api/tests/agent_docs.rs` | Тесты частей `port.md` | — |
| `crates/control_api/claude/SKILL.md` | Раздел «A port to Rust», описание скилла | Пункт 4 задания |
| `crates/app/tests/application/recipes.rs` | Шаг `<!-- person: allow the compiler of Rust -->`, пропуск со `SKIPPED` без тулчейна, строка рецепта | Пункт 3 задания |
| `docs/agent/README.md` | Строка «Ported to Rust» в описании плагина, ссылки на страницы и рецепт 11 | — |
| `docs/agent/errors.md` | Перегенерирована (название области `port`) | — |
| `README.md`, `plugin-sdk/README.md` | Абзац для людей о версии в Rust | Пункт 5 задания |

Не менялись: контракт, ядро, хост, приложение (кроме тестов), методы и их формы (`methods.stamp` тот же), версия API, `Cargo.toml`, `Cargo.lock`, `scripts/*`. Файлы станции шага 6 не трогал.

## 2. Что сделано

1. **`docs/agent/port.md`** — порядок переноса (записать сценарии → `plugins.port` → читать снимок → писать `rust/src/` → проверка → состояния → разморозка и повтор), правила (часть из `port_task::RULES`), что сравнивает воспроизведение (по `plugins.test`: порядок входов, вызовы служб по порядку, ответ, несравнимое, остановки, время), таблица частых расхождений и что с ними делать (из переноса `acme.todo` руками), таблица состояний `port.state`, коды — именами со ссылкой на `errors.md`. Шаги после записи исходников — часть из `port_task::AFTER`: сейчас там `plugins.port-check`, строка включения появится, когда его метод выйдет из `NOT_YET`.
2. **`docs/agent/rust-sdk.md`** — генератором из `crates/plugin_sdk/src/lib.rs` (тексты крейта, открытые элементы с сигнатурами) и обработчиков из WIT (таблица: метод TypeScript, метод строителя, обработчик на Rust, что без него).
3. **`docs/agent/rust-api.md`** — генератором из привязок SDK: 26 интерфейсов, каждая открытая стороннему плагину функция с сигнатурой, как её принимает компилятор, и первым предложением текста; типы — объявлениями Rust; ссылки на страницы точек.
4. **Рецепт `recipes/port-to-rust.md`** — плагин `acme.letters` (длина слова в единицах UTF-16 — правило переноса на деле), запись сценария, `plugins.port`, исходник с ошибкой, `port.toolchain-missing`, согласие человека, сообщение `E0308` с местом и подсказкой `.to_string()`, исправление, `passed`. Исполняется в `recipes::ag7_ag12_recipe_port_to_rust` на настоящем тулчейне; без него — `SKIPPED`.
5. **Скилл сессии** — раздел о переносе: первое сообщение после Port to Rust — задача; где страницы; как проверять.
6. **Для людей** — абзацы в `README.md` и `plugin-sdk/README.md`.
7. **Тексты по дороге** — раздел 5 записи `0132`.

## 3. Требование или пункт задания → чем проверено

| Пункт | Тест | Что держит |
| --- | --- | --- |
| 1. Страница переноса; правила из одного источника; коды — ссылкой | `control_api agent_docs::ag7_ag12_the_page_of_the_port_matches_the_task`, `…ag7_the_parts_of_a_page_are_replaced_between_their_markers` | Части `port.md` равны тому, что дают `RULES`, `AFTER` (только отвечающие методы) и коды; часть без данных или данные без части — ошибка |
| 1. Страницы не называют ждущих методов | прежний `control_api port::ag1_ag7_no_face_and_no_text_names_a_method_that_waits` (читает все страницы `docs/agent`) | `plugins.port-activate`, `plugins.port-info` не названы нигде |
| 2. Справочник SDK — генератором, не руками | `bindgen ar2_ag7_the_pages_of_the_rust_sdk_match_the_wit_files`; `sdk_pages::tests::ag7_the_texts_of_the_sdk_name_nothing_of_the_sources` | Обе страницы — вывод генератора; в `rust-api.md` нет `_rt::`, `super::`, `unsafe`, `#[allow`; скобки с требованиями и решениями убраны |
| Ссылки, заголовки, имена, ничего невидимого | прежние `agent_docs::ag7_every_link…`, `…every_page_is_listed…`, `…name_nothing_the_reader_cannot_see`, `…docs_get_gives_every_file_within_its_limit` | Новые страницы проходят их без исключений |
| 3. Рецепт в CI на настоящем тулчейне, явный пропуск | `application recipes::ag7_ag12_recipe_port_to_rust`, `recipes::ag7_ag8_a_page_is_read_into_steps` (новый шаг разбора), `recipes::ag7_ag8_every_page_of_recipes_runs` | Каждый ответ страницы — настоящий; без переменной — `SKIPPED the recipe port-to-rust` |
| 4. Скилл | прежний `claude_session::tests::ag18_ag7_the_skill_names_only_methods_pages_and_codes_that_exist` | Каждая страница и метод, названные скиллом, есть |
| Проверка глазами агента | Раздел 6 | — |

## 4. Мутации

Сценарий `mutate2.py` (scratchpad станции): одна правка по уникальному якорю, один тест, файл из копии с новым временем.

| № | Слой | Правка | Тест, который упал |
| --- | --- | --- | --- |
| D1 | `port.md` = данные | правило на странице изменено руками | `agent_docs::ag7_ag12_the_page_of_the_port_matches_the_task` |
| D2 | шаги после записи — только отвечающие методы | фильтр `NOT_YET` снят | то же (страница назвала бы включение) |
| D3 | все коды переноса на странице | только `port.b*` | то же, с кодом `port.no-project` |
| D4 | часть заменяется текстом | текст не вставляется | `agent_docs::ag7_the_parts_of_a_page_are_replaced_between_their_markers` |
| D5 | только открытые стороннему плагину функции | фильтр `is_open` снят | `bindgen ar2_ag7_the_pages_…` (`rust-api.md` не совпал) |
| D6 | тексты SDK без ссылок на источники | очистка выключена | то же (`rust-sdk.md`) |
| D7 | имена типов как у крейта плагина | `_rt::String` остаётся | то же, «rust-api.md has `_rt::`» (во втором круге: первая мутация правила замену, которой нечего было менять, — выжила; замена убрана как лишняя) |
| D8 | таблица обработчиков полная | без первой строки | то же (`rust-sdk.md`) |
| D9 | ответ шага рецепта | подсказка компилятора на странице изменена | `recipes::ag7_ag12_recipe_port_to_rust`: «`plugins.port-check` answers otherwise than the page says» |
| D10 | исходник рецепта | `.to_string()` убран из исправленного исходника | то же: проверка нашла `E0308` там, где страница ждёт `passed` |
| D11 | согласие человека ставит компилятор | шаг ничего не делает | то же: `port.toolchain-missing` вместо сообщения компилятора |
| D12 | явный пропуск без тулчейна | пропуска нет (прогон без переменной) | то же: «a page that compiles runs with a toolchain of Rust» |
| D13 | скилл называет существующие страницы | `rust-apis.md` | `claude_session::tests::ag18_ag7_the_skill_names_only…` |

**Пойманы все 13** (D7 — со второго круга).

READER_SECTION

CI_SECTION

## 8. Не сделано и не проверено

NOT_DONE

## 9. Вопросы

QUESTIONS
