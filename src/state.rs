use crate::telemetry::parse::*;
use std::time::{Duration, Instant};

/// Latest known data for every car, shared between the UDP thread, engineer thread and UI.
#[derive(Clone)]
pub struct GameState {
    pub packets: u64,
    pub last_packet: Option<Instant>,
    pub format: u16,
    pub session_uid: u64,
    pub player: usize,
    pub secondary: Option<usize>,
    /// True when a packet layout differs from the known F1 25 layout. Values may be unreliable.
    pub layout_warning: bool,
    pub unsupported: Vec<u8>,
    pub session: SessionInfo,
    pub laps: Vec<LapInfo>,
    pub telem: Vec<CarTelemetry>,
    pub status: Vec<CarStatus>,
    pub damage: Vec<CarDamage>,
    pub motion: Vec<CarMotion>,
    /// Set when the game sends the final classification at the end of a session.
    pub final_class: Option<Vec<FinalCar>>,
    pub final_seq: u64,
    /// Wheel slip ratio of the player car, ordered RL, RR, FL, FR like every per-wheel array in the game.
    pub slip: [f32; 4],
    pub last_event: Option<[u8; 4]>,
    pub event_seq: u64,
}

impl Default for GameState {
    fn default() -> Self {
        Self {
            packets: 0,
            last_packet: None,
            format: 0,
            session_uid: 0,
            player: 0,
            secondary: None,
            layout_warning: false,
            unsupported: Vec::new(),
            session: SessionInfo::default(),
            laps: vec![LapInfo::default(); MAX_CARS],
            telem: vec![CarTelemetry::default(); MAX_CARS],
            status: vec![CarStatus::default(); MAX_CARS],
            damage: vec![CarDamage::default(); MAX_CARS],
            motion: vec![CarMotion::default(); MAX_CARS],
            final_class: None,
            final_seq: 0,
            slip: [0.0; 4],
            last_event: None,
            event_seq: 0,
        }
    }
}

impl GameState {
    pub fn connected(&self) -> bool {
        self.last_packet.map_or(false, |t| t.elapsed() < Duration::from_secs(3))
    }

    pub fn apply(&mut self, p: Parsed) {
        self.packets += 1;
        self.last_packet = Some(Instant::now());
        self.format = p.header.format;
        if p.header.session_uid != self.session_uid {
            self.final_class = None; // a new session starts with no result
        }
        self.session_uid = p.header.session_uid;
        self.player = (p.header.player as usize).min(MAX_CARS - 1);
        self.secondary = if (p.header.secondary as usize) < MAX_CARS { Some(p.header.secondary as usize) } else { None };
        if !p.layout_ok {
            self.layout_warning = true;
        }
        match p.body {
            Body::Session(s) => self.session = s,
            Body::Lap(v) => self.laps = v,
            Body::Telemetry(v) => self.telem = v,
            Body::Status(v) => self.status = v,
            Body::Damage(v) => self.damage = v,
            Body::Motion(v) => self.motion = v,
            Body::Final(v) => {
                self.final_class = Some(v);
                self.final_seq += 1;
            }
            Body::MotionEx(s) => self.slip = s,
            Body::Event(c) => {
                self.last_event = Some(c);
                self.event_seq += 1;
            }
            Body::Unsupported(id) => {
                if !self.unsupported.contains(&id) {
                    self.unsupported.push(id);
                }
            }
            Body::Other(_) => {}
        }
    }

    pub fn laps_total(&self) -> u8 { self.session.total_laps }
    pub fn me(&self) -> usize { self.player }

    /// Car one position behind the given car, if any.
    pub fn car_behind(&self, idx: usize) -> Option<usize> {
        let pos = self.laps[idx].position;
        if pos == 0 {
            return None;
        }
        (0..MAX_CARS).find(|&i| self.laps[i].position == pos + 1)
    }
}
