//! Review A of stage 6 (docs/plans/stage-6/review-a.md): what a source of a port reaches while it compiles beyond the
//! toolchain, the set and its own copy, and two builds of one plugin at once. On a real toolchain of Rust
//! (`WEBCYCLONE_TEST_RUST_TOOLCHAIN`), with the small set of these tests; without it SKIPPED.
//!
//! A test of a finding failed before its fix (docs/plans/stage-6/report-fix.md) and holds it now; the others hold what
//! was closed already.

use std::{os::fd::AsRawFd as _, thread, time::Duration};

use super::*;

/// The text a source puts into the module with `keep!`, and the messages of the build, as one text.
fn reached(built: &Built, text: &str) -> bool {
    module_has(built, text) || said(built).contains(text)
}

/// SEC-1, finding: a descriptor the process of the application holds without close-on-exec reaches `cargo` and the
/// compiler — `sandbox-exec`, `cargo` and `rustc` keep it open —, and the profile lets a source read it as
/// `/dev/fd/<n>` (`system.sb` allows the subpath `/dev/fd`): a file the sandbox refuses by its path is read through
/// it, into the module and into the messages an agent reads.
#[test]
fn sec1_review_a_a_build_reads_no_descriptor_the_application_holds() {
    let Some(toolchain) =
        toolchain("sec1_review_a_a_build_reads_no_descriptor_the_application_holds")
    else {
        return;
    };
    let fixture = Fixture::new("review-a-descriptor");
    let secret = fixture.dir.join("secret/person.rs");
    // By its path the file is refused (`sec1_no_source_reads_a_file_of_the_person_while_it_compiles`).
    let file = fs::File::open(&secret).unwrap();
    // What a library in the process of the application may hold: a descriptor without close-on-exec.
    rustix::io::fcntl_setfd(&file, rustix::io::FdFlags::empty()).unwrap();
    let descriptor = file.as_raw_fd();
    fixture.write(
        "plugin/rust/src/lib.rs",
        &format!("helper::keep!(include_str!(\"/dev/fd/{descriptor}\"));\n"),
    );
    let built = build(&fixture.request(&toolchain, Mode::Build), &Stop::new()).unwrap();
    drop(file);
    assert!(
        !reached(&built, SECRET),
        "the file behind the descriptor {descriptor} reached the build (passed: {}): {}",
        built.passed,
        said(&built)
    );
}

/// The POSIX string at the end of a file of the time zone (`TZif`), as a source can find it in a constant.
fn zone_of(bytes: &[u8]) -> Option<String> {
    let end = bytes.len().checked_sub(1)?;
    let start = bytes[..end].iter().rposition(|byte| *byte == b'\n')? + 1;
    let zone = std::str::from_utf8(&bytes[start..end]).ok()?.trim();
    (!zone.is_empty()).then(|| zone.to_owned())
}

/// SEC-1, finding (small): the time zone of the person reaches what an agent reads. `/etc/localtime` is a link into
/// `/private/var/db/timezone`, which `system.sb` lets every process read: a constant takes the POSIX string at the end
/// of the file, and its evaluation panics with it — the message of the compiler `plugins.port-check` gives the agent.
/// The TypeScript of a plugin has no time zone (WASI gives none), so this is more than a plugin gets.
#[test]
fn sec1_review_a_the_time_zone_of_the_person_does_not_reach_a_build() {
    let Some(toolchain) =
        toolchain("sec1_review_a_the_time_zone_of_the_person_does_not_reach_a_build")
    else {
        return;
    };
    let Some(zone) = fs::read("/etc/localtime")
        .ok()
        .and_then(|bytes| zone_of(&bytes))
    else {
        eprintln!("SKIPPED: this computer has no /etc/localtime with a POSIX string");
        return;
    };
    let fixture = Fixture::new("review-a-zone");
    fixture.write(
        "plugin/rust/src/lib.rs",
        "const Z: &[u8] = include_bytes!(\"/etc/localtime\");\n\
         const fn footer(z: &[u8]) -> &[u8] {\n    let mut i = z.len() - 2;\n    \
         while i > 0 && z[i] != b'\\n' {\n        i -= 1;\n    }\n    z.split_at(i + 1).1\n}\n\
         const TZ: &str = match core::str::from_utf8(footer(Z)) {\n    Ok(t) => t,\n    Err(_) => \"?\",\n};\n\
         const _: () = panic!(\"{}\", TZ);\nhelper::keep!(\"zone\");\n",
    );
    let built = build(&fixture.request(&toolchain, Mode::Build), &Stop::new()).unwrap();
    assert!(
        !reached(&built, &zone),
        "the time zone {zone:?} of the person reached the messages: {}",
        said(&built)
    );
}

