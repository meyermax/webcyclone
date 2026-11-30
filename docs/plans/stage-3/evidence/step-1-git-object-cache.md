# Вопрос 3: кэш объектов gix, лог и blame на большом репозитории

2026-11-30 16:39, load average 10–12. Репозиторий `big` из `scripts/make-big-repo.py` (50 000 коммитов), без commit-graph, кроме двух последних строк. Размер кэша задаёт переменная `PROBE_OBJECT_CACHE_MIB` пробы (`Repository::object_cache_size_if_unset`), RSS — `maximum resident set size` из `/usr/bin/time -l` за три прогона в одном процессе. В RSS входят и страницы pack-файла, отображённого в память (192 МиБ).

```
for mib in 0 8 32 128; do
  PROBE_OBJECT_CACHE_MIB=$mib /usr/bin/time -l sh scripts/isolated.sh <scratch>/repos/home \
    ./target/release/webcyclone-stage3-git-probe bench <scratch>/repos/big log all topo --times 3
done
```

```
cache 0 MiB, no commit-graph: log all topo: median 721.5 ms, worst 723.3 ms, 3 runs (50000 commits, open 0.4 ms); RSS 188 MiB
cache 0 MiB, no commit-graph: blame src/core/long-history.ts: median 1965.3 ms, worst 2000.1 ms, 3 runs (2678 lines); RSS 853 MiB
cache 8 MiB, no commit-graph: log all topo: median 421.1 ms, worst 429.4 ms, 3 runs (50000 commits, open 0.3 ms); RSS 198 MiB
cache 8 MiB, no commit-graph: blame src/core/long-history.ts: median 1536.4 ms, worst 1950.0 ms, 3 runs (2678 lines); RSS 686 MiB
cache 32 MiB, no commit-graph: log all topo: median 185.9 ms, worst 196.1 ms, 3 runs (50000 commits, open 0.4 ms); RSS 211 MiB
cache 32 MiB, no commit-graph: blame src/core/long-history.ts: median 1563.6 ms, worst 1581.8 ms, 3 runs (2678 lines); RSS 823 MiB
cache 128 MiB, no commit-graph: log all topo: median 182.1 ms, worst 182.7 ms, 3 runs (50000 commits, open 0.4 ms); RSS 211 MiB
cache 128 MiB, no commit-graph: blame src/core/long-history.ts: median 1545.9 ms, worst 1567.5 ms, 3 runs (2678 lines); RSS 903 MiB
cache 0 MiB, with commit-graph: blame src/core/long-history.ts: median 1772.1 ms, worst 1802.5 ms, 3 runs (2678 lines); RSS 686 MiB
cache 32 MiB, with commit-graph: blame src/core/long-history.ts: median 1434.5 ms, worst 1443.5 ms, 3 runs (2678 lines); RSS 959 MiB
```
