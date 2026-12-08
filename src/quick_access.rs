use crate::player::Player;

#[cfg(target_os = "linux")]
mod linux {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;

    use super::Player;

    pub(crate) struct QuickAccess(Arc<AtomicBool>);

    impl Drop for QuickAccess {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Relaxed);
        }
    }

    pub(crate) fn start(player: Player) -> Option<QuickAccess> {
        let mut child = match Command::new("/usr/bin/python3")
            .arg("-c")
            .arg(include_str!("quick_access/host.py"))
            .arg(include_str!("quick_access/controls.js"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
        {
            Ok(child) => child,
            Err(error) => {
                eprintln!("deckzoid: could not start Quick Access controls: {error}");
                return None;
            }
        };
        let mut input = child.stdin.take().expect("piped Quick Access stdin");
        let output = child.stdout.take().expect("piped Quick Access stdout");
        let running = Arc::new(AtomicBool::new(true));
        let worker_running = Arc::clone(&running);
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if !worker_running.load(Ordering::Relaxed) {
                    break;
                }
                match line.as_str() {
                    "toggle" => player.toggle_pause(),
                    "next" => player.step(1),
                    "state" => {
                        let playback = player.snapshot();
                        let playing = playback.playing.as_ref();
                        let title = playing.map_or("", |track| track.title.as_ref());
                        let artist = playing.map_or("", |track| track.artist.as_ref());
                        if writeln!(
                            input,
                            "{} {} {} {} {}",
                            u8::from(playing.is_some()),
                            u8::from(playing.is_some_and(|track| track.paused)),
                            u8::from(playback.next_track().is_some()),
                            title.len(),
                            artist.len(),
                        )
                        .and_then(|()| input.write_all(title.as_bytes()))
                        .and_then(|()| input.write_all(artist.as_bytes()))
                        .is_err()
                        {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            drop(input);
            let _ = child.wait();
        });
        Some(QuickAccess(running))
    }
}

#[cfg(target_os = "linux")]
pub(crate) use linux::start;

#[cfg(not(target_os = "linux"))]
pub(crate) fn start(_player: Player) -> Option<()> {
    eprintln!("deckzoid: Steam Quick Access controls are available on Linux");
    None
}
