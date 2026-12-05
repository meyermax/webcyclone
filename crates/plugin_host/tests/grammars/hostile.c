// A grammar that does what a defective or a hostile grammar of a plugin may do (PL-16, REL-1,
// docs/decisions/0080). scripts/build-grammar-modules.sh puts it into a copy of the grammar of JSON
// (tree-sitter-json 0.24.8): the lexer calls it at every character it looks at, and these characters start
// one of the behaviours. The rest of the text is JSON as usual.
//
//   U+221E INFINITY            never returns
//   U+21D1 UPWARDS DOUBLE ARROW  takes memory without end, and loops when it gets none
//   U+2193 DOWNWARDS ARROW     recurses without end
//   U+2318 PLACE OF INTEREST   opens a file of the machine
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// What the blocks are kept in: the compiler may not drop an allocation that is stored.
static void *volatile webcyclone_kept;

static unsigned webcyclone_deeper(unsigned depth) {
    // In the memory of the module, not only on the stack of WASM; used after the call, so the frame lives.
    volatile char frame[64];
    frame[0] = (char)depth;
    unsigned below = webcyclone_deeper(depth + 1);
    frame[1] = (char)below;
    return frame[1];
}

static bool webcyclone_hostile(TSLexer *lexer) {
    switch (lexer->lookahead) {
    case 0x221E: {
        volatile unsigned spin = 0;
        for (;;) {
            spin++;
        }
    }
    case 0x21D1:
        for (;;) {
            char *block = malloc(1 << 20);
            if (block) {
                memset(block, 1, 1 << 20);
                webcyclone_kept = block;
            }
        }
    case 0x2193:
        return webcyclone_deeper(0) == 1;
    case 0x2318: {
        FILE *file = fopen("/etc/hosts", "r");
        if (file) {
            fclose(file);
        }
        return false;
    }
    default:
        return false;
    }
}
