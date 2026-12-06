# -*- coding: utf-8 -*-
# Each mutation puts a mistake back into the code, runs the test that must catch it, restores the file with a new
# time of change. Run from prototype/stage5/channel:
# python3 -I scripts/mutations.py <a target directory outside the repository>
import os, shutil, subprocess, sys, tempfile

C, M = "webcyclone-stage5-control-probe", "webcyclone-stage5-bridge-rmcp-probe"
MUTATIONS = [
    ("control/src/paths.rs", "if peer_uid == own_uid {", "if true {", C, "socket", "sec1_a_peer_of_another_user_is_refused"),
    ("control/src/paths.rs", "if peer_uid == own_uid {", "if true {", C, "socket", "sec1_the_comparison_admits"),
    ("control/src/paths.rs", "if metadata.mode() & 0o077 != 0 {", "if false {", C, "socket", "sec1_the_directory_is_closed"),
    ("control/src/server.rs", "fs::Permissions::from_mode(0o600)", "fs::Permissions::from_mode(0o666)", C, "socket", "ag1_sec1_the_socket_is_named"),
    ("control/src/paths.rs", "        if is_alive(&socket) {", "        if true {", C, "socket", "rel1_a_socket_left_by_a_crashed"),
    ("control/src/server.rs", "            .compare_exchange(PENDING, RUNNING, Ordering::SeqCst, Ordering::SeqCst)\n            .is_ok()",
     "            .compare_exchange(PENDING, RUNNING, Ordering::SeqCst, Ordering::SeqCst)\n            .is_ok() || true", C, "main_thread", "ar4_a_call_the_main_thread_did_not_take_in_time"),
    ("control/src/server.rs", "            if let Some(handle) = handle {\n                handle.abort();", "            if let Some(handle) = handle {\n                let _ = &handle;", C, "main_thread", "ar4_a_request_cancelled_before_the_main_thread"),
    ("control/src/server.rs", "        if let End::Stop = end {", "        if false {", C, "main_thread", "rel1_quitting_answers"),
    ("control/src/server.rs", "!open.contains(&project)", "open.is_empty() && open.contains(&project)", C, "main_thread", "rel1_a_request_of_a_project_that_closes"),
    ("control/src/policy.rs", "if PERSON_ONLY_COMMANDS.contains(&command) {", "if false {", C, "faces", "ag5_no_face_runs"),
    ("control/src/policy.rs", "if safe_mode && method.kind == Kind::Act {", "if false {", C, "faces", "ag5_safe_mode"),
    ("control/src/mcp.rs", "(Some(version), _) if MODERN.contains(&version) => true,", "(Some(_), _) => true,", C, "faces", "ag1_u2_a_modern_client"),
    ("control/src/table.rs", "Which process this is:", "Which process is this:", C, "faces", "ag1_the_reference_page"),
    ("control/src/server.rs", "began.get_or_insert_with(Instant::now);", "let _ = Instant::now;", C, "messages", "rel1_a_slow_client"),
    ("control/src/server.rs", "if discarding || buffer.len() + piece.len() > limits.max_line {", "if false {", C, "messages", "rel1_a_message_over_the_limit"),
    ("control/src/server.rs", ">= shared.limits.max_connections", ">= usize::MAX", C, "messages", "rel1_a_thousand_connections"),
    ("control/src/server.rs", "if size > method.max_output {", "if false {", C, "messages", "rel1_an_answer_over_the_limit"),
    ("control/src/table.rs", "params @ Value::Object(_) => params,", "params @ (Value::Object(_) | Value::Array(_)) => params,", C, "messages", "ag6_an_unknown_method_and_wrong_params"),
    ("bridge-rmcp/src/main.rs", "Arc::new(AtomicBool::new(context.ct.is_cancelled()))", "Arc::new(AtomicBool::new(false))", M, "u1", "ag1_u1_a_call_cancelled_together"),
]
env = dict(os.environ, CARGO_TARGET_DIR=sys.argv[1])
for path, old, new, package, test, name in MUTATIONS:
    text = open(path, encoding="utf-8").read()
    assert text.count(old) >= 1, (path, old)
    backup = tempfile.mktemp()
    shutil.copyfile(path, backup)
    if "seen.load" in old or "AtomicBool::new(false)" in new:
        text = text.replace("if seen.load(Ordering::SeqCst) {", "if false {")
    open(path, "w", encoding="utf-8").write(text.replace(old, new, 1))
    try:
        run = subprocess.run(["cargo", "test", "-q", "-p", package, "--test", test, name], capture_output=True, text=True, env=env, timeout=300)
        out = run.stdout + run.stderr
        failed = run.returncode != 0 and "test result: FAILED" in out
        why = next((line.strip() for line in out.splitlines() if "panicked at" in line or line.startswith("assertion") or "left:" in line), "")
        message = [line.strip() for line in out.splitlines() if line.strip() and not line.startswith(("running", "test result", "failures", "----", "note:", "error: test failed", "thread '")) and "panicked" not in line][:2]
        print(f"{'CAUGHT' if failed else 'MISSED'}  {name}  [{path}: {old.strip()[:40]!r} -> {new.strip()[:30]!r}]  {' | '.join(message)[:220]}", flush=True)
    finally:
        shutil.copyfile(backup, path)
        os.utime(path)
