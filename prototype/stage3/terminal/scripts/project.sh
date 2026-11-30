#!/bin/sh
# Makes the temporary project of the scenario: sh scripts/project.sh <directory>
set -eu
dir=$1
mkdir -p "$dir/src" "$dir/lib" "$dir/sub/dir"
cd "$dir"
printf 'export const a = 1;\nexport const b = 2;\nconst c: number = "x";\nexport { c };\n' > src/app.ts
printf 'import { a } from "./app";\ntest("a", () => {\n  expect(a).toBe(1);\n    expect(a).toBe(2);\n});\n' > src/sum.test.ts
printf 'module.exports = 1;\nconst unused = 2; throw new Error("x");\n' > lib/x.js
i=1; : > long.txt; while [ $i -le 300 ]; do echo "line $i of a long file, Кириллица $i" >> long.txt; i=$((i+1)); done
cat > colors.sh <<'EOS'
printf '16 colors: '; for i in 0 1 2 3 4 5 6 7; do printf "\033[3${i}m■\033[9${i}m■"; done; printf '\033[0m  bg: '
for i in 0 1 2 3 4 5 6 7; do printf "\033[4${i}m  \033[10${i}m  "; done; printf '\033[0m\n'
printf '256: '; i=16; while [ $i -lt 232 ]; do printf "\033[48;5;${i}m \033[0m"; i=$((i+1)); if [ $(( (i-16) % 108 )) -eq 0 ]; then printf '\n     '; fi; done; printf '\n'
printf 'gray: '; i=232; while [ $i -lt 256 ]; do printf "\033[48;5;${i}m  "; i=$((i+1)); done; printf '\033[0m\n'
printf 'truecolor: '; i=0; while [ $i -lt 64 ]; do r=$((i*4)); printf "\033[48;2;${r};$((255-r));128m \033[0m"; i=$((i+1)); done; printf '\n'
printf '\033[1mbold\033[0m \033[3mitalic\033[0m \033[1;3mbold italic\033[0m \033[4munderline\033[0m \033[4:3mundercurl\033[0m \033[7minverse\033[0m \033[2mdim\033[0m \033[9mstrike\033[0m \033[8mhidden\033[0m end\n'
printf '\033[38;2;255;100;0mtruecolor text\033[0m \033[38;5;45m256 text\033[0m \033[1;31mbold red = bright\033[0m\n'
echo 'wide: 漢字かなカナ 한글 | emoji: 😀 🚀 👍🏽 👨‍👩‍👧 🇷🇺 | end'
echo 'кириллица: Съешь же ещё этих мягких французских булок | combining: é å ñ | end'
echo '┌──────┬──────┐'
echo '│ box  │ ═══  │'
echo '├──────┼──────┤'
echo '│ ░▒▓█ │ ╔═╗  │'
echo '└──────┴──────┘'
printf 'osc8: \033]8;;https://example.com/docs\033\\a hyperlink\033]8;;\033\\ end\n'
EOS
cat > links.sh <<'EOS'
echo 'tsc:    src/app.ts(3,7): error TS2322: Type "string" is not assignable to type "number".'
echo 'pretty: src/app.ts:3:7 - error TS2322: Type "string" is not assignable.'
echo 'jest:     at Object.<anonymous> (src/sum.test.ts:4:5)'
echo "node:   at Object.<anonymous> ($PWD/lib/x.js:2:9)"
echo '        at node:internal/main/run_main_module:28:49'
echo "$PWD/lib/x.js"
echo '  2:9  error  "unused" is assigned a value but never used  no-unused-vars'
echo 'url:    see https://example.com/a_(b)/c?x=1, then.'
EOS
