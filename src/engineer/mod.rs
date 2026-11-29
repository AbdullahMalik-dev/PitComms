//! The race engineer: a thread that watches the shared game state and decides what to say.
//!
//! All radio calls come from rules, so they are instant and work offline. The AI provider is
//! only used for the chat box and for answering the driver, where wording and reasoning matter.

pub mod compare;
pub mod control;
pub mod cues;
pub mod drs;
pub mod finish;
pub mod fuel;
pub mod lap;
pub mod laps;
pub mod phrases;
pub mod pit;
pub mod recorder;
pub mod store;
pub mod strategy;
pub mod timetrial;

use crate::settings::{GameMode, Settings};
use crate::state::GameState;
use crate::telemetry::tracks;
use control::Controls;
use cues::{CueEngine, CueKind, Leads};
use laps::LapBook;
use pit::PitAdvice;
use recorder::Recorder;
use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use strategy::{is_race, Call, StratCfg, Strategy, Topic};
use timetrial::{Finding, SetupHints};

pub enum AudioCmd {
    Speak { text: String, urgent: bool },
    /// Cue kind and volume, 0.0 to 1.0.
    Beep(CueKind, f32),
}

/// What the UI shows. Written by the engineer thread, read by the UI.
#[derive(Default, Clone)]
pub struct EngineerView {
    pub log: VecDeque<String>,
    /// Slot 0 is the player, slot 1 the second driver in a two player career.
    pub pit: [Option<PitAdvice>; 2],
    pub team_text: String,
    pub findings: Vec<Finding>,
    pub laps_recorded: u32,
    pub best_ms: Option<u32>,
    pub locks: (u32, u32),
    pub cue_count: usize,
    pub track_name: String,
    /// Last clean lap against the personal best and each imported reference lap.
    pub compares: Vec<(String, compare::Comparison)>,
    /// Where each cue fired on the last clean lap, as (lap distance, kind). Drawn on the graphs so
    /// the beeps can be checked against the real brake, steering and throttle traces.
    pub fired: Vec<(f32, CueKind)>,
    pub last_lap_ms: u32,
    pub stored_best_ms: Option<u32>,
    pub refs_dir: Option<std::path::PathBuf>,
}

pub fn session_name(t: u8) -> &'static str {
    match t {
        1..=4 => "Practice",
        5..=9 => "Qualifying",
        10..=14 => "Sprint shootout",
        15..=17 => "Race",
        18 => "Time trial",
        _ => "Unknown session",
    }
}

/// What the engineer does in each kind of session.
pub fn session_focus(t: u8) -> &'static str {
    match t {
        1..=4 => "Practice: lap review after every clean lap and comparison with your best. No race calls and no pit calls.",
        5..=9 | 10..=14 => "Qualifying: lap review and comparison with your best. No race calls and no pit calls.",
        15..=17 => "Race: pit advice, strategy calls, brake bias, fuel and team calls.",
        18 => "Time trial: lap review and comparison with your best and with any imported reference.",
        _ => "Waiting for the game to report the session.",
    }
}

pub fn fmt_lap(ms: u32) -> String {
    format!("{}:{:06.3}", ms / 60_000, (ms % 60_000) as f32 / 1000.0)
}

fn spoken_lap(ms: u32) -> String {
    let (m, s) = (ms / 60_000, (ms % 60_000) as f32 / 1000.0);
    if m == 0 { format!("{s:.3} seconds") } else { format!("{m} minute {s:.3}") }
}

struct Radio {
    audio: Sender<AudioCmd>,
    view: Arc<Mutex<EngineerView>>,
    last: HashMap<Topic, Instant>,
}

impl Radio {
    fn say(&mut self, c: Call, tts: bool, ctl: &Controls) {
        let muted = if ctl.mute_all { !c.urgent } else { ctl.is_muted(c.topic) };
        if muted {
            return;
        }
        let boost = if ctl.is_boosted(c.topic) { 3 } else { 1 };
        let gap = Duration::from_secs(match c.topic {
            Topic::Pit => 15,
            Topic::Wing | Topic::Defend => 20,
            Topic::Push => 25,
            Topic::Bias | Topic::Team => 30,
            Topic::Fuel | Topic::Tyres => 60,
            Topic::Ers => 90,
            Topic::Info => 120,
            Topic::Drs => 8,
            Topic::Brief => 20,
        } / boost);
        if !c.urgent && self.last.get(&c.topic).map_or(false, |t| t.elapsed() < gap) {
            return;
        }
        self.last.insert(c.topic, Instant::now());
        self.speak(&c.text, c.urgent, tts);
    }

