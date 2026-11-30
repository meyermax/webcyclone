# Замеры на большом репозитории

- 2026-11-30 16:36, Apple M4 Pro, 12 ядер; git version 2.50.1; load average: { 16.45 28.97 35.34 }
- Репозиторий: 50000 коммитов, 20003 файлов в индексе, 30000 файлов в node_modules, 344 веток, 11 меток; src/core/long-history.ts: 2678 строк, 6297 коммитов
- Каждое число — медиана из 5 прогонов и худший; gix — время внутри процесса пробы после открытия репозитория (open — отдельной строкой), git — запуск процесса с GIT_OPTIONAL_LOCKS=0 целиком
- upstream ветки main — origin/main, поставлен на feature/0004-parser (впереди/позади считаются по всей истории)


## Сверка gix и git на этом репозитории

```
ok   | статус | big | ! node_modules/; 1 .M src/pkg010/module-005.ts; 1 .M src/pkg010/module-006.ts; 1 .M src/pkg010/module-007.ts; 1 .M src/pkg010/module-008.ts; 1 .M src/pkg010/module-009.ts; … 31 lines
ok   | ветка, upstream, впереди/позади | big | # branch.head main; # branch.upstream origin/main; # branch.ab +49950 -0
ok   | ветки и метки | big | refs/heads/feature/0004-parser df4a3779739ccab87bf17a55623ea0f120ffd9e9 df4a3779739ccab87bf17a55623ea0f120ffd9e9; refs/heads/feature/0005-index 3795893ea5b59c27ce80a3f5eb23402b20a175f5 3795893ea5b59c27ce80a3f5eb23402b20a175f5; refs/heads/feature/0009-layout 2614f1dc8a5e24c11ea96c2e641ced297d0d8211 2…
ok   | лог | big: --topo-order от HEAD | 6b5ede7813e47d9d40ff066d4940b3343761deac 5ddd0536c37b531605aea5939862e587069cbf48; 5ddd0536c37b531605aea5939862e587069cbf48 16922ba4044c3dd3c449e003ce062828875bc5a9; 16922ba4044c3dd3c449e003ce062828875bc5a9 da6c48a4ca4796a3a2b6f46dc5714dd120d518b7; da6c48a4ca4796a3a2b6f46dc5714dd120d518b7 3a1731343f…
ok   | лог | big: --date-order от HEAD | 6b5ede7813e47d9d40ff066d4940b3343761deac 5ddd0536c37b531605aea5939862e587069cbf48; 5ddd0536c37b531605aea5939862e587069cbf48 16922ba4044c3dd3c449e003ce062828875bc5a9; 16922ba4044c3dd3c449e003ce062828875bc5a9 da6c48a4ca4796a3a2b6f46dc5714dd120d518b7; da6c48a4ca4796a3a2b6f46dc5714dd120d518b7 3a1731343f…
ok   | лог | big: все ветки и метки | 6b5ede7813e47d9d40ff066d4940b3343761deac 5ddd0536c37b531605aea5939862e587069cbf48; 5ddd0536c37b531605aea5939862e587069cbf48 16922ba4044c3dd3c449e003ce062828875bc5a9; 16922ba4044c3dd3c449e003ce062828875bc5a9 da6c48a4ca4796a3a2b6f46dc5714dd120d518b7; da6c48a4ca4796a3a2b6f46dc5714dd120d518b7 3a1731343f…
ok   | blame | big: src/core/long-history.ts | a85a1024553d20e465608672f8b94402b02024e7; a85a1024553d20e465608672f8b94402b02024e7; a85a1024553d20e465608672f8b94402b02024e7; 21b02dec3510c0e0aa7774b2e8e303b9f688eebf; 1e6fea334d03c96277086be8127e5034e7084f97; f390cb9662ef0bc6ad87b15eedc625e378609e18; … 2678 lines
ok | big | 30.5 ms | 160.2 ms
ok | big | 129.0 ms | 198.2 ms
ok | big | 13.4 ms | 15.1 ms
ok | big: --topo-order от HEAD | 712.6 ms | 210.1 ms
ok | big: --date-order от HEAD | 729.5 ms | 204.3 ms
ok | big: все ветки и метки | 734.5 ms | 222.7 ms
ok | big: src/core/long-history.ts | 1988.1 ms | 990.0 ms
```

## Без commit-graph

