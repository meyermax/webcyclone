# Запись системным git: вызовы и ответы

git version 2.50.1, OpenSSH_10.0p2, LibreSSL 3.3.6; окружение каждого вызова — функция ni в scripts/writes.sh

## Коммит

### 1. Коммит выбранного файла, сообщение из stdin, без индекса (--only): в коммит идёт b.txt из рабочего каталога, a.txt остаётся в индексе

```
$ sh -c printf "Сообщение с кириллицей

#123 — строка с решёткой
" | env GIT_TERMINAL_PROMPT=0 GIT_EDITOR=true LC_ALL=C git commit -q -F - --only -- b.txt && git show --stat --format="%s%n%b" HEAD && git diff --cached --name-only
1> Сообщение с кириллицей
1> #123 — строка с решёткой
1> 
1> 
1>  b.txt | 2 +-
1>  1 file changed, 1 insertion(+), 1 deletion(-)
1> a.txt
exit 0
```

### 2. Новый неотслеживаемый файл в --only без add

```
$ ni commit -q -F /dev/null --only -- new.txt
2> error: pathspec 'new.txt' did not match any file(s) known to git
exit 1
```

### 3. Пустое сообщение

```
$ sh -c printf "   
" | git commit -q -F - --only -- a.txt
2> Aborting commit due to empty commit message.
exit 1
```

### 4. Хук pre-commit отклонил коммит (a.txt в индексе)

```
$ sh -c git diff --cached --name-only; printf "msg
" | LC_ALL=C GIT_EDITOR=true git commit -F -
1> a.txt
2> lint: 2 errors in a.txt
exit 1
```

### 5. Хук commit-msg отклонил сообщение

```
$ sh -c printf "no ticket
" | LC_ALL=C GIT_EDITOR=true git commit -F -
2> commit-msg: the message must start with a ticket like ABC-1
exit 1
```

### 6. Индекс занят другим git (index.lock)

```
$ sh -c printf "msg
" | LC_ALL=C git commit -q -F -
2> fatal: Unable to create '<root>/commit/.git/index.lock': File exists.
2> Another git process seems to be running in this repository, e.g.
2> an editor opened by 'git commit'. Please make sure all processes
2> are terminated then try again. If it still fails, a git process
2> may have crashed in this repository earlier:
2> remove the file manually to continue.
exit 128
```

### 7. Нечего коммитить

```
$ sh -c printf "msg
" | LC_ALL=C git commit -q -F -
1> On branch main
1> nothing to commit, working tree clean
exit 1
```

Частичный коммит, не трогающий чужой индекс (вариант C): временный индекс из HEAD, в него фрагмент, коммит им, потом запись этого пути в настоящем индексе приводится к HEAD.

### 8. GIT_INDEX_FILE: коммит одного фрагмента c.txt, b.txt пользователя остаётся в индексе

```
$ sh -c 
    tmp=$(mktemp "$PWD/.git/probe-index.XXXXXX")
    GIT_INDEX_FILE=$tmp git read-tree HEAD &&
    git diff --no-color --no-ext-diff -- c.txt | awk "/^@@/{n++} n<2" | GIT_INDEX_FILE=$tmp git apply --cached - &&
    printf "one fragment
" | GIT_INDEX_FILE=$tmp LC_ALL=C git commit -q -F - &&
    git reset -q -- c.txt && rm -f "$tmp" &&
    git show --format=%s --stat HEAD && echo "-- index against HEAD:" && git diff --cached --name-status && echo "-- worktree against index:" && git diff --name-status
1> one fragment
1> 
1>  c.txt | 2 +-
1>  1 file changed, 1 insertion(+), 1 deletion(-)
1> -- index against HEAD:
1> M	b.txt
1> -- worktree against index:
1> M	c.txt
exit 0
```

## Ветки

### 9. Создать и переключиться

```
$ ni switch -c feature
2> Switched to a new branch 'feature'
exit 0
```

### 10. Создать ветку в другом месте, не переключаясь

```
$ ni branch from-base HEAD~1
exit 0
```

### 11. Удалить невлитую ветку (-d)

```
$ ni branch -d feature
2> error: the branch 'feature' is not fully merged
2> hint: If you are sure you want to delete it, run 'git branch -D feature'
2> hint: Disable this message with "git config set advice.forceDeleteBranch false"
exit 1
```