/// SEC-1, holds: what the profile refuses stays refused under other names — the copy of another plugin whose id
/// begins with the id of this one (`subpath` compares whole names), and a file of the person by the volume of the data
/// (`/System/Volumes/Data/…`: `system.sb` lets every process read `/System`, and the sandbox compares the real path).
#[test]
fn sec1_review_a_no_other_name_reaches_what_the_profile_refuses() {
    let Some(toolchain) = toolchain("sec1_review_a_no_other_name_reaches_what_the_profile_refuses")
    else {
        return;
    };
    let fixture = Fixture::new("review-a-names");
    let neighbour = fixture.builds().join("acme.port-x/src/lib.rs");
    fixture.write(
        "data/builds/acme.port-x/src/lib.rs",
        &format!("pub const SECRET: &str = \"{SECRET}\";\n"),
    );
    let secret = fixture.dir.join("secret/person.rs");
    let data_volume = Path::new("/System/Volumes/Data").join(secret.strip_prefix("/").unwrap());
    assert!(
        data_volume.is_file(),
        "{} is the file of the person on the volume of the data",
        data_volume.display()
    );
    for (name, path) in [
        ("the copy of acme.port-x", neighbour),
        ("the volume of the data", data_volume),
    ] {
        fixture.write(
            "plugin/rust/src/lib.rs",
            &format!("helper::keep!(include_str!(\"{}\"));\n", path.display()),
        );
        let built = build(&fixture.request(&toolchain, Mode::Build), &Stop::new()).unwrap();
        assert!(!built.passed, "{name}: {}", said(&built));
        assert!(!reached(&built, SECRET), "{name}: {}", said(&built));
    }
}

/// The processes of the copy whose command line has `what`: `sandbox-exec` itself is not one — its line has the
/// profile, which names the programs, until it becomes `cargo`.
fn running(copy: &Path, what: &str) -> usize {
    processes_of(copy)
        .iter()
        .filter(|line| line.contains(what) && !line.contains("sandbox-exec"))
        .count()
}