```
-- gix
open: 0.2 ms; opened
open : median 0.2 ms, worst 0.5 ms, 5 runs (opened)
status : median 24.2 ms, worst 29.0 ms, 5 runs (31 entries, open 0.3 ms)
status again: median 21.8 ms, worst 24.6 ms, 5 runs
status-no-ignored : median 23.3 ms, worst 24.0 ms, 5 runs (30 entries, open 0.4 ms)
status-no-ignored again: median 19.2 ms, worst 20.2 ms, 5 runs
status-collapsed : median 23.8 ms, worst 24.3 ms, 5 runs (30 entries, open 0.3 ms)
status-collapsed again: median 19.4 ms, worst 20.7 ms, 5 runs
log: 152.5 ms; 1000 commits, open 0.4 ms
log 1000 topo: median 154.0 ms, worst 156.5 ms, 5 runs (1000 commits, open 0.4 ms)
first-commit: 151.1 ms; 1 commit
first-commit : median 151.9 ms, worst 153.0 ms, 5 runs (1 commit)
log: 185.9 ms; 50000 commits, open 0.4 ms
log all topo: median 185.9 ms, worst 191.5 ms, 5 runs (50000 commits, open 0.4 ms)
log: 185.9 ms; 50000 commits, open 0.4 ms
log all date: median 184.5 ms, worst 185.9 ms, 5 runs (50000 commits, open 0.4 ms)
log: 2.8 ms; 1000 commits, open 0.3 ms
log 1000 time: median 3.0 ms, worst 3.5 ms, 5 runs (1000 commits, open 0.3 ms)
log: 141.4 ms; 50000 commits, open 0.4 ms
log all time: median 141.4 ms, worst 146.4 ms, 5 runs (50000 commits, open 0.4 ms)
log-all-refs: 196.2 ms; 50000 commits from 355 tips
log-all-refs : median 197.3 ms, worst 200.5 ms, 5 runs (50000 commits from 355 tips)
log-author: 192.0 ms; 1940 commits of Елена
log-author Елена: median 192.0 ms, worst 194.6 ms, 5 runs (1940 commits of Елена)
blame: 1522.0 ms; 2678 lines
blame src/core/long-history.ts: median 1526.0 ms, worst 1610.4 ms, 5 runs (2678 lines)
refs: 12.9 ms; 356 refs
refs : median 13.0 ms, worst 15.3 ms, 5 runs (356 refs)
branch: 132.9 ms; # branch.head main; # branch.upstream origin/main; # branch.ab +49950 -0
branch : median 133.1 ms, worst 134.9 ms, 5 runs (# branch.head main; # branch.upstream origin/main; # branch.ab +49950 -0)
changes: 1.3 ms; 2 files
changes HEAD: median 1.6 ms, worst 1.7 ms, 5 runs (2 files)
head-blob: 1.8 ms; 108045 + 108045 bytes
head-blob src/core/long-history.ts: median 1.8 ms, worst 3.4 ms, 5 runs (108045 + 108045 bytes)
-- git
git status --porcelain=v2 -z --untracked-files=all --ignored=no: median 42.4 ms, worst 118.7 ms, 5 runs (1 lines, 2960 bytes)
git status --porcelain=v2 -z --untracked-files=normal --ignored=traditional: median 94.1 ms, worst 254.6 ms, 5 runs (1 lines, 2976 bytes)
git log --format=%H%x20%P --topo-order -n 1000: median 185.6 ms, worst 226.8 ms, 5 runs (1000 lines, 84460 bytes)
git log --format=%H%x20%P --topo-order: median 224.5 ms, worst 227.9 ms, 5 runs (50000 lines, 4196884 bytes)
git log --format=%H%x20%P --date-order: median 224.9 ms, worst 226.6 ms, 5 runs (50000 lines, 4196884 bytes)
git log --format=%H%x20%P -n 1000: median 12.7 ms, worst 13.2 ms, 5 runs (1000 lines, 84583 bytes)
git log --format=%H%x20%P: median 241.8 ms, worst 244.5 ms, 5 runs (50000 lines, 4196884 bytes)
git log --format=%H%x20%P --topo-order --branches --tags --remotes HEAD: median 235.3 ms, worst 242.4 ms, 5 runs (50000 lines, 4196884 bytes)
git log --format=%H --author=Елена --fixed-strings: median 215.6 ms, worst 219.2 ms, 5 runs (1940 lines, 79540 bytes)
git blame --porcelain HEAD -- src/core/long-history.ts: median 984.0 ms, worst 1205.3 ms, 5 runs (25948 lines, 871477 bytes)
git for-each-ref: median 16.5 ms, worst 16.8 ms, 5 runs (356 lines, 27679 bytes)
git rev-list --left-right --count main...origin/main: median 186.9 ms, worst 190.4 ms, 5 runs (1 lines, 8 bytes)
git status --porcelain=v2 --branch --untracked-files=no: median 200.8 ms, worst 215.3 ms, 5 runs (24 lines, 2885 bytes)
git diff-tree -r -M --name-status HEAD: median 7.4 ms, worst 7.9 ms, 5 runs (3 lines, 95 bytes)
git cat-file blob HEAD:src/core/long-history.ts: median 7.0 ms, worst 7.5 ms, 5 runs (2678 lines, 108045 bytes)
```

