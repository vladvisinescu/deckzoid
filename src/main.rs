mod app;
mod artwork;
mod favorites;
mod library;
mod phone_remote;
mod player;
mod quick_access;

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use eframe::egui;
use library::Library;

const USAGE: &str = "Usage: deckzoid [--fullscreen] [--steam-controls] [--music DIRECTORY]
       deckzoid --check [--music DIRECTORY]";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("deckzoid: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let mut root = None;
    let mut fullscreen = false;
    let mut check = false;
    let mut steam_controls = false;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--fullscreen") => fullscreen = true,
            Some("--check") => check = true,
            Some("--steam-controls") => steam_controls = true,
            Some("--music") => {
                root = Some(PathBuf::from(
                    args.next().ok_or("--music requires a directory")?,
                ));
            }
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(());
            }
            Some("--version") => {
                println!("Deckzoid {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => return Err(format!("unknown argument {:?}\n{USAGE}", arg).into()),
        }
    }

    let root = root.unwrap_or_else(library::default_root);
    if check {
        let library = Library::scan(&root)?;
        println!(
            "{} albums, {} tracks, {} unreadable entries in {}",
            library.albums.len(),
            library.track_count(),
            library.unreadable_entries,
            root.display()
        );
        let track = library
            .albums
            .first()
            .and_then(|album| album.tracks.first())
            .ok_or("no playable files found")?;
        player::check_decode(&track.path)?;
        println!("Decoded the first track in the library.");
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("deckzoid")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([700.0, 470.0])
            .with_fullscreen(fullscreen),
        ..Default::default()
    };
    let player = player::Player::new();
    let steam_controls = steam_controls
        || (fullscreen && env::var("SteamDeck").as_deref() == Ok("1"));
    let _quick_access = steam_controls
        .then(|| quick_access::start(player.clone()))
        .flatten();
    eframe::run_native(
        "Deckzoid",
        options,
        Box::new(move |context| Ok(Box::new(app::Deckzoid::new(&context.egui_ctx, root, player)))),
    )?;
    Ok(())
}