### 12. Удалить невлитую ветку (-D)

```
$ ni branch -D feature
1> Deleted branch feature (was 2bae31d).
exit 0
```

### 13. Удалить текущую ветку

```
$ ni branch -d main
2> error: cannot delete branch 'main' used by worktree at '<root>/branches'
exit 1
```

### 14. Переключиться при локальных изменениях, которые помешают

```
$ ni switch other
2> error: Your local changes to the following files would be overwritten by checkout:
2> 	a.txt
2> Please commit your changes or stash them before you switch branches.
2> Aborting
exit 1
```

### 15. Переключиться, перенеся изменения (--merge)

```
$ ni switch --merge other
1> M	a.txt
2> Switched to branch 'other'
exit 0
```

## Merge и rebase с конфликтом

### 16. merge с конфликтом

```
$ ni merge --no-edit other
1> Auto-merging a.txt
1> CONFLICT (content): Merge conflict in a.txt
1> Automatic merge failed; fix conflicts and then commit the result.
exit 1
```

### 17. Состояние: файлы и статус

```
$ sh -c ls .git | grep -E "MERGE|REBASE|CHERRY|REVERT|rebase"; git status --porcelain=v2 --branch
1> AUTO_MERGE
1> MERGE_HEAD
1> MERGE_MODE
1> MERGE_MSG
1> # branch.oid 087dbef454e75d642bf0fb27eaf74f996ce76a9a
1> # branch.head main
1> u UU N... 100644 100644 100644 100644 4cb29ea38f70d7c61b2a3a25b02e3bdf44905402 6302ac45e954366982ea1a2e349e2b158a4bb247 54a85b96bbe438a3513195dc4cc75cf7287b319c a.txt
exit 0
```

### 18. Продолжить, пока конфликт не разрешён

```
$ ni commit --no-edit
1> U	a.txt
2> error: Committing is not possible because you have unmerged files.
2> hint: Fix them up in the work tree, and then use 'git add/rm <file>'
2> hint: as appropriate to mark resolution and make a commit.
2> fatal: Exiting because of an unresolved conflict.
exit 128
```

### 19. Разрешить и продолжить: add и merge --continue

```
$ sh -c git add a.txt && env GIT_EDITOR=true LC_ALL=C git merge --continue && git log --oneline --graph -3
1> [main 0b9f95f] Merge branch 'other'
1> *   0b9f95f Merge branch 'other'
1> |\  
1> | * 847d21b theirs
1> * | 087dbef ours
1> |/  
exit 0
```

### 20. Прервать merge

```
$ sh -c LC_ALL=C git merge --abort && git status --porcelain=v2 && ls .git | grep MERGE; true
exit 0
```

### 21. merge при незакоммиченных изменениях того же файла

```
$ ni merge --no-edit other
2> error: Your local changes to the following files would be overwritten by merge:
2> 	a.txt
2> Please commit your changes or stash them before you merge.
2> Aborting
2> Merge with strategy ort failed.
exit 2
```

### 22. rebase с конфликтом

```
$ ni rebase other
1> Auto-merging a.txt
1> CONFLICT (content): Merge conflict in a.txt
2> Rebasing (1/1)⏎
2> error: could not apply b545710... ours
2> hint: Resolve all conflicts manually, mark them as resolved with
2> hint: "git add/rm <conflicted_files>", then run "git rebase --continue".
2> hint: You can instead skip this commit: run "git rebase --skip".
2> hint: To abort and get back to the state before "git rebase", run "git rebase --abort".
2> hint: Disable this message with "git config set advice.mergeConflict false"
2> Could not apply b545710... # ours
exit 1
```

### 23. Состояние rebase

```
$ sh -c ls .git | grep -E "rebase|REBASE"; cat .git/rebase-merge/head-name .git/rebase-merge/msgnum .git/rebase-merge/end 2>/dev/null; git status --porcelain=v2 --branch
1> REBASE_HEAD
1> rebase-merge
1> refs/heads/main
1> 1
1> 1
1> # branch.oid 042febe39e0d24a20255353c105bb8849daecc01
1> # branch.head (detached)
1> u UU N... 100644 100644 100644 100644 4cb29ea38f70d7c61b2a3a25b02e3bdf44905402 54a85b96bbe438a3513195dc4cc75cf7287b319c 6302ac45e954366982ea1a2e349e2b158a4bb247 a.txt
exit 0
```