## С commit-graph (git commit-graph write --reachable)

```
-- gix
open: 0.2 ms; opened
open : median 0.2 ms, worst 0.5 ms, 5 runs (opened)
status : median 23.9 ms, worst 107.5 ms, 5 runs (31 entries, open 0.3 ms)
status again: median 18.7 ms, worst 19.8 ms, 5 runs
status-no-ignored : median 23.0 ms, worst 24.7 ms, 5 runs (30 entries, open 0.3 ms)
status-no-ignored again: median 19.7 ms, worst 21.4 ms, 5 runs
status-collapsed : median 23.0 ms, worst 25.2 ms, 5 runs (30 entries, open 0.3 ms)
status-collapsed again: median 18.9 ms, worst 21.1 ms, 5 runs
log: 0.7 ms; 1000 commits, open 0.2 ms
log 1000 topo: median 0.7 ms, worst 1.1 ms, 5 runs (1000 commits, open 0.2 ms)
first-commit: 0.0 ms; 1 commit
first-commit : median 0.0 ms, worst 0.1 ms, 5 runs (1 commit)
log: 32.4 ms; 50000 commits, open 0.3 ms
log all topo: median 33.2 ms, worst 34.9 ms, 5 runs (50000 commits, open 0.3 ms)
log: 33.7 ms; 50000 commits, open 0.3 ms
log all date: median 34.0 ms, worst 35.6 ms, 5 runs (50000 commits, open 0.3 ms)
log: 0.4 ms; 1000 commits, open 0.2 ms
log 1000 time: median 0.4 ms, worst 0.6 ms, 5 runs (1000 commits, open 0.2 ms)
log: 14.0 ms; 50000 commits, open 0.3 ms
log all time: median 14.4 ms, worst 16.0 ms, 5 runs (50000 commits, open 0.3 ms)
log-all-refs: 50.8 ms; 50000 commits from 355 tips
log-all-refs : median 47.9 ms, worst 50.8 ms, 5 runs (50000 commits from 355 tips)
log-author: 170.2 ms; 1940 commits of Елена
log-author Елена: median 170.2 ms, worst 172.3 ms, 5 runs (1940 commits of Елена)
blame: 1464.6 ms; 2678 lines
blame src/core/long-history.ts: median 1491.3 ms, worst 1511.7 ms, 5 runs (2678 lines)
refs: 13.4 ms; 356 refs
refs : median 12.9 ms, worst 16.0 ms, 5 runs (356 refs)
branch: 10.9 ms; # branch.head main; # branch.upstream origin/main; # branch.ab +49950 -0
branch : median 11.4 ms, worst 13.3 ms, 5 runs (# branch.head main; # branch.upstream origin/main; # branch.ab +49950 -0)
changes: 1.6 ms; 2 files
changes HEAD: median 1.6 ms, worst 1.7 ms, 5 runs (2 files)
head-blob: 2.7 ms; 108045 + 108045 bytes
head-blob src/core/long-history.ts: median 2.5 ms, worst 3.4 ms, 5 runs (108045 + 108045 bytes)
-- git
git status --porcelain=v2 -z --untracked-files=all --ignored=no: median 43.2 ms, worst 110.7 ms, 5 runs (1 lines, 2960 bytes)
git status --porcelain=v2 -z --untracked-files=normal --ignored=traditional: median 100.0 ms, worst 270.1 ms, 5 runs (1 lines, 2976 bytes)
git log --format=%H%x20%P --topo-order -n 1000: median 7.4 ms, worst 8.3 ms, 5 runs (1000 lines, 84460 bytes)
git log --format=%H%x20%P --topo-order: median 73.9 ms, worst 75.9 ms, 5 runs (50000 lines, 4196884 bytes)
git log --format=%H%x20%P --date-order: median 67.6 ms, worst 74.3 ms, 5 runs (50000 lines, 4196884 bytes)
git log --format=%H%x20%P -n 1000: median 6.8 ms, worst 7.5 ms, 5 runs (1000 lines, 84583 bytes)
git log --format=%H%x20%P: median 60.1 ms, worst 61.6 ms, 5 runs (50000 lines, 4196884 bytes)
git log --format=%H%x20%P --topo-order --branches --tags --remotes HEAD: median 77.6 ms, worst 78.4 ms, 5 runs (50000 lines, 4196884 bytes)
git log --format=%H --author=Елена --fixed-strings: median 213.7 ms, worst 216.6 ms, 5 runs (1940 lines, 79540 bytes)
git blame --porcelain HEAD -- src/core/long-history.ts: median 887.7 ms, worst 933.0 ms, 5 runs (25948 lines, 871477 bytes)
git for-each-ref: median 16.8 ms, worst 17.8 ms, 5 runs (356 lines, 27679 bytes)
git rev-list --left-right --count main...origin/main: median 18.4 ms, worst 19.4 ms, 5 runs (1 lines, 8 bytes)
git status --porcelain=v2 --branch --untracked-files=no: median 36.4 ms, worst 37.5 ms, 5 runs (24 lines, 2885 bytes)
git diff-tree -r -M --name-status HEAD: median 8.0 ms, worst 8.4 ms, 5 runs (3 lines, 95 bytes)
git cat-file blob HEAD:src/core/long-history.ts: median 7.6 ms, worst 7.7 ms, 5 runs (2678 lines, 108045 bytes)
```

