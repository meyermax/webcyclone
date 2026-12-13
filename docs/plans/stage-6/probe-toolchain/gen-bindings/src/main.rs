//! `gen-bindings <world> <out.rs> <wit dir>...`: the bindings that `wit_bindgen::generate!` writes at every
//! build, written once into a file. The last directory holds the world, as in the macro. With them a plugin
//! needs no procedural macro and no build script: nothing of the host is compiled when it is built.

use wit_bindgen_core::{Files, WorldGenerator, wit_parser::Resolve};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: gen-bindings <world> <out.rs> <wit dir>...");
        std::process::exit(2);
    }
    let mut resolve = Resolve::default();
    let mut packages = Vec::new();
    for directory in &args[3..] {
        let (package, _) = resolve.push_path(directory).expect("the WIT reads");
        packages.push(package);
    }
    let world = resolve
        .select_world(&packages, Some(&args[1]))
        .expect("the world is there");
    let mut opts = wit_bindgen_rust::Opts::default();
    opts.generate_all = true;
    opts.format = true;
    let mut files = Files::default();
    opts.build()
        .generate(&mut resolve, world, &mut files)
        .expect("the bindings are generated");
    let (_, contents) = files.iter().next().expect("one file");
    std::fs::write(&args[2], contents).expect("the file is written");
}