### 24. Разрешить и продолжить: add и rebase --continue

```
$ sh -c git add a.txt && env GIT_EDITOR=true LC_ALL=C git rebase --continue && git log --oneline -3
1> [detached HEAD b53e153] ours
1>  1 file changed, 1 insertion(+), 1 deletion(-)
1> b53e153 ours
1> 042febe theirs
1> 5f9fa1a base
2> Successfully rebased and updated refs/heads/main.
exit 0
```

### 25. Прервать rebase

```
$ sh -c LC_ALL=C git rebase --abort && git log --oneline -1 && ls .git | grep -i rebase; true
1> b545710 ours
exit 0
```

### 26. rebase при незакоммиченных изменениях

```
$ ni rebase other
2> error: cannot rebase: You have unstaged changes.
2> error: Please commit or stash them.
exit 1
```

## Stash

### 27. stash push с сообщением и неотслеживаемыми

```
$ ni stash push --include-untracked -m моя работа
1> Saved working directory and index state On main: моя работа
exit 0
```

### 28. stash push одного пути

```
$ ni stash push -m only b -- b.txt
1> Saved working directory and index state On main: only b
exit 0
```

### 29. Список

```
$ ni stash list --format=%H%x20%gd%x20%gs
1> ddc1f5dfeb52726be31a1609a51c212b16249f55 stash@{0} On main: only b
1> 7bb4b3028fd277d0c7c0196ba85c6a8fcd4ed3e7 stash@{1} On main: моя работа
exit 0
```

### 30. apply с конфликтом

```
$ ni stash apply stash@{1}
1> Auto-merging a.txt
1> CONFLICT (content): Merge conflict in a.txt
1> On branch main
1> Unmerged paths:
1>   (use "git restore --staged <file>..." to unstage)
1>   (use "git add <file>..." to mark resolution)
1> 	both modified:   a.txt
1> 
1> Untracked files:
1>   (use "git add <file>..." to include in what will be committed)
1> 	u.txt
1> 
1> no changes added to commit (use "git add" and/or "git commit -a")
exit 1
```

### 31. Изменения записи (против первого родителя)

```
$ ni stash show --name-status --include-untracked stash@{1}
1> M	a.txt
1> A	u.txt
exit 0
```

### 32. drop

```
$ ni stash drop stash@{0}
1> Dropped stash@{0} (ddc1f5dfeb52726be31a1609a51c212b16249f55)
exit 0
```

### 33. pop последней

```
$ ni stash pop
1> Auto-merging a.txt
1> CONFLICT (content): Merge conflict in a.txt
1> On branch main
1> Unmerged paths:
1>   (use "git restore --staged <file>..." to unstage)
1>   (use "git add <file>..." to mark resolution)
1> 	both modified:   a.txt
1> 
1> Untracked files:
1>   (use "git add <file>..." to include in what will be committed)
1> 	u.txt
1> 
1> no changes added to commit (use "git add" and/or "git commit -a")
1> The stash entry is kept in case you need it again.
exit 1
```

## Push, fetch, pull на локальном голом репозитории

### 34. push новой ветки с upstream

```
$ ni push --porcelain --progress -u origin HEAD
1> To <root>/origin.git
1> *	HEAD:refs/heads/new-branch	[new branch]
1> branch 'new-branch' set up to track 'origin/new-branch'.
1> Done
2> Enumerating objects: 4, done.
2> Counting objects:  25% (1/4)⏎
2> Counting objects:  50% (2/4)⏎
2> Counting objects:  75% (3/4)⏎
2> Counting objects: 100% (4/4)⏎
2> Counting objects: 100% (4/4), done.
2> Delta compression using up to 12 threads
2> Compressing objects:  50% (1/2)⏎
2> Compressing objects: 100% (2/2)⏎
2> Compressing objects: 100% (2/2), done.
2> Writing objects:  33% (1/3)⏎
2> Writing objects:  66% (2/3)⏎
2> Writing objects: 100% (3/3)⏎
2> Writing objects: 100% (3/3), 332 bytes | 332.00 KiB/s, done.
2> Total 3 (delta 0), reused 0 (delta 0), pack-reused 0 (from 0)
exit 0
```

