#![windows_subsystem = "windows"]

use dynamic_island::app::{self, args::AppArgs};
use dynamic_island::{media, ui};

fn main() {
    let args = AppArgs::parse(&std::env::args().skip(1).collect::<Vec<_>>());
    if args.media_dump {
        media::dump();
        return;
    }
    if let Some((path, scene)) = &args.shot {
        std::process::exit(ui::shot::run(path, scene));
    }
    std::process::exit(app::run(args));
}
