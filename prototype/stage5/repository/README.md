# Проба репозитория конфигурации (этап 5, шаг 1)

Справочный одноразовый код. Отчёт с числами и выводами — `docs/plans/stage-5/report-step-1-repository.md`.

| Каталог | Что это |
| --- | --- |
| `config_repo/` | Крейт без зависимостей кроме `std`: поиск `git` без запуска заглушки Apple, запуск с пустым окружением и настройками в командной строке (`src/git.rs`), правило «что конфигурация» (`src/rules.rs`), пометки коммитов (`src/message.rs`), изменение агента, найденные правки, `changes.commit`, откат через `merge-tree`, список (`src/repository.rs`). Тесты — `tests/`, замер цены — `examples/measure.rs` |
| `app_probe/` | Настоящее приложение (`webcyclone-app` по пути) в окне без фокуса с тремя примерами SDK: нет ли круга событий от коммитов, покой после ста коммитов, жизнь плагина после отката |

## Как повторить

Каталоги сборки — вне репозитория (`CARGO_TARGET_DIR`).

```sh
cd prototype/stage5/repository/config_repo
CARGO_TARGET_DIR=/tmp/repo-probe cargo test                 # 68 тестов, ~10 с
CARGO_TARGET_DIR=/tmp/repo-probe cargo run --example measure -- /tmp/repo-measure 30

cd ../app_probe                                             # сборка приложения: несколько минут
CARGO_TARGET_DIR=/tmp/repo-app cargo build
/tmp/repo-app/debug/webcyclone-stage5-repository-app-probe /tmp/repo-app-work separate -NSAppSleepDisabled YES
#                                                         варианты: separate | inside | merged
```

Тесты защит (`tests/isolation.rs`) каждый случай прогоняют дважды: с защитой — вреда нет; без неё (шов `Git::skipping`) — вред виден. Без `-NSAppSleepDisabled YES` неактивный процесс засыпает (App Nap), и замер главного потока врёт.