### 35. upstream после push

```
$ ni rev-parse --abbrev-ref --symbolic-full-name @{u}
1> origin/new-branch
exit 0
```

### 36. push отклонён: на сервере есть новые коммиты (fetch first)

```
$ ni push --porcelain --progress origin main
1> To <root>/origin.git
1> !	refs/heads/main:refs/heads/main	[rejected] (fetch first)
1> Done
2> error: failed to push some refs to '<root>/origin.git'
2> hint: Updates were rejected because the remote contains work that you do not
2> hint: have locally. This is usually caused by another repository pushing to
2> hint: the same ref. If you want to integrate the remote changes, use
2> hint: 'git pull' before pushing again.
2> hint: See the 'Note about fast-forwards' in 'git push --help' for details.
exit 1
```

### 37. fetch с прогрессом и машинным выводом

```
$ ni fetch --porcelain --progress --prune origin
1>   ca240687520743fe84b86c5f2eea350626542356 43dcadb78b79b1ce2db74ac311715762186bda65 refs/remotes/origin/main
2> remote: Enumerating objects: 4, done.        
2> remote: Counting objects:  25% (1/4)        ⏎
2> remote: Counting objects:  50% (2/4)        ⏎
2> remote: Counting objects:  75% (3/4)        ⏎
2> remote: Counting objects: 100% (4/4)        ⏎
2> remote: Counting objects: 100% (4/4), done.        
2> remote: Compressing objects:  50% (1/2)        ⏎
2> remote: Compressing objects: 100% (2/2)        ⏎
2> remote: Compressing objects: 100% (2/2), done.        
2> remote: Total 3 (delta 1), reused 0 (delta 0), pack-reused 0 (from 0)        
exit 0
```

### 38. push отклонён: non-fast-forward (после fetch)

```
$ ni push --porcelain origin main
1> To <root>/origin.git
1> !	refs/heads/main:refs/heads/main	[rejected] (non-fast-forward)
1> Done
2> error: failed to push some refs to '<root>/origin.git'
2> hint: Updates were rejected because the tip of your current branch is behind
2> hint: its remote counterpart. If you want to integrate the remote changes,
2> hint: use 'git pull' before pushing again.
2> hint: See the 'Note about fast-forwards' in 'git push --help' for details.
exit 1
```

### 39. pull без настройки pull.rebase при расхождении

```
$ ni pull --no-edit
2> hint: You have divergent branches and need to specify how to reconcile them.
2> hint: You can do so by running one of the following commands sometime before
2> hint: your next pull:
2> hint:
2> hint:   git config pull.rebase false  # merge
2> hint:   git config pull.rebase true   # rebase
2> hint:   git config pull.ff only       # fast-forward only
2> hint:
2> hint: You can replace "git config" with "git config --global" to set a default
2> hint: preference for all repositories. You can also pass --rebase, --no-rebase,
2> hint: or --ff-only on the command line to override the configured default per
2> hint: invocation.
2> fatal: Need to specify how to reconcile divergent branches.
exit 128
```

### 40. pull --ff-only при расхождении

```
$ ni pull --ff-only
2> hint: Diverging branches can't be fast-forwarded, you need to either:
2> hint:
2> hint: 	git merge --no-ff
2> hint:
2> hint: or:
2> hint:
2> hint: 	git rebase
2> hint:
2> hint: Disable this message with "git config set advice.diverging false"
2> fatal: Not possible to fast-forward, aborting.
exit 128
```

### 41. pull --no-rebase (merge)

```
$ ni pull --no-rebase --no-edit
1> Merge made by the 'ort' strategy.
1>  theirs.txt | 1 +
1>  1 file changed, 1 insertion(+)
1>  create mode 100644 theirs.txt
exit 0
```

### 42. push после merge

```
$ ni push --porcelain origin main
1> To <root>/origin.git
1>  	refs/heads/main:refs/heads/main	43dcadb..41a5264
1> Done
exit 0
```

### 43. push отклонён хуком сервера (pre-receive)

