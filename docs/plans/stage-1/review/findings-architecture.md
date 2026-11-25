# Независимая проверка этапа 1. Линза architecture: AR-1, AR-3, локальный CI (QA-1)

Дата: 2026-11-24. Проверен коммит `4d9539e`, ветка `s1-find-action`.

## Вывод

На нынешнем дереве AR-1 и AR-3 выполнены, а `scripts/ci.sh` без ключа проходит (код 0, 2 мин 12 с). Блокирующих находок нет. Но сами проверки AR-1, AR-3 и QA-3 неполны: плагин может дотянуться до ядра, ядро — зависеть от плагина, а GPL-крейт — попасть в dev-зависимости, и `ci.sh` вернёт 0. Закрываются эти дыры двумя короткими тестами и одной строкой в `deny.toml`.

Итого: блокирует — 0, дефект — 3, замечание — 5.

Скрипты и журналы опытов: `review/evidence-architecture/`. Пути в скриптах ведут в удалённую копию `copy-architecture` и во временный каталог моей сессии; перед повтором их надо поправить.

## Находки

| № | Важность | Где | Что | Как воспроизвести |
| --- | --- | --- | --- | --- |
| 1 | дефект | `crates/app/tests/policy/architecture.rs:95-97`, `:118` (`direction_violations`) | Тест видит только прямые зависимости между **членами workspace**. Наш код в пакете, который в workspace не входит (каталог `prototype/` исключён, путь снаружи, `[patch.crates-io]`), для него обычный сторонний крейт. Через такой мост плагин получает внутренности `core` (AR-3), а `core` — плагин (AR-1) | Опыты А и Б ниже. Ожидалось: тест падает. Получено: полный неизменённый `ci.sh` — код 0 в обоих случаях |
| 2 | дефект | там же; правила для внешних зависимостей плагина нет | Плагин меняет **работающее** ядро через глобальное состояние стороннего крейта. Часть про GPUI есть в `docs/backlog.md` и в вопросе 1 отчёта шага 8, но там речь о рисовании. Новое: (а) то же делает `rust-i18n`, который не GPUI и под записанный запрет не попадает; (б) через `gpui-kit` меняется не вид плагина, а редактор ядра | Опыт В ниже. До запуска приложения: у TypeScript есть грамматика, язык `en`. После: грамматики нет, язык `zh-CN`. Полный `ci.sh` — код 0 |
| 3 | дефект | `deny.toml:17` (`[licenses]`) | Лицензии dev-зависимостей `cargo deny` не проверяет: `include-dev` по умолчанию `false` (`cargo-deny-0.22.0/src/licenses/cfg.rs:249`). `cargo-about` их тоже пропускает (`about.toml`). QA-3 запрещает GPL в зависимостях без исключения для тестов. Второй путь: необязательная build-зависимость под feature не из `default` | Крейт с `license = "GPL-3.0-or-later"` в `[dev-dependencies]` крейта `core`: `ci.sh` (формат, clippy и тесты заглушены, `cargo deny` и `cargo about` настоящие) — код 0. С `include-dev = true`: `licenses FAILED`, а нынешнее дерево проходит. Build-зависимость: `cargo deny check licenses` — ok, с `--all-features` — `licenses FAILED` |
| 4 | замечание | `scripts/ci.sh:40` | clippy запускается только с features по умолчанию. Без встроенных плагинов он на нынешнем дереве не проходит: 9 ошибок (7 неиспользуемых функций и полей в тестах `builtin`, 2 лишних атрибута в `application/find_action.rs:90` и `:166`). Код продукта чист, сборки без одного плагина чисты | `cargo clippy -p webcyclone-app --all-targets --locked --no-default-features -- -D warnings` → код 101 |
| 5 | замечание | `docs/decisions/0013`, «Ошибки запуска»; `crates/ui/src/main_window.rs:207` (`shows_content`) | Об отсутствующем каталоге проекта сообщает только плагин `project-tree`. Без него — пустое окно без сообщения; `--report-startup` при этом печатает `startup content`, то есть замер засчитал бы пустое окно как показанный проект. Тест на это (`rel1_a_project_that_does_not_exist_is_told_in_the_tree`) в сборке без плагина пропускается | Сборка `--no-default-features`, запуск с настоящим и с несуществующим каталогом: снимки окна совпали побайтно (`noplugins.png`, `missing.png`), stderr пуст, в обоих случаях `startup content active 1440x900@2` |
| 6 | замечание | `architecture.rs`, `docs/decisions/0006` | Правило 0006 «пакеты называются `webcyclone-<крейт>`» в тесте не проверяется | Переименовать пакет `webcyclone-builtin-themes` в `themes-plugin` во всех манифестах: `policy` зелёный |
| 7 | замечание | `architecture.rs:193` | Форма `пакет/feature` не распознаётся как включение плагина. На AR-1 не влияет: feature `builtin-*` сверяются точно, такая форма возможна только в посторонней feature, которую CI не включает | `extra = ["webcyclone-builtin-themes/x"]` в `crates/app/Cargo.toml`: `policy` зелёный |
| 8 | замечание | `docs/plans/stage-1/api-guide.md`, «Правила обработчика», п. 3 | «Диск и процессы — через сервисы ядра» ничем не проверяется. AR-3 это не нарушает: по ТЗ доверие встроенного плагина полное, песочница — только для сторонних | Плагин `themes` с `std::fs::read_dir`, `TcpStream::connect`, `Command`, `static Mutex` и `#[path = "../../../core/src/fuzzy.rs"] mod fuzzy`: fmt, clippy и тесты приложения — код 0 |

