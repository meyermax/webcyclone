# -*- coding: utf-8 -*-
import sys
kind, n, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
body = {
    "sum": "1" + "+1" * n,
    "not": "!" * n + "0",
    "ternary": "a ? 1 : " * n + "0",
    "member": "a" + ".b" * n,
    "arrow": "() => " * n + "0",
    "assign": "a = " * n + "0",
}[kind]
open(out, "w").write("let a: any = {};\nexport const x = " + body + ";\n")
