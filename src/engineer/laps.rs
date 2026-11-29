//! Lap book: ties the per-track store, imported reference laps and the comparison together.
//! Standard library only.

use super::compare::{compare, Comparison};
use super::lap::Lap;
use super::store::TrackStore;
use super::timetrial::Finding;
use std::path::PathBuf;

const MIN_TURN_LOSS_S: f32 = 0.08;

#[derive(Default)]
pub struct LapResult {
    pub is_best: bool,
    /// Seconds slower (positive) or faster (negative) than the personal best before this lap.
    pub vs_best_s: Option<f32>,
    pub compares: Vec<(String, Comparison)>,
    pub findings: Vec<Finding>,
}

#[derive(Default)]
pub struct LapBook {
    track_id: Option<i8>,
    store: Option<TrackStore>,
    pub stored_best: Option<Lap>,
    pub refs: Vec<(String, Lap)>,
}

impl LapBook {
    /// Call every frame with the current track id. Reloads only when the track changes.
    /// Returns true when the track changed.
    pub fn set_track(&mut self, id: i8, base: &std::path::Path, key: &str) -> bool {
        if self.track_id == Some(id) {
            return false;
        }
        self.track_id = Some(id);
        if id < 0 {
            self.store = None;
            self.stored_best = None;
            self.refs.clear();
            return true;
        }
        let s = TrackStore::new(base, key);
        self.stored_best = s.best();
        self.refs = s.references();
        self.store = Some(s);
        true
    }

    pub fn refs_dir(&self) -> Option<PathBuf> {
        self.store.as_ref().map(|s| s.refs_dir())
    }

    pub fn reload_refs(&mut self) {
        if let Some(s) = &self.store {
            self.refs = s.references();
        }
    }

    /// The lap the beep cues follow: the faster of the stored best and this session's best.
    pub fn cue_reference<'a>(&'a self, session_best: Option<&'a Lap>) -> Option<&'a Lap> {
        match (self.stored_best.as_ref(), session_best) {
            (Some(a), Some(b)) => Some(if b.time_ms > 0 && b.time_ms < a.time_ms { b } else { a }),
            (a, b) => a.or(b),
        }
    }

    pub fn on_clean_lap(&mut self, lap: &Lap) -> LapResult {
        let prev = self.stored_best.clone();
        let is_best = self.store.as_ref().map_or(false, |s| s.save(lap).unwrap_or(false));
        if is_best {
            self.stored_best = Some(lap.clone());
        }
        let mut compares = Vec::new();
        if let Some(c) = prev.as_ref().and_then(|p| compare(lap, p)) {
            compares.push(("Personal best".to_string(), c));
        }
        for (name, r) in &self.refs {
            if let Some(c) = compare(lap, r) {
                compares.push((format!("Reference: {name}"), c));
            }
        }
        let vs_best_s = prev.as_ref().filter(|p| p.time_ms > 0 && lap.time_ms > 0).map(|p| (lap.time_ms as f32 - p.time_ms as f32) / 1000.0);
        let mut findings = Vec::new();
        if let Some((name, c)) = compares.first() {
            let mut t: Vec<_> = c.turns.iter().filter(|t| t.delta_s > MIN_TURN_LOSS_S).collect();
            t.sort_by(|a, b| b.delta_s.partial_cmp(&a.delta_s).unwrap_or(std::cmp::Ordering::Equal));
            for turn in t.into_iter().take(2) {
                findings.push(Finding {
                    severity: if turn.delta_s > 0.25 { 3 } else { 2 },
                    text: format!("T{}: lost {:.2} s against {}.", turn.turn, turn.delta_s, name.to_lowercase()),
                });
            }
        }
        if let Some((name, c)) = compares.first() {
            let line = name.strip_prefix("Reference: ").unwrap_or(name).to_lowercase();
            let mut wide: Vec<_> = c.turns.iter().filter_map(|t| t.apex_offset_m.map(|o| (t.turn, o))).filter(|(_, o)| o.abs() > 1.0).collect();
            wide.sort_by(|a, b| b.1.abs().partial_cmp(&a.1.abs()).unwrap_or(std::cmp::Ordering::Equal));
            for (turn, o) in wide.into_iter().take(2) {
                findings.push(Finding {
                    severity: if o.abs() > 2.0 { 2 } else { 1 },
                    text: format!("T{turn}: apex was {:.1} m {} of the {line} line.", o.abs(), if o > 0.0 { "right" } else { "left" }),
                });
            }
        }
        LapResult { is_best, vs_best_s, compares, findings }
    }
}

#[cfg(test)]
mod tests {
    use super::super::lap::Sample;
    use super::*;

    fn lap(time_ms: u32, num: u8, slow_turn: bool) -> Lap {
        let samples = (0..1000)
            .map(|k| {
                let d = k as f32 * 5.0;
                let brake = if (1000.0..1100.0).contains(&d) { 1.0 } else { 0.0 };
                let speed = if slow_turn && (1000.0..1300.0).contains(&d) { 150.0 } else { 200.0 };
                Sample { dist: d, speed, throttle: 1.0 - brake, brake, steer: 0.0, ..Default::default() }
            })
            .collect();
        Lap { samples, time_ms, num }
    }

    fn tmp(n: &str) -> PathBuf {
        std::env::temp_dir().join(format!("pwbook_{}_{n}", std::process::id()))
    }

    #[test]
    fn first_lap_has_no_comparison_then_losses_are_named_by_turn() {
        let d = tmp("a");
        let mut b = LapBook::default();
        assert!(b.set_track(3, &d, "3-sakhir"));
        assert!(!b.set_track(3, &d, "3-sakhir"));
        let r1 = b.on_clean_lap(&lap(89_900, 1, false));
        assert!(r1.is_best && r1.vs_best_s.is_none() && r1.compares.is_empty());
        let r2 = b.on_clean_lap(&lap(91_700, 2, true));
        assert!(!r2.is_best);
        assert!((r2.vs_best_s.unwrap() - 1.8).abs() < 1e-3);
        assert_eq!(r2.compares[0].0, "Personal best");
        assert!(r2.findings[0].text.starts_with("T1: lost") && r2.findings[0].text.contains("personal best"), "{:?}", r2.findings);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn best_survives_a_restart_and_track_change_reloads() {
        let d = tmp("b");
        let mut b = LapBook::default();
        b.set_track(3, &d, "3-sakhir");
        b.on_clean_lap(&lap(90_000, 1, false));
        let mut fresh = LapBook::default();
        fresh.set_track(3, &d, "3-sakhir");
        assert_eq!(fresh.stored_best.as_ref().unwrap().time_ms, 90_000);
        assert!(fresh.set_track(5, &d, "5-monaco"));
        assert!(fresh.stored_best.is_none());
        assert!(fresh.set_track(-1, &d, "x") && fresh.refs_dir().is_none());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn cue_reference_prefers_the_faster_lap() {
        let mut b = LapBook::default();
        b.stored_best = Some(lap(90_000, 1, false));
        assert_eq!(b.cue_reference(Some(&lap(89_000, 2, false))).unwrap().time_ms, 89_000);
        assert_eq!(b.cue_reference(Some(&lap(91_000, 2, false))).unwrap().time_ms, 90_000);
        assert_eq!(b.cue_reference(None).unwrap().time_ms, 90_000);
        assert!(LapBook::default().cue_reference(None).is_none());
    }
}
