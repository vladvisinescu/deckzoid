use std::error::Error;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use rand::seq::SliceRandom;
use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};

type AudioResult<T> = Result<T, Box<dyn Error>>;
const DEFAULT_VOLUME: u8 = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct TrackId {
    pub album: usize,
    pub track: usize,
}

pub(crate) struct QueuedTrack {
    pub id: TrackId,
    pub path: PathBuf,
    pub title: Arc<str>,
    pub artist: Arc<str>,
}

#[derive(Clone, Copy)]
pub(crate) enum QueueMode {
    Artist,
    ShuffledArtist,
}

#[derive(Clone)]
pub(crate) struct Playing {
    pub id: TrackId,
    pub title: Arc<str>,
    pub artist: Arc<str>,
    pub slot: usize,
    pub paused: bool,
    pub position: Duration,
    pub duration: Option<Duration>,
}

#[derive(Clone, Default)]
pub(crate) struct Playback {
    pub playing: Option<Playing>,
    pub queue: Arc<[TrackId]>,
    pub mode: Option<QueueMode>,
    pub error: Option<String>,
    pub volume: u8,
}

impl Playback {
    pub(crate) fn next_track(&self) -> Option<TrackId> {
        let playing = self.playing.as_ref()?;
        self.queue.get(playing.slot + 1).copied()
    }
}

#[derive(Clone)]
pub(crate) struct Player {
    commands: Sender<Command>,
    state: Arc<Mutex<Playback>>,
}

enum Command {
    Play(Queue, usize),
    TogglePause,
    Step(isize),
    Jump(usize),
    SetVolume(u8),
}

struct Queue {
    order: Arc<[TrackId]>,
    tracks: Vec<QueuedTrack>,
    mode: QueueMode,
}

impl Queue {
    fn new(mut tracks: Vec<QueuedTrack>, mode: QueueMode) -> Self {
        if matches!(mode, QueueMode::ShuffledArtist) {
            tracks.shuffle(&mut rand::rng());
        }
        let order = tracks.iter().map(|track| track.id).collect();
        Self {
            order,
            tracks,
            mode,
        }
    }

    fn path(&self, slot: usize) -> Option<&Path> {
        self.tracks.get(slot).map(|track| track.path.as_path())
    }
}

struct ActiveTrack {
    index: usize,
    sink: Sink,
    duration: Option<Duration>,
}

#[derive(Default)]
struct Engine {
    active: Option<ActiveTrack>,
    queue: Option<Queue>,
    output: Option<OutputStream>,
    error: Option<String>,
    volume: u8,
}

impl Player {
    pub(crate) fn new() -> Self {
        let (commands, receiver) = mpsc::channel();
        let state = Arc::new(Mutex::new(Playback {
            volume: DEFAULT_VOLUME,
            ..Playback::default()
        }));
        let shared_state = Arc::clone(&state);
        thread::spawn(move || {
            Engine {
                volume: DEFAULT_VOLUME,
                ..Engine::default()
            }
            .run(receiver, shared_state);
        });
        Self { commands, state }
    }

    pub(crate) fn play(&self, tracks: Vec<QueuedTrack>, mode: QueueMode, start: usize) {
        self.send(Command::Play(Queue::new(tracks, mode), start));
    }

    pub(crate) fn jump(&self, slot: usize) {
        self.send(Command::Jump(slot));
    }

    pub(crate) fn toggle_pause(&self) {
        self.send(Command::TogglePause);
    }

    pub(crate) fn step(&self, delta: isize) {
        self.send(Command::Step(delta));
    }

    pub(crate) fn set_volume(&self, volume: u8) {
        self.send(Command::SetVolume(volume.min(100)));
    }

    pub(crate) fn snapshot(&self) -> Playback {
        self.state
            .lock()
            .expect("playback state lock poisoned")
            .clone()
    }

    fn send(&self, command: Command) {
        if self.commands.send(command).is_err() {
            self.state
                .lock()
                .expect("playback state lock poisoned")
                .error = Some("The audio worker stopped. Relaunch Deckzoid to play music.".into());
        }
    }
}

