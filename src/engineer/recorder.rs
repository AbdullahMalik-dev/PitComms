use super::lap::{Lap, Sample};
use crate::state::GameState;

/// Records the player's laps. Only complete, clean laps are kept: no pit lane, no invalid lap,
/// and the lap must be seen from near the start line to near the end.
#[derive(Default)]
pub struct Recorder {
    cur: Vec<Sample>,
    cur_lap: u8,
    valid: bool,
    last_dist: f32,
    uid: u64,
    pub best: Option<Lap>,
    /// The last two clean laps, oldest first.
    pub recent: Vec<Lap>,
    /// Count of clean laps recorded this session.
    pub completed: u32,
}

impl Recorder {
    pub fn update(&mut self, s: &GameState) {
        if s.session_uid != self.uid {
            *self = Recorder { uid: s.session_uid, valid: true, last_dist: -1.0, ..Default::default() };
        }
        let me = s.me();
        let (l, t, m) = (&s.laps[me], &s.telem[me], &s.motion[me]);
        if l.lap_num != self.cur_lap {
            if self.cur_lap != 0 {
                self.finish(l.last_lap_ms, s.session.track_length as f32);
            }
            self.cur.clear();
            self.valid = true;
            self.cur_lap = l.lap_num;
            self.last_dist = -1.0;
        }
        if l.lap_invalid || l.pit_status != 0 {
            self.valid = false;
        }
        if l.lap_distance > self.last_dist && l.lap_distance >= 0.0 {
            self.last_dist = l.lap_distance;
            self.cur.push(Sample { dist: l.lap_distance, speed: t.speed_kph as f32, throttle: t.throttle, brake: t.brake, steer: t.steer, x: m.x, z: m.z, rx: m.rx, rz: m.rz });
        }
    }

    /// Forgets this session's laps, used when the track changes.
    pub fn reset_laps(&mut self) {
        self.best = None;
        self.recent.clear();
        self.completed = 0;
    }

    fn finish(&mut self, time_ms: u32, track_len: f32) {
        let starts_at_line = self.cur.first().map_or(false, |f| f.dist < 250.0);
        let reaches_end = track_len <= 0.0 || self.cur.last().map_or(false, |l| l.dist > track_len - 250.0);
        if !(self.valid && time_ms > 0 && self.cur.len() > 100 && starts_at_line && reaches_end) {
            return;
        }
        let lap = Lap { samples: std::mem::take(&mut self.cur), time_ms, num: self.cur_lap };
        if self.best.as_ref().map_or(true, |b| lap.time_ms < b.time_ms) {
            self.best = Some(lap.clone());
        }
        self.recent.push(lap);
        if self.recent.len() > 2 {
            self.recent.remove(0);
        }
        self.completed += 1;
    }
}
