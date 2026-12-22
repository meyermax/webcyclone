# CodeEditor: syntax colours stop after about 30 000 lines until something else commits

Draft of an issue for <https://github.com/anomalyco/rune>, not sent. Revision: `3ed4d2b45efce6b40c8e495059f2f972b6cf31e1`,
crate `rune-kit-core`. The change: `third_party/patches/0003-color-on-while-nothing-else-happens.patch`.

## Problem

While a syntax session is pending, `CodeEditor` mounts an inert element `syntax-tick-{rev}-{seq}`; its `on_layout_any`
causes the commit in which the next 4096 lines are lexed. The runtime counts commits that only layout feedback has
caused (`rune-el`, `runtime/layout_read.rs`, `ECHOES = 4`) and goes `Quiet` after four in a row: `on_layout` is not
called any more until something else commits or a scroll moves. `tx.wake_after_key(.., ZERO)` in the same handler wakes
`poll` only, which is no commit.

So the steps stop at `syntax-tick-…-8`, about 30 000 lines, in an idle window, and go on for a few more steps after every
key press or scroll.

## Reproduction

`Runtime` with a `CodeEditor` of 100 000 lines of TypeScript, 200 calls of `rt.frame(1.0 / 60.0)`, no input. The key of the
tick stays `syntax-tick-…-8`. Expected: the ticks go to 25 and the element goes away.

## Proposed change

Every third step asks for the commit through a read, which the runtime counts as a change of its own:

```rust
.on_layout_any(move |_, tx| {
    tx.instant();
    if step_seq.is_multiple_of(3) {
        tx.read_layout_erased("", |_, _, tx| {
            tx.instant();
            tx.local_only();
        });
    }
    tx.wake_after_key(wake_key, std::time::Duration::ZERO);
})
```

`step_seq` starts again at 1 with every revision of the text (`EditorSyntaxMeta::next_tick`), so somebody who types gets
no such read: the commit of a read is not merged with the one of a key, and with a read at every step a key pressed
while the lexer worked built the view twice.

It is still one step in a frame. A call that says it plainly ("commit again in the next frame, together with whatever
else commits") would be better, if the authors want to add one to `Tx`: we have not found any.

Our test: `crates/ui/src/rune_copy.rs`, `ed1_rs11_a_large_file_is_colored_while_nothing_else_happens`.