impl Engine {
    fn run(&mut self, commands: Receiver<Command>, state: Arc<Mutex<Playback>>) {
        loop {
            let next = if self.active.is_some() {
                match commands.recv_timeout(Duration::from_millis(100)) {
                    Ok(command) => Some(command),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match commands.recv() {
                    Ok(command) => Some(command),
                    Err(_) => return,
                }
            };

            let result = match next {
                Some(command) => self.handle(command),
                None => self.advance(),
            };
            if let Err(error) = result {
                self.error = Some(error.to_string());
            }
            *state.lock().expect("playback state lock poisoned") = self.snapshot();
        }
    }

    fn handle(&mut self, command: Command) -> AudioResult<()> {
        if !matches!(command, Command::SetVolume(_)) {
            self.error = None;
        }
        match command {
            Command::Play(queue, index) => {
                if let Some(path) = queue.path(index) {
                    let active = self.open_track(path, index)?;
                    self.active = Some(active);
                    self.queue = Some(queue);
                }
            }
            Command::TogglePause => {
                if let Some(track) = &self.active {
                    if track.sink.is_paused() {
                        track.sink.play();
                    } else {
                        track.sink.pause();
                    }
                }
            }
            Command::Step(delta) => {
                self.step(delta)?;
            }
            Command::Jump(slot) => {
                self.jump(slot)?;
            }
            Command::SetVolume(volume) => {
                self.volume = volume;
                if let Some(track) = &self.active {
                    track.sink.set_volume(f32::from(volume) / 100.0);
                }
            }
        }
        Ok(())
    }

    fn advance(&mut self) -> AudioResult<()> {
        if self.active.as_ref().is_some_and(|track| track.sink.empty()) {
            match self.step(1) {
                Ok(true) => {}
                Ok(false) => self.active = None,
                Err(error) => {
                    self.active = None;
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    fn step(&mut self, delta: isize) -> AudioResult<bool> {
        let Some(slot) = self
            .active
            .as_ref()
            .and_then(|track| track.index.checked_add_signed(delta))
        else {
            return Ok(false);
        };
        self.jump(slot)
    }

    fn jump(&mut self, slot: usize) -> AudioResult<bool> {
        let Some(path) = self
            .queue
            .as_ref()
            .and_then(|queue| queue.path(slot))
            .map(Path::to_owned)
        else {
            return Ok(false);
        };
        self.active = Some(self.open_track(&path, slot)?);
        Ok(true)
    }

    fn open_track(&mut self, path: &Path, index: usize) -> AudioResult<ActiveTrack> {
        let source = Decoder::try_from(File::open(path)?)?;
        let duration = source.total_duration();
        if self.output.is_none() {
            self.output = Some(OutputStreamBuilder::open_default_stream()?);
        }
        let output = self
            .output
            .as_ref()
            .expect("the audio stream was just opened");
        let sink = Sink::connect_new(output.mixer());
        sink.set_volume(f32::from(self.volume) / 100.0);
        if let Some(track) = &self.active {
            track.sink.stop();
        }
        sink.append(source);
        Ok(ActiveTrack {
            index,
            sink,
            duration,
        })
    }

    fn snapshot(&self) -> Playback {
        let playing = self
            .active
            .as_ref()
            .zip(self.queue.as_ref())
            .map(|(track, queue)| Playing {
                id: queue.order[track.index],
                title: Arc::clone(&queue.tracks[track.index].title),
                artist: Arc::clone(&queue.tracks[track.index].artist),
                slot: track.index,
                paused: track.sink.is_paused(),
                position: track.sink.get_pos(),
                duration: track.duration,
            });
        Playback {
            playing,
            queue: self
                .queue
                .as_ref()
                .map(|queue| Arc::clone(&queue.order))
                .unwrap_or_default(),
            mode: self.queue.as_ref().map(|queue| queue.mode),
            error: self.error.clone(),
            volume: self.volume,
        }
    }
}

pub(crate) fn check_decode(path: &Path) -> AudioResult<()> {
    let mut source = Decoder::try_from(File::open(path)?)?;
    if source.next().is_none() {
        return Err("the decoder produced no audio samples".into());
    }
    Ok(())
}
