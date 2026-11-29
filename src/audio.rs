//! Audio thread: engineer speech and cue beeps. The speech engine and the output stream are
//! created on this thread and never leave it, because neither is guaranteed to be Send.

use crate::engineer::{cues::CueKind, AudioCmd};
use rodio::{source::SineWave, OutputStream, OutputStreamHandle, Sink, Source};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

pub fn spawn() -> Sender<AudioCmd> {
    let (tx, rx) = channel::<AudioCmd>();
    let _ = std::thread::Builder::new().name("audio".into()).spawn(move || run(rx));
    tx
}

fn tone(handle: &OutputStreamHandle, hz: f32, ms: u64, volume: f32) {
    if let Ok(sink) = Sink::try_new(handle) {
        sink.append(SineWave::new(hz).take_duration(Duration::from_millis(ms)).amplify(volume.clamp(0.0, 1.0)));
        sink.detach();
    }
}

fn run(rx: Receiver<AudioCmd>) {
    let out = OutputStream::try_default().ok();
    let mut voice = tts::Tts::default().ok();
    for cmd in rx {
        match cmd {
            AudioCmd::Beep(kind, volume) => {
                if let Some((_, handle)) = &out {
                    let (hz, ms) = match kind {
                        CueKind::Brake => (880.0, 90),
                        CueKind::Steer => (660.0, 70),
                        CueKind::Throttle => (520.0, 70),
                    };
                    tone(handle, hz, ms, volume);
                }
            }
            AudioCmd::Speak { text, urgent } => {
                // Short squelch tone first, like a radio opening.
                if let Some((_, handle)) = &out {
                    tone(handle, 1800.0, 35, 0.12);
                    std::thread::sleep(Duration::from_millis(70));
                }
                if let Some(v) = voice.as_mut() {
                    let _ = v.speak(text, urgent);
                }
            }
        }
    }
}