```
$ ni push --porcelain origin main
1> To <root>/origin.git
1> !	refs/heads/main:refs/heads/main	[remote rejected] (pre-receive hook declined)
1> Done
2> remote: policy: pushes to main are closed        
2> error: failed to push some refs to '<root>/origin.git'
exit 1
```

### 44. push в несуществующий репозиторий

```
$ ni push --porcelain /nonexistent/repo.git main
2> fatal: '/nonexistent/repo.git' does not appear to be a git repository
2> fatal: Could not read from remote repository.
2> Please make sure you have the correct access rights
2> and the repository exists.
exit 128
```

### 45. fetch из несуществующего репозитория

```
$ ni fetch /nonexistent/repo.git
2> fatal: '/nonexistent/repo.git' does not appear to be a git repository
2> fatal: Could not read from remote repository.
2> Please make sure you have the correct access rights
2> and the repository exists.
exit 128
```

### 46. pull --rebase с конфликтом

```
$ ni pull --rebase
1> Auto-merging c.txt
1> CONFLICT (content): Merge conflict in c.txt
2> From <root>/pull
2>    2f89b96..d6372e6  main       -> origin/main
2> Rebasing (1/1)⏎
2> error: could not apply 738d47d... b
2> hint: Resolve all conflicts manually, mark them as resolved with
2> hint: "git add/rm <conflicted_files>", then run "git rebase --continue".
2> hint: You can instead skip this commit: run "git rebase --skip".
2> hint: To abort and get back to the state before "git rebase", run "git rebase --abort".
2> hint: Disable this message with "git config set advice.mergeConflict false"
2> Could not apply 738d47d... # b
exit 1
```

### 47. Состояние после pull --rebase

```
$ sh -c ls .git | grep -iE "rebase|MERGE"; git status --porcelain=v2 | head -3
1> AUTO_MERGE
1> MERGE_MSG
1> REBASE_HEAD
1> rebase-merge
1> u UU N... 100644 100644 100644 100644 4cb29ea38f70d7c61b2a3a25b02e3bdf44905402 ffc9b01494ed3006dd55950d911ddfa4b6e560ff 30a00941ec763536d10401ee0d088fff1ad2d71b c.txt
exit 0
```

### 48. pull --no-rebase с конфликтом

```
$ ni pull --no-rebase --no-edit
1> Auto-merging c.txt
1> CONFLICT (content): Merge conflict in c.txt
1> Automatic merge failed; fix conflicts and then commit the result.
2> From <root>/pull
2>    2f89b96..d6372e6  main       -> origin/main
exit 1
```

### 49. Состояние после pull --no-rebase

```
$ sh -c ls .git | grep -iE "rebase|MERGE"; git status --porcelain=v2 | head -3
1> AUTO_MERGE
1> MERGE_HEAD
1> MERGE_MODE
1> MERGE_MSG
1> u UU N... 100644 100644 100644 100644 4cb29ea38f70d7c61b2a3a25b02e3bdf44905402 30a00941ec763536d10401ee0d088fff1ad2d71b ffc9b01494ed3006dd55950d911ddfa4b6e560ff c.txt
exit 0
```

## Прогресс

### 50. clone --progress --no-local: сырой поток ошибок (записи через возврат каретки, здесь ⏎)

