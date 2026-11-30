# Вопрос 2: матрица gix против git

Команда: `sh scripts/isolated.sh <scratch>/home ./target/release/webcyclone-stage3-git-probe matrix <scratch>/matrix` (из prototype/stage3/git). Время — одна попытка на крошечном репозитории, для порядка величин.

| Функция | Случай | gix = git | Что | gix, мс | git, мс |
| --- | --- | :-: | --- | --: | --: |
| поиск репозитория | корень проекта = корень репозитория | да | workdir <scratch>/matrix/discover; git-dir <scratch>/matrix/discover… | 1.3 | 17.4 |
| поиск репозитория | проект ниже корня (packages/web) | да | workdir <scratch>/matrix/discover; git-dir <scratch>/matrix/discover… | 0.5 | 16.6 |
| поиск репозитория | рабочая копия git worktree (файл .git) | да | workdir <scratch>/matrix/discover-worktree; git-dir <scratch>/matrix… | 0.5 | 16.6 |
| поиск репозитория | подмодуль | да | workdir <scratch>/matrix/discover/lib; git-dir <scratch>/matrix/disc… | 0.5 | 17.5 |
| поиск репозитория | пустой репозиторий | да | workdir <scratch>/matrix/empty; git-dir <scratch>/matrix/empty/.git;… | 0.4 | 19.8 |
| поиск репозитория | отделённая голова | да | workdir <scratch>/matrix/detached; git-dir <scratch>/matrix/detached… | 0.7 | 20.0 |
| поиск репозитория | вне репозитория | да | both failed: gix «Could not find a git repository in "<scratch>/matrix/outside" or in any of its parents», git «git rev-parse --show-toplevel --absolute-git-dir --git-common-dir --show-superproject-working-tree in <scratch>/matrix/outside: fatal: not a git repository (or any of the parent directories): .git» | 0.2 | 4.6 |
| ветка, upstream, впереди/позади | 2 впереди, 3 позади | да | # branch.head main; # branch.upstream origin/main; # branch.ab +2 -3 | 1.0 | 5.9 |
| ветка, upstream, впереди/позади | ветка без upstream | да | # branch.head local-only | 0.5 | 6.2 |
| ветка, upstream, впереди/позади | upstream не получен (нет origin/gone) | да | # branch.head gone; # branch.upstream origin/gone | 0.9 | 5.7 |
| ветка, upstream, впереди/позади | отделённая голова | да | # branch.head (detached) | 0.3 | 5.5 |
| ветка, upstream, впереди/позади | пустой репозиторий | да | # branch.head main | 0.3 | 5.8 |
| ветки и метки | локальные, удалённые, лёгкая и аннотированная метки, кириллица | да | refs/heads/gone 7d7523dc672ad7b1f70c15ef01ae92e3a1e4f194 7d7523dc672ad7b1f70c15ef01ae92e3a1e4f194; refs/heads/local-only 7d7523dc672ad7b1f70c15ef01ae92e3a1e4f194 7d7523dc672ad7b1f70c15ef01ae92e3a1e4f194; refs/heads/main 7d7523dc672ad7b1f70c15ef01ae92e3a1e4f194 7d7523dc672ad7b1f70c15ef01ae92e3a1e4f19… | 1.4 | 6.2 |
| статус | изменён в рабочем каталоге | да | 1 .M a.txt | 1.6 | 10.7 |
| статус | в индексе (M.) и в индексе и после него (MM) | да | 1 M. a.txt; 1 MM b.txt | 1.0 | 11.3 |
| статус | добавлен (A.) и --intent-to-add (.A) | да | 1 .A intent.txt; 1 A. new.txt | 1.2 | 11.4 |
| статус | удалён в рабочем каталоге (.D) и в индексе (D.) | да | 1 .D a.txt; 1 D. b.txt | 0.9 | 10.6 |
| статус | переименован в индексе (R.) и в рабочем каталоге (.D + ?) | да | 1 .D a.txt; 2 R. renamed.txt ← b.txt; ? moved.txt | 1.0 | 11.1 |
| статус | переименован с правкой (R. по сходству) | да | 2 R. similar.txt ← b.txt | 1.2 | 11.9 |
| статус | неотслеживаемые файлы в каталогах, пустой каталог | да | ? dir/one.txt; ? dir/two/three.txt | 1.0 | 11.4 |
| статус | игнорируемые: node_modules на 2000 файлов, *.log, вложенный .gitignore с ! | да | ! debug.log; ! node_modules/; ! sub/a.tmp; ! sub/deeper/; ? sub/keep.tmp | 1.6 | 13.3 |
| статус | кириллица и пробелы в именах | да | 1 .M docs/Отчёт за год.md; ? новый файл.txt | 1.0 | 11.5 |
| статус | имя в NFD (и + U+0306), core.precomposeunicode | да | ? file-й.txt | 0.9 | 11.9 |
| статус | CRLF, core.autocrlf=true: переписан тем же текстом и изменён | да | 1 .M other.txt | 1.0 | 12.0 |
| статус | CRLF в репозитории (autocrlf=false) и eol=crlf в .gitattributes | да | 1 .M raw.txt | 0.8 | 12.1 |
| статус | файл без перевода строки в конце | да | 1 .M no-eol.txt | 0.9 | 10.5 |
| статус | символическая ссылка: другая цель (.M), файл стал ссылкой (.T) | да | 1 .M link; 1 .T becomes-link | 1.0 | 11.5 |
| статус | бит исполнения | да | 1 .M a.txt | 1.0 | 11.5 |
| статус | смена регистра имени (Readme.md → README.md), core.ignorecase | да |  | 0.8 | 12.6 |
| статус | файл переписан тем же текстом (racy) | да |  | 0.9 | 11.7 |
| статус | конфликт merge: UU, AA, UD, DU | да | u AA both-added.txt; u DU deleted-by-us.txt; u UD deleted-by-them.txt; u UU a.txt | 1.4 | 14.0 |
| статус | в рабочей копии git worktree | да | 1 .M a.txt; ? new in worktree.txt | 1.5 | 13.0 |
| статус | проект ниже корня: gix::discover(packages/web), git -C packages/web | да | 1 .M a.txt; 1 .M packages/web/index.ts | 2.2 | 26.7 |
| статус | изменён файл внутри подмодуля (у надпроекта) | да | 1 .M a.txt; 1 .M lib; 1 .M packages/web/index.ts | 2.0 | 25.7 |
| текст файла из HEAD | CRLF (autocrlf, eol=crlf), без EOL, кириллица, двоичный, ссылка | да | crlf-auto.txt 8 bytes 814f4a422927; eol.crlf 4 bytes 422c2b7ab3b3; no-eol.txt 7 bytes 9ed40b442508; Отчёт за год.md 11 bytes 3fbaad4908c3; data.bin 6 bytes ed0dc4f9f687; link 10 bytes 264c720cdb5d; … 7 lines | 1.9 | 37.3 |
| текст файла из индекса | то же; staged.txt отличается от HEAD | да | crlf-auto.txt 8 bytes 814f4a422927; eol.crlf 4 bytes 422c2b7ab3b3; no-eol.txt 7 bytes 9ed40b442508; Отчёт за год.md 11 bytes 3fbaad4908c3; data.bin 6 bytes ed0dc4f9f687; link 10 bytes 264c720cdb5d; … 7 lines | 0.6 | 35.8 |
| рабочий файл в виде git (фильтры, autocrlf) | то же, что git hash-object --path | да | crlf-auto.txt 879de50b9a967adae6ab5fe536d4ef6e0af21bb1; eol.crlf 422c2b7ab3b3c668038da977e4e93a5fc623169c; no-eol.txt 9ed40b44250875c2c4532588b014ab45a1799a0f; Отчёт за год.md 3fbaad4908c3584626fa7619773da7000cfc54f7; data.bin ed0dc4f9f687c5b140489c820bb336efd194b462; staged.txt bf589be5086e19c187c4… | 0.7 | 27.6 |
| лог | --topo-order от HEAD, весь (3003 коммита, слияния, неверные даты) | да | 4f6c82e4ae418cf27421aa1999917998a2769abf 5ac995cefbdd6e1e1578531f89a004c0684c53ba 8b25f1cdc977c41273f7d927ba34895bc449c495; 8b25f1cdc977c41273f7d927ba34895bc449c495 6209bd605dd64ff0f795397b276cb5552cb7f435; 6209bd605dd64ff0f795397b276cb5552cb7f435 088a8f5086b07bb369f69f536b5833bf8e0a90a2; 088a8f5086… | 41.3 | 16.8 |
| лог | --topo-order, первые 1000 | да | 4f6c82e4ae418cf27421aa1999917998a2769abf 5ac995cefbdd6e1e1578531f89a004c0684c53ba 8b25f1cdc977c41273f7d927ba34895bc449c495; 8b25f1cdc977c41273f7d927ba34895bc449c495 6209bd605dd64ff0f795397b276cb5552cb7f435; 6209bd605dd64ff0f795397b276cb5552cb7f435 088a8f5086b07bb369f69f536b5833bf8e0a90a2; 088a8f5086… | 30.6 | 15.4 |
| лог | --date-order от HEAD | да | 4f6c82e4ae418cf27421aa1999917998a2769abf 5ac995cefbdd6e1e1578531f89a004c0684c53ba 8b25f1cdc977c41273f7d927ba34895bc449c495; 5ac995cefbdd6e1e1578531f89a004c0684c53ba ff8b3288693aa4e306fa984ab1d787eb15457fcf; ff8b3288693aa4e306fa984ab1d787eb15457fcf 3a10319209ce47ef44c61ce25c5a1d799fee82fd; 3a10319209… | 41.9 | 17.3 |
| лог | по времени коммита (порядок git log по умолчанию) | да | 4f6c82e4ae418cf27421aa1999917998a2769abf 5ac995cefbdd6e1e1578531f89a004c0684c53ba 8b25f1cdc977c41273f7d927ba34895bc449c495; 5ac995cefbdd6e1e1578531f89a004c0684c53ba ff8b3288693aa4e306fa984ab1d787eb15457fcf; ff8b3288693aa4e306fa984ab1d787eb15457fcf 3a10319209ce47ef44c61ce25c5a1d799fee82fd; 3a10319209… | 13.3 | 18.8 |
| лог | --topo-order --branches --tags --remotes HEAD | да | 4f6c82e4ae418cf27421aa1999917998a2769abf 5ac995cefbdd6e1e1578531f89a004c0684c53ba 8b25f1cdc977c41273f7d927ba34895bc449c495; 8b25f1cdc977c41273f7d927ba34895bc449c495 6209bd605dd64ff0f795397b276cb5552cb7f435; 6209bd605dd64ff0f795397b276cb5552cb7f435 088a8f5086b07bb369f69f536b5833bf8e0a90a2; 088a8f5086… | 42.4 | 18.3 |
| лог | фильтр по ветке (refs/heads/feature/0003-item) | да | 50bf011fe35884550f25ba1deeaab4ec33c56bcb a60ea9e95fa9cc3af2770f4a93da18673980b1b7; a60ea9e95fa9cc3af2770f4a93da18673980b1b7 44f297106f8d6246a1a033e7ad6a5b29a854b2fc; 44f297106f8d6246a1a033e7ad6a5b29a854b2fc 6ab532e570d36df056e74e7bdcf3ee5b2324704a; 6ab532e570d36df056e74e7bdcf3ee5b2324704a 5129ad35f4… | 1.3 | 6.2 |
| лог | фильтр по автору «Елена» (кириллица) | да | ff8b3288693aa4e306fa984ab1d787eb15457fcf; 11f337606e830b2aabbed7f598fc071f3bd9c769; 7d470b2e0b2e32946d26cd904a37d4e1317137ed; f8ba269a18f210b4fc749ed4557fa5ec0c8d5d49; e32ea68b8f4781a5b33385e1ec5737a7c56420bd; 97a97c38d738e40818c8eb52fbff8d429eaf8a08; … 120 lines | 46.9 | 21.1 |
| лог | фильтр по автору (почта, ветка feature) | да | b8e3b68f0acd97afb8b9ba7087a538cb176ad2cf; c70b0a80590ef768b44852b5dc9dc13abc908bc7; 01f93cc674c0ad1098f70e1d2bcd852d7586b2b7; 61323358fda51f6f11cad12e6be80d4769d95346 | 1.3 | 13.1 |
| лог | --topo-order с commit-graph | да | 4f6c82e4ae418cf27421aa1999917998a2769abf 5ac995cefbdd6e1e1578531f89a004c0684c53ba 8b25f1cdc977c41273f7d927ba34895bc449c495; 8b25f1cdc977c41273f7d927ba34895bc449c495 6209bd605dd64ff0f795397b276cb5552cb7f435; 6209bd605dd64ff0f795397b276cb5552cb7f435 088a8f5086b07bb369f69f536b5833bf8e0a90a2; 088a8f5086… | 2.0 | 8.2 |
| лог | --date-order с commit-graph | да | 4f6c82e4ae418cf27421aa1999917998a2769abf 5ac995cefbdd6e1e1578531f89a004c0684c53ba 8b25f1cdc977c41273f7d927ba34895bc449c495; 5ac995cefbdd6e1e1578531f89a004c0684c53ba ff8b3288693aa4e306fa984ab1d787eb15457fcf; ff8b3288693aa4e306fa984ab1d787eb15457fcf 3a10319209ce47ef44c61ce25c5a1d799fee82fd; 3a10319209… | 2.0 | 8.2 |
| ветка, upstream, впереди/позади | впереди/позади main и refs/heads/feature/0003-item (через commit-graph) | да | 2921 0 | 0.8 | 6.1 |
| изменения коммита | правка, добавление, удаление, переименование точное и с правкой, кириллица, файл → ссылка (без порядка) | да | A новый файл.md; D src/main.ts; M a.txt; R b.txt ← renamed b.txt; R long.txt ← long-moved.txt; T type.txt | 1.5 | 5.4 |
| изменения коммита | первый коммит | да | A a.txt; A b.txt; A src/main.ts | 1.0 | 5.1 |
| изменения коммита | слияние (против первого родителя) | да | A side.txt | 0.7 | 5.0 |
| изменения коммита | 300 коммитов сгенерированного репозитория | да | M src/pkg000/module-013.ts; M src/pkg000/module-014.ts; M src/pkg000/module-036.ts; M src/pkg002/module-014.ts; M src/core/long-history.ts; M src/pkg001/module-043.ts; … 600 lines | 26.9 | 1668.3 |
| blame | переименование, слияние, gix с rewrites | да | 59e2de0c279a2a769aab7ee821c57f9b6957ab1e; 59e2de0c279a2a769aab7ee821c57f9b6957ab1e; a4b6651f08ae58859cf83ab581da8fd328b872b9; 59e2de0c279a2a769aab7ee821c57f9b6957ab1e; 59e2de0c279a2a769aab7ee821c57f9b6957ab1e; 59e2de0c279a2a769aab7ee821c57f9b6957ab1e; … 20 lines | 2.7 | 7.0 |
| blame | то же, gix без rewrites (по умолчанию в gix): ожидаемо расходится | **нет** | only gix: e5cd35a22f72f8a1db3e698128ea2e5e2a742f74; e5cd35a22f72f8a1db3e698128ea2e5e2a742f74; e5cd35a22f72f8a1db3e698128ea2e5e2a742f74; e5cd35a22f72f8a1db3e698128ea2e5e2a742f74; e5cd35a22f72f8a1db3e698128ea2e5e2a742f74; e5cd35a22f72f8a1db3e698128ea2e5e2a742f74; … 18 lines; only git: 59e2de0c279a2a769aab7ee821c57f9b6957ab1e; 59e2de0c279a2a769aab7ee821c57f9b6957ab1e; a4b6651f08ae58859cf83ab581da8fd328b872b9; 59e2de0c279a2a769aab7ee821c57f9b6957ab1e; 59e2de0c279a2a769aab7ee821c57f9b6957ab1e; 59e2de0c279a2a769aab7ee821c57f9b6957ab1e; … 18 lines | 2.4 | 7.5 |
| blame | CRLF и кириллица в имени | да | 442a4328697c7943c95044a8d1547ecd2bad691b; 79c09039389c876a82f79899c2d8fe9650dec687; 442a4328697c7943c95044a8d1547ecd2bad691b; 442a4328697c7943c95044a8d1547ecd2bad691b; 79c09039389c876a82f79899c2d8fe9650dec687 | 2.4 | 13.2 |
| blame | long-history.ts сгенерированного репозитория | да | 61323358fda51f6f11cad12e6be80d4769d95346; 61323358fda51f6f11cad12e6be80d4769d95346; 61323358fda51f6f11cad12e6be80d4769d95346; 85d4e19f6a64877fa43befc0a197885f6615e25e; f18d44b5d2519bc2d5eedec89911ef179a590c07; 962370e49a18f13a6d1be324a91c8e75ccc1f48b; … 374 lines | 39.4 | 28.9 |
| stash | три записи, кириллица, -u | да | f5c2ec18281afdd549c50f404b41fde77d116238 On main: with untracked; f9f330d4c98f04e1eae9b29c9557e3772935dc77 On main: с сообщением; 9a277db4276ab838e833c4c2a2f15b549998d518 WIP on main: a3d1eee base | 0.6 | 10.7 |
| stash | нет записей | да |  | 0.3 | 4.5 |
| идёт операция | merge с конфликтом | да | merge | 0.3 | 5.9 |
| идёт операция | после merge --abort | да | none | 0.4 | 5.9 |
| идёт операция | rebase с конфликтом | да | rebase | 0.3 | 6.4 |
| идёт операция | cherry-pick с конфликтом | да | cherry-pick | 0.3 | 5.9 |
| идёт операция | revert с конфликтом | да | revert | 0.3 | 6.5 |

63 cases, 1 differ
