pub mod capture;
pub mod parse;
pub mod tracks;

use crate::state::GameState;
use capture::CaptureWriter;
use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Shared switch for recording raw packets. The UDP thread feeds it, the UI starts and stops it.
#[derive(Clone, Default)]
pub struct CaptureCtl {
    writer: Arc<Mutex<Option<CaptureWriter>>>,
    path: Arc<Mutex<Option<PathBuf>>>,
}

impl CaptureCtl {
    pub fn dir() -> PathBuf {
        match std::env::var_os("APPDATA") {
            Some(d) => PathBuf::from(d).join("Pitcomms").join("captures"),
            None => PathBuf::from("captures"),
        }
    }

    pub fn start(&self) -> Result<PathBuf, String> {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let path = Self::dir().join(format!("session-{secs}.pwcap"));
        let w = CaptureWriter::create(&path).map_err(|e| format!("Cannot create capture file: {e}"))?;
        if let Ok(mut g) = self.writer.lock() {
            *g = Some(w);
        }
        if let Ok(mut p) = self.path.lock() {
            *p = Some(path.clone());
        }
        Ok(path)
    }

    /// Stops recording and returns the number of packets saved.
    pub fn stop(&self) -> Option<u64> {
        let w = self.writer.lock().ok()?.take()?;
        w.finish().ok()
    }

    pub fn is_on(&self) -> bool {
        self.writer.lock().map_or(false, |g| g.is_some())
    }

    pub fn packets(&self) -> u64 {
        self.writer.lock().ok().and_then(|g| g.as_ref().map(|w| w.packets)).unwrap_or(0)
    }

    pub fn last_path(&self) -> Option<PathBuf> {
        self.path.lock().ok().and_then(|p| p.clone())
    }

    fn feed(&self, packet: &[u8]) {
        if let Ok(mut g) = self.writer.lock() {
            if let Some(w) = g.as_mut() {
                if w.write(packet).is_err() {
                    *g = None; // disk full or file removed: stop quietly rather than break telemetry
                }
            }
        }
    }
}

/// Starts the UDP listener on its own thread. Returns an error message if the port cannot be bound.
pub fn start_listener(port: u16, state: Arc<Mutex<GameState>>, capture: CaptureCtl) -> Result<(), String> {
    let sock = UdpSocket::bind(("0.0.0.0", port)).map_err(|e| format!("Cannot listen on UDP port {port}: {e}"))?;
    sock.set_read_timeout(Some(Duration::from_millis(500))).ok();
    std::thread::Builder::new()
        .name("udp-listener".into())
        .spawn(move || {
            let mut buf = [0u8; 2048];
            loop {
                match sock.recv(&mut buf) {
                    Ok(n) => {
                        capture.feed(&buf[..n]);
                        if let Some(p) = parse::parse(&buf[..n]) {
                            if let Ok(mut s) = state.lock() {
                                s.apply(p);
                            }
                        }
                    }
                    Err(_) => continue, // timeout, lets the thread stay responsive
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Best-effort check for a running F1 game. The executable name is matched loosely because it
/// changes between releases (F1_25.exe, and presumably F1_26.exe). Verify on your machine.
pub fn game_running() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(out) = std::process::Command::new("tasklist").creation_flags(CREATE_NO_WINDOW).output() {
            return String::from_utf8_lossy(&out.stdout).to_lowercase().contains("f1_2");
        }
    }
    false
}