### Опыт А (находка 1, AR-3)

1. `prototype/bridge/Cargo.toml`: пакет `bridge` 0.1.0 с `webcyclone-core = { version = "0.1.0", path = "../../crates/core" }`; `src/lib.rs`: `pub use webcyclone_core as core;`.
2. `crates/builtin/themes/Cargo.toml`: `bridge = { version = "0.1.0", path = "../../../prototype/bridge" }`.
3. В `plugin()` вызвать `bridge::core::Registry::new()` и `bridge::core::Paths::of_user()`.
4. `cargo metadata --offline >/dev/null` (обновить `Cargo.lock`), затем `sh scripts/ci.sh` → `ci.sh: all steps passed`.

План обещает обратное: «Обращение к `ui`, `editor` или внутренностям `core` не компилируется». Мост с путём вне репозитория (на `core` и на `ui`) и через `[patch.crates-io]` проверен только тестом `policy`: зелёный.

### Опыт Б (находка 1, AR-1)

То же с `bridge` → `webcyclone-builtin-themes` и `core` → `bridge`; в `core` добавлена функция, которая возвращает `bridge::themes::plugin(host)`. `sh scripts/ci.sh` → код 0: шаги «без themes» плагин не убирают, его тянет `core`. Вариант `app` → `bridge` → `themes` проверен тестом `policy`: зелёный.

### Опыт В (находка 2)

В `crates/builtin/themes` зависимости `gpui-kit` (feature `tree-sitter`) и `rust-i18n`, в `plugin()`:

```rust
LanguageRegistry::singleton().register("typescript", &GrammarConfig::plain("typescript"));
rust_i18n::set_locale("zh-CN");
```

Тест запускает `webcyclone_app::start` и сравнивает состояние до и после: `left: (true, "en")`, `right: (false, "zh-CN")`. `LanguageRegistry::singleton()` — статический реестр процесса (`gpui-component-0.11.0/src/highlighter/registry.rs:548`), из него берёт грамматики редактор ядра.

### Проверенное исправление находок 1 и 2

Два теста рядом с имеющимися:

1. Каждый пакет `cargo metadata` с пустым `source` — член workspace.
2. Встроенный плагин не зависит ни от чего, кроме `webcyclone-plugin-api`: ни обычно, ни в сборке, ни в тестах.

