//! `jco-types <wit dir> <out dir> [guest|host]`: the declarations jco makes for the world `plugin`.

use js_component_bindgen::{TranspileOpts, generate_types, wit_parser_259::wit_parser::Resolve};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut resolve = Resolve::default();
    let (package, _) = resolve.push_dir(&args[0]).expect("WIT");
    let world = resolve.select_world(&[package], Some("plugin")).expect("world plugin");
    let guest = args.get(2).is_none_or(|side| side == "guest");
    let files = generate_types(
        "plugin",
        resolve,
        world,
        TranspileOpts {
            name: "plugin".into(),
            guest,
            ..TranspileOpts::default()
        },
    )
    .expect("types");
    let out = std::path::Path::new(&args[1]);
    for (name, bytes) in files {
        let path = out.join(&name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        println!("{name}");
    }
}