## Память процесса (maximum resident set size, один прогон)

```
gix status: 41 MiB
gix log all topo: 26 MiB
gix log all refs: 38 MiB
gix blame: 686 MiB
gix open: 7 MiB
git status: 14 MiB
git log all topo: 16 MiB
git blame: 307 MiB
git --version: 6 MiB
```

## Все файлы тронуты (touch): индекс устарел, каждый файл надо читать

```
-- gix, индекс не записывается
status-no-ignored : median 382.3 ms, worst 525.8 ms, 5 runs (30 entries, open 0.3 ms)
status-no-ignored again: median 389.6 ms, worst 408.0 ms, 5 runs
-- git с GIT_OPTIONAL_LOCKS=0: индекс тоже не записывается
git status --porcelain=v2 -z --untracked-files=all --ignored=no: median 518.1 ms, worst 535.0 ms, 5 runs (1 lines, 2960 bytes)
-- git без GIT_OPTIONAL_LOCKS: первый прогон обновляет индекс, дальше быстро
git status, refreshing the index: 547.5 ms
git status --porcelain=v2 -z --untracked-files=all --ignored=no: median 41.2 ms, worst 43.3 ms, 5 runs (1 lines, 2960 bytes)
```

## Потоки и отмена: gix (scripts: probe cancel) и git status (ps -M во время работы, файлы тронуты)

```
threads before: 1
status asked to stop after 0 ms: stopped 10.1 ms later, ran 9.3 ms, 0 entries, at most 0 threads in the process
status asked to stop after 5 ms: stopped 2.4 ms later, ran 8.8 ms, 0 entries, at most 2 threads in the process
status asked to stop after 20 ms: stopped 0.3 ms later, ran 22.0 ms, 0 entries, at most 9 threads in the process
status asked to stop after 50 ms: stopped 0.0 ms later, ran 22.5 ms, 31 entries, at most 9 threads in the process
whole status 23.4 ms, at most 10 threads in the process (main and sampler included)
topological walk: first commit after 0.1 ms (found), then 0.0008 ms per commit; dropping the iterator stops it
blame asked to stop after 10 ms: stopped: Could not find existing iterator over a tree 0.3 ms later, ran 10.3 ms
blame asked to stop after 100 ms: stopped: Could not find existing iterator over a tree 0.3 ms later, ran 100.0 ms
git status: at most 1 threads
```

## Цена запуска процесса: git --version, 100 раз

```
git --version: median 4.2 ms, worst 15.0 ms, 100 runs (1 lines, 19 bytes)
то же для /usr/bin/true и для /usr/bin/git (обёртка Apple, ищет xcrun):
run /usr/bin/true: median 1.3 ms, worst 4.2 ms, 100 runs (0 lines, 0 bytes)
run /usr/bin/git --version: median 16.0 ms, worst 68.3 ms, 100 runs (1 lines, 35 bytes)
```

load average в конце: { 12.71 24.76 33.15 }