На нынешнем дереве оба зелёные. С ними пойманы все 9 пропущенных случаев: четыре моста плагина, `gpui-kit`, `rust-i18n`, три моста к `themes` со стороны ядра и приложения. На этапе 3 второе правило ослабляется для терминала и диффа, это и есть вопрос 1 отчёта шага 8 владельцу.

## Что проверено и находок не дало

**Граф зависимостей.** Мутаций манифестов 102: поймано тестом 84, отвергнуто самим cargo 7 (циклы, двойное имя), прошло 11 (находки 1, 2, 6, 7).

- AR-3: оба плагина → `core`, `ui`, `editor`, `app`, `plugin_host`, `control_api`, другой плагин; обычная, сборочная и тестовая зависимость; переименование через `package` в манифесте плагина и в `workspace.dependencies`; только для Linux; optional и feature; мост внутри `crates/`, внутри `crates/builtin/` и в новом каталоге `vendor/` (cargo сам делает его членом workspace).
- AR-1: `core`, `ui`, `editor`, `plugin_api`, `plugin_host`, `control_api` → `themes` в трёх видах зависимостей; плагин не optional, не в `default`, чужая feature, dev- и build-зависимость приложения.
- Остальные правила плана и 0006: GPUI в графе `core` и `plugin_api` (прямо, optional, dev, через посредника вне workspace), `ui` и `editor` → `plugin_api`, `ui` → `editor`, инструменты, прототип в workspace, неиспользуемый крейт.
- Новый крейт без правила роняет тест, в том числе без зависимостей. Новый каталог в `crates/builtin` без feature тоже.
- На нынешнем дереве пакетов без registry вне workspace нет (875 пакетов, 11 наших). У обоих плагинов во всём графе только `plugin_api`. Каждый крейт проверяется `cargo check` отдельно; тесты `core`, `ui` и `editor` отдельно проходят.

**AR-1 по смыслу.** Имена плагинов в коде ядра (`grep` по `core`, `ui`, `editor`, `plugin_api`, `app/src`):

| Где | Оценка |
| --- | --- |
| `core/src/keymap/file.rs:13`, `registry/mod.rs:174`, `registry/check.rs:38`, `wit/errors.wit`, `wit/keymap.wit` и их копии в `generated.rs` | Примеры в комментариях |
| `core/src/id.rs`, `settings/edit.rs`, `condition/tests.rs` | Строки-образцы в тестах, крейты плагинов не подключены |
| `core/src/point.rs:76` | Название точки расширения `themes`, не плагина |
| `app/src/builtin.rs` | Единственное место подключения, за `cfg(feature)` |
| `app/benchmark/src/fixture.rs:16` | `theme = "themes.dark"` в настройках замера: инструмент, не ядро |

- В наборах клавиш только `ui.find-action` и `app.quit`. В ресурсах строк ядра и приложения текстов плагинов нет.
- `application.rs` и остальной код приложения плагинов не называют; статического состояния, диска и сети в плагинах нет.
- Каталог `themes`, затем `project_tree` физически удалены вместе со строками в двух `Cargo.toml`: `cargo check --workspace --all-targets` и `cargo test --workspace` — код 0 (444 и 436 тестов прошли, 0 упали). Предупреждения `unexpected cfg` только в коде, который упоминает снятую feature.
- Приложение без обоих плагинов запущено как продукт, с файлами пользователя, где названы тема и команда снятых плагинов: окно открылось, процесс жив, сбоев и сообщений нет, остановлен по PID.
- Пропускаемые тесты: в сборке без плагинов `--ignored` дал 20 падений из 21; судя по местам падения, все на отсутствии дерева или темы. Один (`ui5_a_change_of_another_setting_is_not_a_change_of_the_theme`) проходит и без темы.
- Плагин, убранный из `builtin.rs`, роняет тесты.

**`scripts/ci.sh`.** Базовый прогон в рабочем каталоге: код 0. Дальше по одной поломке; уже проверенные шаги заглушались, проверяемый шаг настоящий.

