# Отчёт станции E2: тесты прежней программы (`s7-tests`)

Карточка `webcyclone-23y.5`. Образец — коммит `a95c65d3`, `crates/app/tests/{builtin,lsp}`. Там тесты стоят на исполнителе GPUI, которого больше нет.

## Как перенесено

- Вместо исполнителя GPUI — `webcyclone_core::testing::ManualRuntime`: задачи идут, когда тест скажет, часы стоят, пока тест их не двинет. Поэтому паузы в 300 мс и пределы в минуты проверяются сразу и точно.
- Текст тестов прежний, имена прежние. Где поведение с тех пор решили иначе, ожидание новое, и это сказано в таблице.
- GPUI запускал задачи в случайном порядке, и поиск проверялся с несколькими порядками. Здесь порядок один.

## Что где

| Прежний файл | Тестов | Где теперь | Не перенесено и почему |
| --- | --- | --- | --- |
| `builtin/project_tree.rs` | 17 | 16 в `tests/builtin/project_tree.rs` | «Проект — дерево слева»: есть `ru4_ar5_the_project_is_a_tree_on_the_left` с настоящим окном |
| `builtin/project.rs` | 14 | 14 в `tests/builtin/project.rs` | — |
| `builtin/search.rs` | 10 | 10 в `tests/builtin/search.rs` | — |
| `builtin/search_scale.rs` | 3 | 1 в `tests/builtin/search_on_disk.rs` | Два замера на 100 тысяч файлов: они запускались только руками (`#[ignore]`), создателя такого проекта в репозитории больше нет |
| `builtin/plugins.rs` | 9 | 9 в `tests/builtin/plugins.rs` | — |
| `lsp/{navigation,locate,protocol,turns,failures,described,python,switch}.rs` | 70 | 70 в `tests/builtin/lsp_client/` | — |
| `lsp/on_disk.rs` | 5 | 5 в `tests/tool_windows/documents.rs`: окно на Rune, файлы на диске, сервер — программа `support/language_server.pl` | — |
| `lsp/json_server.rs` | 1 | — | Нужен настоящий сервер JSON из сети; без него тест сам себя пропускал. Описанный сервер с настоящими процессами проверяют `package_servers.rs` и тесты примеров |

## Что решено иначе, чем в прежней программе

