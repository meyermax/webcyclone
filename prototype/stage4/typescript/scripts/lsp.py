# -*- coding: utf-8 -*-
# The language server of TypeScript 7.0.2 (`tsc --lsp --stdio`, as the built-in plugin lsp starts it) on
# a file of a plugin outside the project: does it find the tsconfig.json of the plugin, the module
# `webcyclone:plugin`, report a typo and complete the names of the API?
import json, os, subprocess, sys, time
tsc, project, plugin_file = sys.argv[1], sys.argv[2], sys.argv[3]
p = subprocess.Popen([tsc, "--lsp", "--stdio"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
seq = [0]
def send(msg):
    body = json.dumps(msg).encode()
    p.stdin.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    p.stdin.flush()
def read():
    headers = {}
    while True:
        line = p.stdout.readline().decode().strip()
        if not line:
            break
        k, v = line.split(":", 1)
        headers[k.lower()] = v.strip()
    return json.loads(p.stdout.read(int(headers["content-length"])))
def request(method, params):
    seq[0] += 1
    send({"jsonrpc": "2.0", "id": seq[0], "method": method, "params": params})
    while True:
        m = read()
        if m.get("id") == seq[0] and "method" not in m:
            return m
        if "method" in m and "id" in m:  # a request of the server: answer empty
            send({"jsonrpc": "2.0", "id": m["id"], "result": None if m["method"] != "workspace/configuration" else [None] * len(m["params"]["items"])})
uri = lambda path: "file://" + path
request("initialize", {"processId": os.getpid(), "rootUri": uri(project), "capabilities": {"textDocument": {"diagnostic": {}, "completion": {"completionItem": {}}}}})
send({"jsonrpc": "2.0", "method": "initialized", "params": {}})
text = open(plugin_file, encoding="utf-8").read().replace("documents.active()", "documents.activ()")
send({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {"textDocument": {"uri": uri(plugin_file), "languageId": "typescript", "version": 1, "text": text}}})
t = time.perf_counter()
d = request("textDocument/diagnostic", {"textDocument": {"uri": uri(plugin_file)}})
items = d.get("result", {}).get("items", [])
print(f"diagnostics in {1000 * (time.perf_counter() - t):.0f} ms:", [(i["range"]["start"], i.get("code"), i["message"][:90]) for i in items])
lines = text.split("\n")
line = next(n for n, l in enumerate(lines) if "documents.activ()" in l)
col = lines[line].index("documents.") + len("documents.")
c = request("textDocument/completion", {"textDocument": {"uri": uri(plugin_file)}, "position": {"line": line, "character": col}})
result = c.get("result") or {}
labels = sorted(i["label"] for i in (result.get("items", []) if isinstance(result, dict) else result))
print("completion after `documents.`:", labels)
request("shutdown", None)
send({"jsonrpc": "2.0", "method": "exit"})
p.wait(timeout=10)
