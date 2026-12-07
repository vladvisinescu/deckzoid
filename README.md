# Deckzoid

A standalone, controller-first local music player for Steam Deck. Deckzoid reads music directly from the microSD card and runs as a non-Steam app in Gaming Mode.

## Library and playback

The app scans the mounted card's `Music` folder, or uses `~/Music` when no card folder is available. You can point it at a different directory with `--music`. Albums use file tags for grouping and track order, with folder and filename fallbacks for untagged files. Scanning is read-only.

Browse all albums or drill down by album artist. The Artists view lists the artists with the most tracks first. Album mode queues the selected album. Artist mode queues the artist's catalog, even when you start from a track inside one of their albums. In the right player, choose Play artist to start the artist's catalog, or pick a cover to start at that album. The player controls and covers scroll together.

Now Playing shows the current album's track list and artwork. The playing track stays centered and tracks fade with distance from the center.

| Action | Steam Deck | Keyboard |
| --- | --- | --- |
| Move selection | D-pad | Arrow keys |
| Open selection or play track | A | Enter |
| Go back | B | Escape |
| Cycle through Albums, Artists, and Now Playing | View | Tab |
| Open or close the queue | Y | Y |
| Play the selected album or artist | R2 | P |
| Shuffle the selected album or artist | Menu | S |
| Move focus between the library and album covers | L2 | C |
| Pause or resume | X | Space |
| Previous or next track | L1 / R1 | Q / E |

The app uses a simple album grid and track list. The visual design is being iterated in FigCraft.

Page titles and artist names use Geist Sans. Button hints and the Up Next preview use Geist Pixel Square. Monospaced text uses Geist Mono. The fonts are from Vercel's [v1.9.2 release](https://github.com/vercel/geist-font/releases/tag/v1.9.2) under the [SIL Open Font License](assets/fonts/OFL.txt).

## Build and run

On Linux, install Rust, a C compiler, `pkg-config`, and the ALSA and libudev development packages. On Debian those packages are `build-essential pkg-config libasound2-dev libudev-dev`.

```sh
cargo build --locked
cargo run --locked -- --music "/path/to/Music"
```

For Gaming Mode, add the built Linux binary as a non-Steam app and give it the `--fullscreen` launch option. Choose the **Gamepad** controller template if Steam defaults to a keyboard and mouse layout. Steam's left menu can switch between Deckzoid and the game while both are running.

To verify a music directory and decode its first track without opening a window or an audio device:

```sh
deckzoid --check --music "/path/to/Music"
```

The build uses Rust with egui, gilrs for gamepad events, Lofty for music tags, and Rodio for decoding and playback.
