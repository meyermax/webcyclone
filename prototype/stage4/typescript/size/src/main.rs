//! A program that converts the file it is given with one converter, chosen by a feature. Its size minus
//! the size of the baseline (no feature) is what the converter adds to a release binary.

#![allow(dead_code)]

#[cfg(feature = "oxc-blank")]
#[path = "../../probe/src/blank.rs"]
mod blank;
#[cfg(feature = "oxc-blank")]
#[path = "../../probe/src/check.rs"]
mod check;
#[path = "../../probe/src/position.rs"]
mod position;
#[path = "../../probe/src/problem.rs"]
mod problem;
#[cfg(feature = "swc")]
#[path = "../../probe/src/swc.rs"]
mod swc;
#[cfg(feature = "oxc")]
#[path = "../../probe/src/t1.rs"]
mod t1;

fn main() {
    let path = std::env::args().nth(1).expect("file");
    let source = std::fs::read_to_string(&path).expect("read");
    #[cfg(feature = "oxc")]
    let out = t1::transform(&path, &source, t1::Options { source_map: true, erasable_only: true })
        .map(|js| js.code + &js.map.unwrap_or_default());
    #[cfg(all(feature = "oxc-blank", not(feature = "oxc")))]
    let out = blank::strip(&path, &source);
    #[cfg(feature = "swc")]
    let out = swc::transform(&path, &source, swc::Mode::StripOnly, false).map(|js| js.code);
    #[cfg(not(any(feature = "oxc-blank", feature = "swc")))]
    let out: Result<String, Vec<problem::Problem>> = Ok(source);
    match out {
        Ok(code) => print!("{code}"),
        Err(problems) => problems.iter().for_each(|problem| eprintln!("{problem}")),
    }
}
