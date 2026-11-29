//! Audio cue timing for brake, steer and throttle beeps. Standard library only.
//!
//! The reference is the driver's own best clean lap of the session. A cue fires slightly before
//! the reference point, by a lead time that covers reaction delay.

use super::lap::{corners, Lap};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CueKind {
    Brake,
    Steer,
    Throttle,
}

/// Seconds before the reference point at which each cue sounds. They cover reaction time and
/// audio delay, so they are adjustable in Settings and should be tuned on the real game.
#[derive(Clone, Copy, Debug)]
pub struct Leads {
    pub brake: f32,
    pub steer: f32,
    pub throttle: f32,
}

impl Default for Leads {
    fn default() -> Self {
        Self { brake: 0.25, steer: 0.20, throttle: 0.15 }
    }
}

impl Leads {
    fn get(&self, k: CueKind) -> f32 {
        match k {
            CueKind::Brake => self.brake,
            CueKind::Steer => self.steer,
            CueKind::Throttle => self.throttle,
        }
    }
}

#[derive(Clone, Copy)]
struct Cue {
    dist: f32,
    kind: CueKind,
}

#[derive(Default)]
pub struct CueEngine {
    cues: Vec<Cue>,
    fired: Vec<bool>,
    last_dist: f32,
    source_ms: u32,
    pub leads: Leads,
}

impl CueEngine {
    pub fn set_reference(&mut self, lap: &Lap) {
        if lap.time_ms == self.source_ms && !self.cues.is_empty() {
            return;
        }
        self.source_ms = lap.time_ms;
        self.cues.clear();
        for c in corners(lap) {
            self.cues.push(Cue { dist: c.brake_start, kind: CueKind::Brake });
            if let Some(t) = c.turn_in {
                self.cues.push(Cue { dist: t, kind: CueKind::Steer });
            }
            self.cues.push(Cue { dist: c.throttle_on, kind: CueKind::Throttle });
        }
        self.cues.sort_by(|a, b| a.dist.partial_cmp(&b.dist).unwrap_or(std::cmp::Ordering::Equal));
        self.fired = vec![false; self.cues.len()];
    }

    /// Distance ahead to the next braking point of the reference lap, wrapping past the line.
    pub fn next_brake_distance(&self, dist: f32, track_len: f32) -> Option<f32> {
        let mut best: Option<f32> = None;
        for c in self.cues.iter().filter(|c| c.kind == CueKind::Brake) {
            let mut d = c.dist - dist;
            if d < 0.0 {
                if track_len <= 0.0 {
                    continue;
                }
                d += track_len;
            }
            best = Some(best.map_or(d, |b| b.min(d)));
        }
        best
    }

    pub fn cue_count(&self) -> usize {
        self.cues.len()
    }

    /// Feed the current lap distance and speed. Returns the cues that should sound now.
    pub fn update(&mut self, dist: f32, speed_kph: f32) -> Vec<CueKind> {
        let mut out = Vec::new();
        if dist < self.last_dist - 500.0 {
            self.fired.iter_mut().for_each(|f| *f = false); // new lap
        }
        let mps = speed_kph / 3.6;
        for (i, cue) in self.cues.iter().enumerate() {
            let at = cue.dist - mps * self.leads.get(cue.kind);
            // Fire when crossing the trigger point, but not after a big jump such as a flashback.
            if !self.fired[i] && self.last_dist < at && dist >= at && dist - at < 60.0 {
                self.fired[i] = true;
                out.push(cue.kind);
            }
        }
        self.last_dist = dist;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::lap::Sample;
    use super::*;

    fn reference() -> Lap {
        let samples = (0..400)
            .map(|k| {
                let d = k as f32 * 5.0;
                let (speed, throttle, brake, steer) = match d {
                    d if d < 1000.0 => (300.0, 1.0, 0.0, 0.0),
                    d if d < 1100.0 => (300.0 - (d - 1000.0) * 2.2, 0.0, 1.0, if d >= 1080.0 { 0.3 } else { 0.0 }),
                    d if d < 1180.0 => (80.0, 0.0, 0.0, 0.6),
                    d => (80.0 + (d - 1180.0) * 0.3, 1.0, 0.0, 0.0),
                };
                Sample { dist: d, speed, throttle, brake, steer, ..Default::default() }
            })
            .collect();
        Lap { samples, time_ms: 90_000, num: 1 }
    }

    #[test]
    fn fires_each_cue_once_just_before_the_point() {
        let mut e = CueEngine::default();
        e.set_reference(&reference());
        assert_eq!(e.cue_count(), 3);
        let mut heard = Vec::new();
        let mut d = 900.0;
        while d < 1300.0 {
            // 300 kph is 83 m/s, so at 30 Hz the car moves about 2.8 m per tick.
            let speed = if d < 1000.0 { 300.0 } else { 100.0 };
            for k in e.update(d, speed) {
                heard.push((k, d));
            }
            d += 2.8;
        }
        let kinds: Vec<_> = heard.iter().map(|h| h.0).collect();
        assert_eq!(kinds, vec![CueKind::Brake, CueKind::Steer, CueKind::Throttle]);
        // Brake cue: 0.25 s at 300 kph is about 21 m before the 1000 m brake point.
        assert!((heard[0].1 - 979.0).abs() < 4.0, "{:?}", heard[0]);
    }

    #[test]
    fn next_brake_distance_wraps_around_the_line() {
        let mut e = CueEngine::default();
        assert_eq!(e.next_brake_distance(100.0, 5000.0), None);
        e.set_reference(&reference()); // one braking zone starting at 1000 m
        assert_eq!(e.next_brake_distance(400.0, 5000.0), Some(600.0));
        assert_eq!(e.next_brake_distance(1500.0, 5000.0), Some(4500.0));
        assert_eq!(e.next_brake_distance(1500.0, 0.0), None);
    }

    #[test]
    fn rearms_on_a_new_lap_and_ignores_jumps() {
        let mut e = CueEngine::default();
        e.set_reference(&reference());
        for d in [0.0, 990.0, 1000.0, 1300.0] {
            e.update(d, 200.0);
        }
        e.update(10.0, 200.0); // crossed the line
        let mut n = 0;
        let mut d = 10.0;
        while d < 1000.0 {
            n += e.update(d, 200.0).len();
            d += 3.0;
        }
        assert_eq!(n, 1, "brake cue re-armed");
        // A jump straight past a cue (flashback or resume) must not fire it.
        let mut e2 = CueEngine::default();
        e2.set_reference(&reference());
        e2.update(500.0, 200.0);
        assert!(e2.update(1500.0, 200.0).is_empty());
    }
}
