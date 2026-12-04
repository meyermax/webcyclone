//! The probe of the engine, stage 4, step 1. `probe <experiment>`; the experiments and what they answer are
//! in `prototype/stage4/engine/README.md`. Run with `--release`.

mod common;
#[cfg(feature = "contract")]
mod contract;
mod d1;
mod d1_async;
mod d1_measures;
mod d2;
mod d3;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let what = args.first().map(String::as_str).unwrap_or("help");
    let rest = &args[args.len().min(1)..];
    println!("# {what} {}", rest.join(" "));
    match what {
        "d1-compile" => d1_measures::compile(),
        "d1-activate" => d1_measures::activate(rest),
        "d1-memory" => d1_measures::memory(),
        "d1-call" => d1_measures::call(),
        "d1-isolation" => d1_measures::isolation(),
        "d1-limits" => d1_measures::limits(),
        "d1-epoch" => d1_measures::epoch(),
        "d1-fuel" => d1_measures::fuel(),
        "d1-bytecode" => d1_measures::bytecode(),
        "d1-reload" => d1_measures::reload(),
        "d1-errors" => d1_measures::errors(),
        "d1-stack" => d1_measures::stack(),
        "d1-drop" => d1_measures::drop_call(),
        "d1-big" => d1_measures::big(),
        "d1-async" => d1_async::run(),
        "d2" => d2::run(),
        "d2-async" => d2::run_async(),
        "d2-full" => d2::full_world(),
        "d3" => d3::run(),
        #[cfg(feature = "contract")]
        "contract" => contract::run(),
        _ => {
            println!(
                "experiments: d1-compile d1-activate d1-memory d1-call d1-isolation d1-limits d1-epoch \
                 d1-fuel d1-bytecode d1-reload d1-errors d1-stack d1-drop d1-big d1-async d2 d2-async d2-full d3 contract (with --features contract)"
            );
        }
    }
}