| Шаг | Чем сломан | Результат |
| --- | --- | --- |
| format | код ядра, пример | код 1, `step failed: format` |
| clippy | ядро, тест, `unsafe`, устаревший `Cargo.lock` | код 1, `step failed: clippy` |
| tests | тест ядра, doctest | код 1, `step failed: tests` |
| `generated.rs` и WIT | правка каждого без другого (чистая копия, `cargo test --workspace`) | код 101, `ar2_the_rust_types_match_the_wit_files` |
| cargo deny | GPL и AGPL обычные, GPL сборочная, для Linux, под default feature, крейт без лицензии, свой крейт под GPL, версия `*`, MPL без исключения | код 1, `step failed: dependency policy` |
| cargo deny | git-зависимость (прямой вызов) | `sources FAILED` |
| лицензии | устаревший файл, нет файла, GPL под feature не из `default` | код 1, `step failed: third-party licenses` |
| AR-1, сборка | плагин без `cfg(feature)` | код 1, `step failed: build of the app without … themes` |
| AR-1, тесты | приложение при запуске требует `themes`, обычные тесты зелёные | код 1, `step failed: tests of the app without … themes` |
| benchmark | чужие столбцы тренда, код не собирается, заблокированный экран | код 1, `step failed: benchmark` |
| ключ | `--bench` | код 2, подсказка |

Заблокированный экран получился сам (ноутбук заснул): замер отказался до запуска окна с ясным сообщением. Отчёт шага 8 называл этот случай непроверенным.

**QA-1.** Из списка ТЗ (формат, clippy, тесты, бенчмарк, cargo-deny) в `ci.sh` есть всё. Бенчмарк — только с ключом: это решение 0014, подтверждение спрошено у владельца (вопрос 2 шага 8).

**Лицензии.** 875 пакетов: GPL-only нет. Где GPL или LGPL упомянуты, это вариант на выбор (`self_cell`, `r-efi`). MPL-2.0 только у трёх крейтов из списка исключений. GPL-крейтов редактора, workspace, project и хоста расширений Zed нет. У всех `gpui-pre-*` в пакете лежит только `LICENSE-APACHE`; для `ztracing`, `ztracing_macro`, `sum_tree`, `util`, `scheduler`, `collections`, `refineable`, `http_client`, `gpui_platform` и `gpui` список файлов репозитория Zed на закреплённой ревизии `f126950` показывает то же (исходники не читались).

## Что не проверено

- Успешный `ci.sh --benchmark` и поведение замера при панике приложения: экран был заблокирован, до запуска приложения дело не дошло.
- Мутация отчёта шага 8 «тест требует плагин, но не помечен»: мой прогон недействителен (заглушка сняла и тесты AR-1). Шаг «тесты без плагина» проверен другой мутацией.
- Часть прогонов `ci.sh` с GPL и git-зависимостью сорвалась: ноутбук засыпал, и `cargo deny` не мог обновить базу advisories. Вместо них засчитаны прямые вызовы `cargo deny --offline`. Отсюда же: без сети `ci.sh` падает на шаге cargo deny (закрыто, а не открыто).
- GPL в build-зависимости под feature не из `default` проверена только `cargo deny`; `cargo about` на ней не дождался конца (машина под нагрузкой 175). Что он пропускает build-зависимости, следует из `about.toml`.
- Мосты через внешний путь и `[patch.crates-io]` — только тестом `policy`, без полного `ci.sh`.
- Linux и Windows; `scripts/ci.sh` с пустым кэшем Cargo.

**Предупреждение о методе.** В клоне вместе с `target` тест генератора (`webcyclone-plugin-api-bindgen`) не пересобирается и читает `generated.rs` из **исходного** worktree: путь зашит через `env!("CARGO_MANIFEST_DIR")`. У меня это дало ложное «правка `generated.rs` не поймана»; в копии с чистым `target` правка ловится. Если такая находка есть у других проверяющих, её надо перепроверить после `cargo clean -p webcyclone-plugin-api-bindgen`.