    fn speak(&self, text: &str, urgent: bool, tts: bool) {
        if let Ok(mut v) = self.view.lock() {
            v.log.push_back(text.to_string());
            while v.log.len() > 200 {
                v.log.pop_front();
            }
        }
        if tts {
            let _ = self.audio.send(AudioCmd::Speak { text: text.to_string(), urgent });
        }
    }
}

fn hints(s: &GameState, locks: (u32, u32)) -> SetupHints {
    let t = &s.telem[s.me()];
    let avg = |a: u8, b: u8| (a as f32 + b as f32) / 2.0;
    // Per-wheel arrays are ordered rear left, rear right, front left, front right.
    SetupHints {
        front_locks: locks.0,
        rear_locks: locks.1,
        front_inner_c: avg(t.tyre_inner[2], t.tyre_inner[3]),
        rear_inner_c: avg(t.tyre_inner[0], t.tyre_inner[1]),
        brake_bias: s.status[s.me()].brake_bias,
    }
}

pub fn spawn(state: Arc<Mutex<GameState>>, settings: Arc<Mutex<Settings>>, view: Arc<Mutex<EngineerView>>, audio: Sender<AudioCmd>, controls: Arc<Mutex<Controls>>) {
    let _ = std::thread::Builder::new().name("engineer".into()).spawn(move || {
        let mut rec = Recorder::default();
        let mut cue_engine = CueEngine::default();
        let mut strat = Strategy::default();
        let mut radio = Radio { audio: audio.clone(), view: view.clone(), last: HashMap::new() };
        let mut analysed = 0u32;
        let mut last_best = 0u32;
        let mut book = LapBook::default();
        let mut saved = 0u32;
        let mut prev_lap_num = 0u8;
        let mut fired_cur: Vec<(f32, CueKind)> = Vec::new();
        let mut drs_guard = drs::DrsGuard::default();
        let mut last_briefed = 0u8;
        let mut final_seen = 0u64;
        let mut event_seen = 0u64;
        let mut last_tick = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(33));
            let snap = match state.lock() {
                Ok(s) => s.clone(),
                Err(_) => continue,
            };
            let set = match settings.lock() {
                Ok(s) => s.clone(),
                Err(_) => continue,
            };
            if !snap.connected() {
                continue;
            }
            rec.update(&snap);
            strat.on_frame(&snap);
            cue_engine.leads = Leads { brake: set.cue_lead_brake, steer: set.cue_lead_steer, throttle: set.cue_lead_throttle };

            let tid = snap.session.track_id;
            if book.set_track(tid, &store::root(), &tracks::key(tid)) {
                rec.reset_laps();
                saved = 0;
                last_best = 0;
                if let Ok(mut v) = view.lock() {
                    v.track_name = tracks::name(tid);
                    v.compares.clear();
                    v.fired.clear();
                    v.refs_dir = book.refs_dir();
                }
            }
            let mut lap_result = None;
            if rec.completed != saved {
                saved = rec.completed;
                if let Some(lap) = rec.recent.last() {
                    lap_result = Some(book.on_clean_lap(lap));
                }
            }
            if let Some(b) = book.cue_reference(rec.best.as_ref()) {
                if b.time_ms != last_best {
                    last_best = b.time_ms;
                    cue_engine.set_reference(b);
                }
            }
            let me = snap.me();
            let (l, t) = (snap.laps[me], snap.telem[me]);
            if l.lap_num != prev_lap_num {
                prev_lap_num = l.lap_num;
                if let Ok(mut v) = view.lock() {
                    v.fired = if lap_result.is_some() { std::mem::take(&mut fired_cur) } else { v.fired.clone() };
                }
                fired_cur.clear();
            }
            for k in cue_engine.update(l.lap_distance, t.speed_kph as f32) {
                if l.pit_status == 0 {
                    fired_cur.push((l.lap_distance, k));
                }
                let on = match k {
                    CueKind::Brake => set.beep_brake,
                    CueKind::Steer => set.beep_steer,
                    CueKind::Throttle => set.beep_throttle,
                };
                if on && l.pit_status == 0 {
                    let _ = audio.send(AudioCmd::Beep(k, set.beep_volume));
                }
            }

            let ctl = controls.lock().map(|c| c.clone()).unwrap_or_default();
            let cfg = StratCfg {
                pit_advice: set.pit_advice,
                team_mode: set.mode == GameMode::TwoPlayerCareer && snap.secondary.is_some(),
                wear_limit: ctl.wear_limit.unwrap_or(set.wear_limit),
                pit_loss_s: ctl.pit_loss_s.unwrap_or(set.pit_loss_s),
                ignore_fuel_label: ctl.ignore_fuel_label,
            };

            // Briefing for the next lap, spoken on a straight shortly before the line.
            let track_len = snap.session.track_length as f32;
            if is_race(&snap) && track_len > 0.0 && l.pit_status == 0 {
                let to_line = track_len - l.lap_distance;
                let target = if to_line <= 700.0 { l.lap_num.saturating_add(1) } else if l.lap_distance < 300.0 { l.lap_num } else { 0 };
                let run = cue_engine.next_brake_distance(l.lap_distance, track_len);
                let clear = t.brake < 0.05 && t.throttle > 0.7 && t.speed_kph > 120 && run.map_or(true, |m| m >= 150.0);
                if target >= 2 && target != last_briefed && clear {
                    last_briefed = target;
                    if let Some(text) = strat.briefing(&snap, &cfg) {
                        radio.say(Call { topic: Topic::Brief, text, urgent: false }, set.tts_enabled, &ctl);
                    }
                }
            }

            // End of race: chequered flag and the result.
            if snap.event_seq != event_seen {
                event_seen = snap.event_seq;
                if snap.last_event == Some(*b"CHQF") && is_race(&snap) {
                    radio.speak("Chequered flag. Bring it home and look after the car.", false, set.tts_enabled);
                }
            }
            if snap.final_seq != final_seen {
                final_seen = snap.final_seq;
                if let (true, Some(res)) = (is_race(&snap), snap.final_class.as_ref()) {
                    let mine = res[me];
                    if mine.position > 0 {
                        radio.speak(&finish::congratulation(mine.position, mine.grid, mine.result_status), false, set.tts_enabled);
                        if cfg.team_mode {
                            if let Some(other) = snap.secondary.map(|i| res[i]).filter(|o| o.position > 0) {
                                let pts = mine.points as u32 + other.points as u32;
                                radio.speak(&format!("Driver two finished P{}. {}", other.position, finish::team_line(pts)), false, set.tts_enabled);
                            }
                        }
                    }
                }
            }

            // DRS or overtake mode: only when the straight ahead is long enough to use it.
            if is_race(&snap) && l.pit_status == 0 {
                let st = snap.status[me];
                let input = drs::DrsInput {
                    allowed: st.drs_allowed,
                    active: t.drs,
                    throttle: t.throttle,
                    brake: t.brake,
                    speed_kph: t.speed_kph as f32,
                    next_brake_m: cue_engine.next_brake_distance(l.lap_distance, snap.session.track_length as f32),
                };
                if drs_guard.update(&input) {
                    let ctl = controls.lock().map(|c| c.clone()).unwrap_or_default();
                    radio.say(Call { topic: Topic::Drs, text: drs::wording(snap.format).to_string(), urgent: false }, set.tts_enabled, &ctl);
                }
            }

            // Lap review in practice, qualifying and time trial, using the last one or two clean laps.
            if let Some(r) = &lap_result {
                if let Ok(mut v) = view.lock() {
                    v.last_lap_ms = rec.recent.last().map_or(0, |l| l.time_ms);
                    v.stored_best_ms = book.stored_best.as_ref().map(|b| b.time_ms);
                    v.compares = r.compares.clone();
                }
            }
            if !is_race(&snap) && rec.completed != analysed && !rec.recent.is_empty() {
                analysed = rec.completed;
                let mut findings = timetrial::analyse(&rec.recent, &hints(&snap, strat.lock_counts()));
                if let Some(r) = &lap_result {
                    findings.extend(r.findings.iter().cloned());
                    findings.sort_by(|a, b| b.severity.cmp(&a.severity));
                }
                strat.reset_locks();
                let time = rec.recent.last().map_or(0, |l| l.time_ms);
                let mut speech = vec![format!("Lap time {}.", spoken_lap(time))];
                match lap_result.as_ref().and_then(|r| r.vs_best_s.map(|d| (d, r.is_best))) {
                    Some((d, true)) => speech.push(format!("New personal best, {:.3} faster.", d.abs())),
                    Some((d, false)) => speech.push(format!("{:.3} off your best.", d.abs())),
                    None => {}
                }
                if findings.is_empty() {
                    speech.push("Clean lap, nothing stands out.".to_string());
                }
                speech.extend(findings.iter().take(3).map(|f| f.text.clone()));
                for line in &speech {
                    radio.speak(line, false, set.tts_enabled);
                }
                if let Ok(mut v) = view.lock() {
                    v.findings = findings;
                }
            }

            if last_tick.elapsed() >= Duration::from_secs(1) {
                last_tick = Instant::now();
                for c in strat.tick(&snap, &cfg) {
                    radio.say(c, set.tts_enabled, &ctl);
                }
                if let Ok(mut v) = view.lock() {
                    v.pit = [strat.cars[0].advice.clone(), strat.cars[1].advice.clone()];
                    v.team_text = strat.team_text.clone();
                    v.laps_recorded = rec.completed;
                    v.best_ms = rec.best.as_ref().map(|b| b.time_ms);
                    v.locks = strat.lock_counts();
                    v.cue_count = cue_engine.cue_count();
                }
            }
        }
    });
}