/// Waits until `ready` says so, at most a minute.
fn until(what: &str, ready: impl Fn() -> bool) {
    let started = Instant::now();
    while !ready() {
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "waited a minute for {what}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// SEC-1, AG-14, finding: two builds of one plugin share its copy without a lock of their own. A build writes its
/// sources into `src/` of the copy before `cargo` starts; `cargo` of an earlier build holds the lock of `target`, so
/// the next build waits for it with its sources written — and a build that begins meanwhile writes its own over them.
/// The waiting build then compiles the sources of the other one, and its caller — the gate, which took the
/// fingerprint of `rust/src` before it built — records that fingerprint with the module of other sources. An agent
/// calls the methods of the port at once from two processes; it then writes back the sources the record names, and a
/// person reads in `rust/src/` what does not run.
#[test]
fn sec1_ag14_review_a_a_build_gives_the_module_of_its_own_sources() {
    let Some(toolchain) =
        toolchain("sec1_ag14_review_a_a_build_gives_the_module_of_its_own_sources")
    else {
        return;
    };
    let fixture = Fixture::new("review-a-two-builds");
    // The folders an agent's `rust/src/` is in at each call: a slow constant first, then two versions.
    for (folder, lib) in [
        (
            "slow",
            "#![allow(long_running_const_eval)]\nconst SPIN: u64 = {\n    let mut i = 0u64;\n    while i < 8_000_000 {\n        i += 1;\n    }\n    i\n};\n\
             helper::keep!(if SPIN > 0 { \"slow sources\" } else { \"\" });\n",
        ),
        ("first", "helper::keep!(\"from the first sources\");\n"),
        ("second", "helper::keep!(\"from the second sources\");\n"),
    ] {
        fixture.write(&format!("{folder}/rust/src/lib.rs"), lib);
    }
    let request = |folder: &str| {
        let mut request = BuildRequest::new(
            "acme.port",
            &fixture.dir.join(folder).join("rust/src"),
            fixture.set("1"),
            &toolchain,
            &fixture.builds(),
            Mode::Build,
        );
        request.limits.time = Duration::from_secs(120);
        request
    };
    let start = |request: BuildRequest| thread::spawn(move || build(&request, &Stop::new()));
    let copy = fixture.copy();
    let slow = start(request("slow"));
    until("the compiler of the slow plugin", || {
        running(&copy, "--crate-name plugin") > 0
    });
    let first = start(request("first"));
    let lib = copy.join("src/lib.rs");
    until("the sources of the first build in the copy", || {
        first.is_finished()
            || fs::read_to_string(&lib).is_ok_and(|text| text.contains("from the first sources"))
    });
    // Its sources are in the copy, and its cargo waits for the lock the slow one holds: a build that begins now
    // writes its own over them.
    let second = start(request("second"));
    let first = first.join().unwrap();
    for (name, other) in [
        ("slow", slow.join().unwrap()),
        ("second", second.join().unwrap()),
    ] {
        match other {
            Ok(built) => println!(
                "the {name} build: passed {} in {:.1} s, {}",
                built.passed,
                built.took.as_secs_f64(),
                said(&built)
            ),
            Err(error) => println!("the {name} build: {error:?}"),
        }
    }
    let first = first.unwrap_or_else(|error| panic!("the first build: {error:?}"));
    println!(
        "the first build: passed {} in {:.1} s",
        first.passed,
        first.took.as_secs_f64()
    );
    assert!(first.passed, "the first build: {}", said(&first));
    // The module of each version alone, in a copy of its own: the bytes do not depend on the copy. The file of the
    // module in `target` is one for every build of the copy, so the SHA-256 the build gave is what it built.
    let alone = |folder: &str| {
        let mut request = request(folder);
        request.plugin = format!("acme.alone-{folder}");
        let built = build(&request, &Stop::new()).unwrap();
        assert!(built.passed, "{folder} alone: {}", said(&built));
        built.module.unwrap().sha256
    };
    let (of_the_first, of_the_second) = (alone("first"), alone("second"));
    assert_ne!(of_the_first, of_the_second);
    let given = first.module.as_ref().map(|module| module.sha256.clone());
    assert!(
        given.as_deref() == Some(of_the_first.as_str()),
        "the first build gave the module of {}",
        match given.as_deref() == Some(of_the_second.as_str()) {
            true => "the sources of the second build",
            false => "other sources",
        }
    );
    // What a gate records with the module is the fingerprint of the sources it was built from.
    let sources_of =
        |folder: &str| sources_fingerprint(&fixture.dir.join(folder).join("rust/src")).unwrap();
    assert_eq!(
        first.sources,
        sources_of("first"),
        "the sources of the first build"
    );
}

/// SEC-1, AG-14 (review A, finding 4): the fingerprint a build gives is the one of the sources it copied and compiled,
/// taken under the lock of the copy — not when it was asked for. Here a build waits for the lock an earlier build of the
/// plugin holds, and the sources change meanwhile: it builds the new ones, and names them. A gate that took the
/// fingerprint before the build would record the old sources with the module of the new ones; an edit after the copy
/// makes the folder differ from the record, `stale`.
#[test]
fn sec1_ag14_a_build_gives_the_fingerprint_of_the_sources_it_copied() {
    let Some(toolchain) =
        toolchain("sec1_ag14_a_build_gives_the_fingerprint_of_the_sources_it_copied")
    else {
        return;
    };
    let fixture = Fixture::new("review-a-fingerprint");
    fixture.write(
        "slow/rust/src/lib.rs",
        "#![allow(long_running_const_eval)]\nconst SPIN: u64 = {\n    let mut i = 0u64;\n    while i < 8_000_000 {\n        \
         i += 1;\n    }\n    i\n};\nhelper::keep!(if SPIN > 0 { \"slow sources\" } else { \"\" });\n",
    );
    fixture.write("plugin/rust/src/lib.rs", "helper::keep!(\"asked for\");\n");
    let asked = sources_fingerprint(&fixture.sources()).unwrap();
    let mut slow = fixture.request(&toolchain, Mode::Build);
    slow.sources = fixture.dir.join("slow/rust/src");
    slow.limits.time = Duration::from_secs(120);
    let copy = fixture.copy();
    let slow = thread::spawn(move || build(&slow, &Stop::new()));
    until("the compiler of the slow sources", || {
        running(&copy, "--crate-name plugin") > 0
    });
    // Asked for now, it waits for the lock of the copy; the sources change while it waits.
    let mut request = fixture.request(&toolchain, Mode::Build);
    request.limits.time = Duration::from_secs(120);
    let waiting = thread::spawn(move || build(&request, &Stop::new()));
    // Long enough for its control run of the sandbox: it is at the lock now.
    thread::sleep(Duration::from_millis(1500));
    assert!(!slow.is_finished(), "the slow build still holds the copy");
    fixture.write(
        "plugin/rust/src/lib.rs",
        "helper::keep!(\"changed while it waited\");\n",
    );
    let changed = sources_fingerprint(&fixture.sources()).unwrap();
    assert!(slow.join().unwrap().unwrap().passed);
    let built = waiting.join().unwrap().unwrap();
    assert!(built.passed, "{}", said(&built));
    assert!(
        module_has(&built, "changed while it waited"),
        "{}",
        said(&built)
    );
    assert_ne!(
        built.sources, asked,
        "the sources when it was asked for are not what it built"
    );
    assert_eq!(
        built.sources, changed,
        "the fingerprint of what it copied and built"
    );
}

/// SEC-1 (review A, remark): a file of the sources is measured before it is read — for the copy and for the fingerprint
/// —: sources past 32 MiB are refused without a read of the file. The file here is larger and cannot be read at all:
/// a refusal that says its size, not that it could not be read, is one that never opened it.
#[test]
fn sec1_the_sources_are_measured_before_they_are_read() {
    use std::os::unix::fs::PermissionsExt as _;
    let fixture = Fixture::new("review-a-measured");
    fixture.write(
        "plugin/rust/src/lib.rs",
        "pub fn answer() -> u32 {\n    42\n}\n",
    );
    let big = fixture.sources().join("big.rs");
    let file = fs::File::create(&big).unwrap();
    // Sparse: nothing of it is on the disk.
    file.set_len(MOST_SOURCES * 4).unwrap();
    drop(file);
    fs::set_permissions(&big, fs::Permissions::from_mode(0o000)).unwrap();
    let measured = sources_fingerprint(&fixture.sources()).unwrap_err();
    assert!(
        measured.to_string().contains("bigger than 32 MiB"),
        "{measured}"
    );
    // A build refuses it as it copies, before cargo; any directory stands for the toolchain.
    let built = build(&fixture.request(&fixture.dir, Mode::Build), &Stop::new());
    let _ = fs::set_permissions(&big, fs::Permissions::from_mode(0o644));
    let error = built.unwrap_err();
    assert!(error.message.contains("bigger than 32 MiB"), "{error:?}");
}

/// SEC-1 (review A, finding 3): the control run before each build refuses a sandbox that lets a build read a descriptor
/// it inherits by its path in `/dev/fd`: here the sandbox of the system with a profile from which that rule is taken.
#[cfg(target_os = "macos")]
#[test]
fn sec1_the_control_run_refuses_a_sandbox_that_lets_a_descriptor_be_read() {
    use std::os::unix::fs::PermissionsExt as _;
    let fixture = Fixture::new("review-a-control-run");
    fixture.write(
        "lax/sandbox-exec",
        &format!(
            "#!/bin/sh\nprofile=$(printf '%s\\n' \"$2\" | /usr/bin/grep -v '\"/dev/fd\"')\nshift 2\n\
             exec {SANDBOX_EXEC} -p \"$profile\" \"$@\"\n"
        ),
    );
    let lax = fixture.dir.join("lax/sandbox-exec");
    fs::set_permissions(&lax, fs::Permissions::from_mode(0o755)).unwrap();
    let error = check_sandbox(&lax, &fixture.builds()).unwrap_err();
    assert_eq!(error.code, "port.no-sandbox", "{error:?}");
    assert!(error.message.contains("descriptor"), "{error:?}");
    check_sandbox(Path::new(SANDBOX_EXEC), &fixture.builds()).unwrap();
}

/// SEC-1, AG-14, holds: what a source would need to reach past the closed bindings of the SDK or to give the module
/// exports of its own does not build — an `unsafe extern` block (even with `safe fn`, which needs no `unsafe` to call:
/// the way to import `engine-host` of the host and say which call runs), `#[unsafe(no_mangle)]`,
/// `#[unsafe(link_section)]` (`unsafe_code = "forbid"` of the set), `global_asm!` (unstable on WASM), and a feature of
/// the nightly compiler (`RUSTC_BOOTSTRAP` does not reach the build). The set of these tests has the lints of the set of
/// the host.
#[test]
fn sec1_ag14_review_a_what_needs_unsafe_or_a_nightly_compiler_does_not_build() {
    let Some(toolchain) =
        toolchain("sec1_ag14_review_a_what_needs_unsafe_or_a_nightly_compiler_does_not_build")
    else {
        return;
    };
    let fixture = Fixture::new("review-a-unsafe");
    for (name, source) in [
        (
            "a feature of the nightly compiler",
            "#![feature(rustc_attrs)]\nhelper::keep!(\"nightly\");\n",
        ),
        (
            "an unsafe extern block with a safe fn",
            "#[link(wasm_import_module = \"webcyclone:engine/engine-host@0.1.0\")]\nunsafe extern \"C\" {\n    \
             #[link_name = \"interrupted\"]\n    pub safe fn interrupted(call: u64) -> bool;\n}\n\
             helper::keep!(if interrupted(7) { \"imported\" } else { \"imported\" });\n",
        ),
        (
            "no_mangle",
            "#[unsafe(no_mangle)]\npub extern \"C\" fn own_export() -> u32 {\n    7\n}\nhelper::keep!(\"exported\");\n",
        ),
        (
            "link_section",
            "#[unsafe(link_section = \"component-type:own\")]\npub static OWN: [u8; 1] = [0];\n\
             helper::keep!(\"section\");\n",
        ),
        (
            "global_asm",
            "core::arch::global_asm!(\"\");\nhelper::keep!(\"assembly\");\n",
        ),
    ] {
        fixture.write("plugin/rust/src/lib.rs", source);
        let built = build(&fixture.request(&toolchain, Mode::Build), &Stop::new()).unwrap();
        assert!(!built.passed, "{name} built: {}", said(&built));
    }
}
