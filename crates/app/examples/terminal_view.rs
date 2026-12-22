//! The view of the terminal on Rune alone, for pictures of it without a window (station R5 of stage R,
//! docs/decisions/0160): the host of the tests (`tests/terminal/host.rs`, as the window hosts a native view) on a
//! temporary project, a played shell that writes colored output, Rune's headless flags after `--`.
//!
//! ```sh
//! cargo run -p webcyclone-app --example terminal_view -- --scene dark --realtime --at 1.5 --snap r5-terminal-dark.png
//! ```
//!
//! Until the host of the native views of the station R2 is in the branch, the program shows the tool window Terminal
//! without its view; this example is how the view is seen meanwhile.

#[path = "../tests/terminal/host.rs"]
#[allow(dead_code)]
mod host;
#[path = "../tests/terminal/played.rs"]
#[allow(dead_code)]
mod played;

use std::time::{Duration, Instant};

use webcyclone_ui::testing::TestProject;

/// What the shell of the picture writes: the colors of the theme, 256 colors, attributes, a wide character, a path.
const OUTPUT: &str = "\x1b[1m~/project\x1b[0m $ ls --color\r\n\
\x1b[34mcrates\x1b[0m  \x1b[34mdocs\x1b[0m  \x1b[32mscripts\x1b[0m  Cargo.toml  README.md\r\n\
$ cargo test\r\n\
\x1b[32m   Compiling\x1b[0m webcyclone-builtin-terminal v0.3.0\r\n\
\x1b[32m    Finished\x1b[0m `test` profile in 2.47s\r\n\
test views::keys::tests::run1_ru7_keys_as_xterm_sends_them ... \x1b[32mok\x1b[0m\r\n\
test views::grid::tests::ru7_a_row_of_cells ... \x1b[31mFAILED\x1b[0m\r\n\
\x1b[1;31merror\x1b[0m: src/views/grid.rs:42:7 \x1b[2m(see the test)\x1b[0m\r\n\
\x1b[30;41m black on red \x1b[30;42m green \x1b[30;43m yellow \x1b[30;44m blue \x1b[30;45m magenta \x1b[30;46m cyan \x1b[0m\r\n\
\x1b[90mbright black\x1b[0m \x1b[91mred\x1b[0m \x1b[92mgreen\x1b[0m \x1b[93myellow\x1b[0m \x1b[94mblue\x1b[0m \x1b[95mmagenta\x1b[0m \x1b[96mcyan\x1b[0m \x1b[97mwhite\x1b[0m\r\n\
\x1b[3mitalic\x1b[0m \x1b[4munderlined\x1b[0m \x1b[9mstruck\x1b[0m \x1b[7minverse\x1b[0m \x1b[38;5;208m208\x1b[0m \x1b[38;2;255;105;180mtrue color\x1b[0m 日本語 🦀\r\n\
$ ";

fn main() {
    let project = TestProject::new()
        .with_plugins(
            webcyclone_app::register_builtin_plugins,
            played::terminal_with_played_shells,
        )
        .file(
            "src/views/grid.rs",
            "// the file of the path in the output\n",
        );
    let host = host::Host::open(&project, true, false);
    let deadline = Instant::now() + Duration::from_secs(10);
    while played::played().running().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    played::played().say(OUTPUT);
    host.app().run();
}
