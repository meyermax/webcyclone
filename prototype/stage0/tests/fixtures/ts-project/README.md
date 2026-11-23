# ts-project

Test project for the stage 0 LSP step (NAV-2, NAV-3). Used by the tests in
`prototype/stage0/src/lsp/` and for the manual check in the window.

The sources deliberately mix ASCII, Cyrillic and emoji on the same lines:
the language server counts columns in UTF-16 code units, the editor in bytes
and in characters, and the difference shows only on such text. Do not
reformat the files: several tests look for exact line contents.