```
$ ni clone --progress --no-local origin.git progress-clone
2> Cloning into 'progress-clone'...
2> remote: Enumerating objects: 2512, done.        
2> remote: Counting objects:   0% (1/2512)        ⏎
2> remote: Counting objects:   1% (26/2512)        ⏎
2> remote: Counting objects:   2% (51/2512)        ⏎
2> remote: Counting objects:   3% (76/2512)        ⏎
2> remote: Counting objects:   4% (101/2512)        ⏎
2> remote: Counting objects:   5% (126/2512)        ⏎
2> remote: Counting objects:   6% (151/2512)        ⏎
2> remote: Counting objects:   7% (176/2512)        ⏎
2> remote: Counting objects:   8% (201/2512)        ⏎
2> remote: Counting objects:   9% (227/2512)        ⏎
2> remote: Counting objects:  10% (252/2512)        ⏎
2> remote: Counting objects:  11% (277/2512)        ⏎
2> remote: Counting objects:  12% (302/2512)        ⏎
2> remote: Counting objects:  13% (327/2512)        ⏎
2> remote: Counting objects:  14% (352/2512)        ⏎
2> remote: Counting objects:  15% (377/2512)        ⏎
2> remote: Counting objects:  16% (402/2512)        ⏎
2> remote: Counting objects:  17% (428/2512)        ⏎
2> remote: Counting objects:  18% (453/2512)        ⏎
2> remote: Counting objects:  19% (478/2512)        ⏎
2> remote: Counting objects:  20% (503/2512)        ⏎
2> remote: Counting objects:  21% (528/2512)        ⏎
2> remote: Counting objects:  22% (553/2512)        ⏎
2> remote: Counting objects:  23% (578/2512)        ⏎
2> remote: Counting objects:  24% (603/2512)        ⏎
2> remote: Counting objects:  25% (628/2512)        ⏎
2> remote: Counting objects:  26% (654/2512)        ⏎
2> remote: Counting objects:  27% (679/2512)        ⏎
2> remote: Counting objects:  28% (704/2512)        ⏎
2> remote: Counting objects:  29% (729/2512)        ⏎
2> remote: Counting objects:  30% (754/2512)        ⏎
2> remote: Counting objects:  31% (779/2512)        ⏎
2> remote: Counting objects:  32% (804/2512)        ⏎
2> remote: Counting objects:  33% (829/2512)        ⏎
2> remote: Counting objects:  34% (855/2512)        ⏎
2> remote: Counting objects:  35% (880/2512)        ⏎
2> remote: Counting objects:  36% (905/2512)        ⏎
2> remote: Counting objects:  37% (930/2512)        ⏎
exit 0
```

## Язык сообщений

### 51. Переводы git на этой машине

```
$ sh -c ls "$(git --exec-path)/../../share/locale/ru/LC_MESSAGES/" 2>&1 | head -3; git version --build-options | head -12
1> git.mo
1> git version 2.50.1
1> cpu: arm64
1> no commit associated with this build
1> sizeof-long: 8
1> sizeof-size_t: 8
1> shell-path: /bin/sh
1> feature: fsmonitor--daemon
1> libcurl: 8.7.1
1> zlib: 1.2.12
1> SHA-1: SHA1_DC
1> SHA-256: SHA256_BLK
exit 0
```

### 52. LANG=ru_RU.UTF-8 без LC_ALL

```
$ env LANG=ru_RU.UTF-8 LC_ALL= LC_MESSAGES= git checkout nonexistent-branch
2> error: pathspec 'nonexistent-branch' did not match any file(s) known to git
exit 1
```

### 53. LANG=ru_RU.UTF-8 LC_ALL=C

```
$ env LANG=ru_RU.UTF-8 LC_ALL=C git checkout nonexistent-branch
2> error: pathspec 'nonexistent-branch' did not match any file(s) known to git
exit 1
```

### 54. LANG=ru_RU.UTF-8 LC_MESSAGES=C

```
$ env LANG=ru_RU.UTF-8 LC_ALL= LC_MESSAGES=C git checkout nonexistent-branch
2> error: pathspec 'nonexistent-branch' did not match any file(s) known to git
exit 1
```

### 55. Пути с кириллицей при LC_ALL=C, -z

```
$ sh -c echo x > "Отчёт.md" && LC_ALL=C git status --porcelain=v2 -z | tr " " "
"; rm "Отчёт.md"
1> ? Отчёт.md
exit 0
```

## Диффы для патча: настройки пользователя

### 56. git diff при diff.noprefix=true: нет a/ и b/

```
$ git diff --no-color
1> diff --git a.txt a.txt
1> index 4cb29ea..ddc897f 100644
1> --- a.txt
1> +++ a.txt
1> @@ -1,3 +1,3 @@
1>  one
1> -two
1> +TWO
1>  three
exit 0
```

### 57. git diff-files -p (сантехника): префиксы на месте

```
$ git diff-files -p --no-color
1> diff --git a/a.txt b/a.txt
1> index 4cb29ea..ddc897f 100644
1> --- a/a.txt
1> +++ b/a.txt
1> @@ -1,3 +1,3 @@
1>  one
1> -two
1> +TWO
1>  three
exit 0
```

