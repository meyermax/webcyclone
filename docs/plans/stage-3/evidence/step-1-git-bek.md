# Вопрос 7: порядок bek.rs против git --topo-order и --date-order

Команда: `cd prototype/stage3/git/bek-compare && cp <клон OpenIDEA>/crates/ide-vcs/src/bek.rs src/ && cargo run --release -- <репозиторий>`; репозитории: big и log — scripts/make-big-repo.py (50 000 и 3000 коммитов, у log три коммита с неверными датами), long — bek-compare/long-branches.py.

<scratch>/repos/big: 50000 commits, 355 heads; bek::sort median 2.4 ms, worst 2.7 ms (5 runs)
bek = topo at 50000 of 50000 rows (first difference at row 50000), bek = date at 4183
| Порядок | Топологический | Строк, где следующая — первый родитель | Ширина графа: максимум | Ширина: в среднем | Средняя длина ребра, строк | Рёбер длиннее 100 строк |
| --- | :-: | --: | --: | --: | --: | --: |
| git --topo-order | да | 90.6 % | 9 | 5.5 | 5.2 | 716 |
| git --date-order | да | 39.4 % | 9 | 5.4 | 5.2 | 5 |
| bek.rs | да | 90.6 % | 9 | 5.5 | 5.2 | 716 |

<scratch>/matrix/log: 3004 commits, 30 heads; bek::sort median 0.2 ms, worst 0.2 ms (5 runs)
bek = topo at 2857 of 3004 rows (first difference at row 3), bek = date at 391
| Порядок | Топологический | Строк, где следующая — первый родитель | Ширина графа: максимум | Ширина: в среднем | Средняя длина ребра, строк | Рёбер длиннее 100 строк |
| --- | :-: | --: | --: | --: | --: | --: |
| git --topo-order | да | 90.1 % | 9 | 4.9 | 4.6 | 41 |
| git --date-order | да | 42.2 % | 10 | 5.0 | 4.8 | 1 |
| bek.rs | да | 90.1 % | 10 | 4.9 | 4.7 | 42 |

<scratch>/repos/long: 755 commits, 65 heads; bek::sort median 0.0 ms, worst 0.1 ms (5 runs)
bek = topo at 718 of 755 rows (first difference at row 5), bek = date at 38
| Порядок | Топологический | Строк, где следующая — первый родитель | Ширина графа: максимум | Ширина: в среднем | Средняя длина ребра, строк | Рёбер длиннее 100 строк |
| --- | :-: | --: | --: | --: | --: | --: |
| git --topo-order | да | 76.0 % | 8 | 4.6 | 4.1 | 0 |
| git --date-order | да | 10.2 % | 8 | 4.6 | 4.1 | 0 |
| bek.rs | да | 75.7 % | 8 | 4.6 | 4.1 | 0 |