/// A plain-text summary of the live situation, given to the AI provider with every chat message.
pub fn live_context(s: &GameState, v: &EngineerView) -> String {
    let me = s.me();
    let (l, st, d) = (s.laps[me], s.status[me], s.damage[me]);
    let mut o = String::new();
    let _ = writeln!(o, "Session: {} at {}, lap {} of {}, position P{}.", session_name(s.session.session_type), crate::telemetry::tracks::name(s.session.track_id), l.lap_num, s.session.total_laps, l.position);
    let _ = writeln!(o, "Gap to car ahead {} ms. Last lap {}.", l.delta_front_ms, if l.last_lap_ms > 0 { fmt_lap(l.last_lap_ms) } else { "none".into() });
    let w = d.tyre_wear;
    let _ = writeln!(o, "Tyre wear percent RL {:.0}, RR {:.0}, FL {:.0}, FR {:.0}. Tyre age {} laps.", w[0], w[1], w[2], w[3], st.tyre_age_laps);
    let _ = writeln!(o, "Fuel remaining {:.1} laps. ERS store {:.0} percent. Brake bias {}.", st.fuel_laps_remaining, st.ers_store / 40_000.0, st.brake_bias);
    let _ = writeln!(o, "Wing damage front left {}, front right {}, rear {} percent.", d.fl_wing, d.fr_wing, d.rear_wing);
    if let Some(p) = &v.pit[0] {
        let _ = writeln!(o, "Pit advice: {} {}", p.headline, p.wing_note.clone().unwrap_or_default());
    }
    if !v.team_text.is_empty() {
        let _ = writeln!(o, "{}", v.team_text);
    }
    for f in v.findings.iter().take(6) {
        let _ = writeln!(o, "Lap finding: {}", f.text);
    }
    let recent: Vec<_> = v.log.iter().rev().take(5).rev().cloned().collect();
    if !recent.is_empty() {
        let _ = writeln!(o, "Recent radio calls: {}", recent.join(" / "));
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_names_and_focus() {
        for (t, name) in [(1, "Practice"), (4, "Practice"), (5, "Qualifying"), (9, "Qualifying"), (10, "Sprint shootout"), (15, "Race"), (17, "Race"), (18, "Time trial"), (0, "Unknown session")] {
            assert_eq!(session_name(t), name, "{t}");
        }
        assert!(session_focus(15).contains("pit advice") && session_focus(18).starts_with("Time trial"));
        assert!(session_focus(7).contains("No race calls"));
        assert_eq!(fmt_lap(91_234), "1:31.234");
        assert_eq!(fmt_lap(59_000), "0:59.000");
    }
}
