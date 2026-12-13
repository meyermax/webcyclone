// The bindings of the world `probe`, written by the macro at every build (variant "cargo"). The variant "rustc"
// replaces this file with the same bindings written once by `gen-bindings`.
wit_bindgen::generate!({
    path: ["wit/plugin", "wit"],
    world: "webcyclone:probe/probe",
    generate_all,
});