### 58. git -c diff.noprefix=false diff

```
$ git -c diff.noprefix=false diff --no-color
1> diff --git a/a.txt b/a.txt
1> index 4cb29ea..ddc897f 100644
1> --- a/a.txt
1> +++ b/a.txt
1> @@ -1,3 +1,3 @@
1>  one
1> -two
1> +TWO
1>  three
exit 0
```

## Сеть без вопросов: https, ssh, парольная фраза

### 59. https, сервер просит пароль; окружение ni

```
$ ni ls-remote http://127.0.0.1:54651/repo.git
2> error: unable to read askpass response from '/usr/bin/false'
2> fatal: could not read Username for 'http://127.0.0.1:54651': terminal prompts disabled
exit 128
```

### 60. https, без GIT_TERMINAL_PROMPT и askpass, без терминала

```
$ env -u GIT_ASKPASS -u SSH_ASKPASS LC_ALL=C git ls-remote http://127.0.0.1:54651/repo.git
2> fatal: could not read Username for 'http://127.0.0.1:54651': Device not configured
exit 128
```

### 61. https под управляющим терминалом без GIT_TERMINAL_PROMPT и askpass: спрашивает имя (снят через 3 с)

```
$ python3 <probe>/scripts/tty.py 3 env -u GIT_ASKPASS -u SSH_ASKPASS LC_ALL=C git ls-remote http://127.0.0.1:54651/repo.git
1> tty> Username for 'http://127.0.0.1:54651': 
1> still waiting after 3.0 s: killed
exit 124
```

### 62. https под управляющим терминалом, окружение ni

```
$ python3 <probe>/scripts/tty.py 3 env GIT_TERMINAL_PROMPT=0 GIT_ASKPASS=/usr/bin/false LC_ALL=C git ls-remote http://127.0.0.1:54651/repo.git
1> tty> error: unable to read askpass response from '/usr/bin/false'
1> tty> fatal: could not read Username for 'http://127.0.0.1:54651': terminal prompts disabled
1> ended after 0.02 s
exit 128
```

### 63. ssh, порт закрыт

```
$ ni ls-remote ssh://git@127.0.0.1:1/repo.git
2> ssh: connect to host 127.0.0.1 port 1: Connection refused⏎
2> fatal: Could not read from remote repository.
2> Please make sure you have the correct access rights
2> and the repository exists.
exit 128
```

### 64. ssh, хоста нет

```
$ ni ls-remote ssh://git@nonexistent.invalid/repo.git
2> ssh: Could not resolve hostname nonexistent.invalid: nodename nor servname provided, or not known⏎
2> fatal: Could not read from remote repository.
2> Please make sure you have the correct access rights
2> and the repository exists.
exit 128
```

Парольная фраза: настоящего ssh-сервера нет, поэтому то же чтение пароля (read_passphrase OpenSSH) проверено на ssh-keygen -y, который расшифровывает ключ. Запуск под псевдотерминалом — scripts/tty.py: процесс с управляющим терминалом, как приложение, запущенное из терминала.

### 65. Без управляющего терминала (как из Finder), stdin /dev/null

```
$ env -u SSH_ASKPASS -u SSH_ASKPASS_REQUIRE ssh-keygen -y -f <root>/key
2> Enter passphrase for "<root>/key": Load key "<root>/key": incorrect passphrase supplied to decrypt private key⏎
exit 255
```

### 66. С управляющим терминалом, без SSH_ASKPASS: ждёт ввода (снят через 3 с)

```
$ python3 <probe>/scripts/tty.py 3 env -u SSH_ASKPASS -u SSH_ASKPASS_REQUIRE ssh-keygen -y -f <root>/key
1> tty> Enter passphrase for "<root>/key": 
1> still waiting after 3.0 s: killed
exit 124
```

### 67. С управляющим терминалом, SSH_ASKPASS=/usr/bin/false SSH_ASKPASS_REQUIRE=force

```
$ python3 <probe>/scripts/tty.py 3 env SSH_ASKPASS=/usr/bin/false SSH_ASKPASS_REQUIRE=force ssh-keygen -y -f <root>/key
1> tty> Load key "<root>/key": incorrect passphrase supplied to decrypt private key
1> ended after 0.01 s
exit 255
```

Конец.
