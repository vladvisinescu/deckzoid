# Deckzoid

A standalone, controller-first local music player for Steam Deck. Deckzoid reads music directly from the microSD card and runs as a non-Steam app in Gaming Mode.

## Library and playback

The app scans the mounted card's `Music` folder, or uses `~/Music` when no card folder is available. You can point it at a different directory with `--music`. Albums use file tags for grouping and track order, with folder and filename fallbacks for untagged files. Scanning is read-only.

Deckzoid opens on Artists, with the artists who have the most tracks first. Open an artist to browse their albums and tracks. Playback queues the artist's catalog, even when you start from a track inside one of their albums. In the right player, choose Play artist to start the catalog, or pick a cover to start at that album. The player controls and covers scroll together.

Now Playing shows the current album's track list and artwork. The playing track stays centered and tracks fade with distance from the center.

On Now Playing, tap or click **Favourite album** or **Favorite song** below the cover. Saved items turn amber and show **Good album** or **Song favorited**. Tap or click again to remove the favorite. Deckzoid keeps favorites across restarts in `$XDG_DATA_HOME/deckzoid/favorites` (by default `~/.local/share/deckzoid/favorites`).

Press **View** to reach **Favourites**. Left and Right switch between the **Albums** and **Songs** lists. Up and Down browse the current list. Open a saved album to see its tracks, or select a saved song to start playing it.

| Action | Steam Deck | Keyboard |
| --- | --- | --- |
| Move selection | D-pad | Arrow keys |
| Open selection or play track | A | Enter |
| Go back | B | Escape |
| Cycle Artists, Now Playing, and Favourites | View | Tab |
| Switch between Albums and Songs in Favourites | D-pad Left / Right | Left / Right |
| Open or close the queue | Y | Y |
| Open the phone remote | R3 | M |
| Play the selected artist | R2 | P |
| Shuffle the selected artist | Menu | S |
| Move focus between the library and sidebar | L2 | C |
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

### Quick Access playback controls

On Steam Deck, open **…** while Deckzoid is running. The current song and artist appear on the left. Tap **Play/Pause** or **Next** on the right.

This integration uses Steam's local developer connection and requires Python 3 with `aiohttp`, which is available on SteamOS. Enable the connection by creating `~/.local/share/Steam/.cef-enable-remote-debugging` and restarting Steam. Launch Deckzoid with `--steam-controls` to enable it explicitly. It also starts automatically with `--fullscreen` on Steam Deck. The controls only appear while the player is running and the current Steam client exposes the expected Quick Access layout.

### Phone remote

1. Connect the phone and Steam Deck to the same Wi-Fi. Start music in Deckzoid.
2. Press **R3** (click the right stick), press **M** on a keyboard, or tap **Phone remote** in the header.
3. Scan the QR code with your phone camera and open the link. The browser centers the current song in the album's track wheel. Progress and playback controls sit below the wheel, followed by the album title and artist.

You can close the QR dialog and keep using the phone while Deckzoid stays open. Choose **Turn off remote** in that dialog to disconnect paired phones. Turning it back on creates a new QR code. If your Deck changes networks, turn the remote off and back on, then scan again. The remote uses a local HTTP connection, so use it on a trusted network.

To verify a music directory and decode its first track without opening a window or an audio device:

```sh
deckzoid --check --music "/path/to/Music"
```

The build uses Rust with egui, gilrs for gamepad events, Lofty for music tags, and Rodio for decoding and playback.
