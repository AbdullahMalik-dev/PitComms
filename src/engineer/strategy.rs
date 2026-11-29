//! Race strategy rules: pit calls, push or conserve, fuel, brake bias from lockups and, in a two
//! player career, team calls. Pure rules over `GameState`, no audio or UI. Thresholds are
//! constants near the top of each rule so they are easy to tune.

use super::fuel::FuelModel;
use super::phrases;
use super::pit::{PitAdvice, PitInputs, StintTracker, Urgency};
use crate::state::GameState;
use std::time::{Duration, Instant};

/// Wheel slip ratio below which a braking wheel counts as locked. Verify against a real lockup.
pub const LOCK_SLIP: f32 = -0.3;
const POINTS: [u8; 10] = [25, 18, 15, 12, 10, 8, 6, 4, 2, 1];
const DRS_RANGE_MS: u32 = 1000;
const COMFORTABLE_MS: u32 = 3500;
/// ERS store below this many joules (about 10 percent of the 4 MJ battery) counts as low.
const ERS_LOW_J: f32 = 400_000.0;

pub fn is_race(s: &GameState) -> bool {
    matches!(s.session.session_type, 15..=17)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Topic {
    Pit,
    Wing,
    Push,
    Defend,
    Fuel,
    Tyres,
    Ers,
    Bias,
    Team,
    Info,
    Drs,
    Brief,
}

#[derive(Clone, Debug)]
pub struct Call {
    pub topic: Topic,
    pub text: String,
    pub urgent: bool,
}

fn call(topic: Topic, text: impl Into<String>, urgent: bool) -> Call {
    Call { topic, text: text.into(), urgent }
}

#[derive(Clone, Copy)]
pub struct StratCfg {
    pub pit_advice: bool,
    pub team_mode: bool,
    pub wear_limit: f32,
    pub pit_loss_s: f32,
    /// Ignore the game's laps-of-fuel label and use the tank level instead.
    pub ignore_fuel_label: bool,
}

#[derive(Default, Clone)]
pub struct CarCtx {
    stint: StintTracker,
    last_lap: u8,
    /// Gap to the car ahead, in ms, at the start of each recent lap.
    gap_hist: Vec<u32>,
    pub advice: Option<PitAdvice>,
    pit_call_lap: u8,
    wing_bucket: u8,
    seen_advice: bool,
    last_urgency: Urgency,
    last_box_by: Option<u8>,
    last_wing_box: Option<bool>,
}

#[derive(Default)]
pub struct Strategy {
    /// Slot 0 is the player, slot 1 the second driver in a two player career.
    pub cars: [CarCtx; 2],
    pub team_text: String,
    lock_front: u32,
    lock_rear: u32,
    last_lock_front: Option<Instant>,
    last_lock_rear: Option<Instant>,
    bias_lap: u8,
    team_call_lap: u8,
    fuel: FuelModel,
    fuel_note: bool,
}

fn debounce(last: &mut Option<Instant>) -> bool {
    let now = Instant::now();
    if last.map_or(true, |l| now.duration_since(l) > Duration::from_millis(400)) {
        *last = Some(now);
        true
    } else {
        false
    }
}

fn label(c: &StratCfg, k: usize) -> &'static str {
    match (c.team_mode, k) {
        (false, _) => "",
        (true, 0) => "Driver one, ",
        (true, _) => "Driver two, ",
    }
}

impl Strategy {
    /// Call on every engineer frame. Counts front and rear lockups under braking.
    pub fn on_frame(&mut self, s: &GameState) {
        let t = &s.telem[s.me()];
        if t.brake > 0.2 && t.speed_kph > 60 {
            // The game orders per-wheel arrays rear left, rear right, front left, front right.
            if s.slip[2].min(s.slip[3]) <= LOCK_SLIP && debounce(&mut self.last_lock_front) {
                self.lock_front += 1;
            }
            if s.slip[0].min(s.slip[1]) <= LOCK_SLIP && debounce(&mut self.last_lock_rear) {
                self.lock_rear += 1;
            }
        }
    }

    pub fn lock_counts(&self) -> (u32, u32) {
        (self.lock_front, self.lock_rear)
    }

    pub fn reset_locks(&mut self) {
        self.lock_front = 0;
        self.lock_rear = 0;
    }

    /// Call about once a second.
    pub fn tick(&mut self, s: &GameState, c: &StratCfg) -> Vec<Call> {
        let mut out = Vec::new();
        let drivers = [Some(s.me()), if c.team_mode { s.secondary } else { None }];
        for (k, idx) in drivers.iter().enumerate() {
            if let Some(i) = idx {
                self.update_car(k, *i, s, c);
            }
        }
        let me = s.laps[s.me()];
        if me.position == 0 || me.pit_status != 0 {
            return out;
        }
        // Pit advice is for races. Practice, qualifying and time trial have no pit decisions to make.
        if c.pit_advice && is_race(s) {
            for (k, idx) in drivers.iter().enumerate() {
                if let Some(i) = idx {
                    self.pit_calls(k, *i, s, c, &mut out);
                }
            }
        }
        if is_race(s) {
            self.race_calls(s, c, &mut out);
            self.bias_calls(s, &mut out);
            if c.team_mode {
                self.team_calls(s, c, &mut out);
            }
        }
        out
    }

    /// A short spoken briefing for the lap about to start: pit decision, brake bias and strategy.
    pub fn briefing(&self, s: &GameState, c: &StratCfg) -> Option<String> {
        if !is_race(s) {
            return None;
        }
        let me = s.me();
        let l = s.laps[me];
        if l.position == 0 {
            return None;
        }
        let total = s.session.total_laps;
        let next = l.lap_num as u16 + 1;
        if total > 0 && next > total as u16 {
            return None;
        }
        let who = label(c, 0);
        let mut parts: Vec<String> = Vec::new();
        parts.push(if total > 0 && next == total as u16 { format!("{who}Last lap.") } else if total > 0 { format!("{who}Lap {next} of {total}.") } else { format!("{who}Lap {next}.") });
        let adv = self.cars[0].advice.as_ref();
        if c.pit_advice {
            if let Some(a) = adv {
                parts.push(match (a.urgency, a.box_by_lap) {
                    (Urgency::Now, _) => "Pit: box this lap.".to_string(),
                    (Urgency::Soon, Some(b)) => format!("Pit: box soon, latest lap {b}."),
                    (Urgency::Soon, None) => "Pit: box soon.".to_string(),
                    (Urgency::None, Some(b)) => format!("Pit: stay out, latest box lap {b}."),
                    (Urgency::None, None) => "Pit: no stop needed.".to_string(),
                });
            }
        }
        let bias = s.status[me].brake_bias;
        let (f, r) = (self.lock_front, self.lock_rear);
        parts.push(if f > r + 2 {
            format!("Brake bias {bias}, move it rearward one point.")
        } else if r > f + 2 {
            format!("Brake bias {bias}, move it forward one point.")
        } else {
            format!("Brake bias {bias}, no change.")
        });
        let gap_ahead = if l.position > 1 && l.delta_front_ms > 0 { Some(l.delta_front_ms) } else { None };
        let gap_behind = s.car_behind(me).map(|b| s.laps[b].delta_front_ms).filter(|g| *g > 0);
        let st = s.status[me];
        let remaining = if total > 0 { total as f32 - l.lap_num as f32 } else { 0.0 };
        let fuel_short = self.fuel.view(st.fuel_in_tank, st.fuel_laps_remaining, c.ignore_fuel_label).own.map_or(false, |f| remaining > 0.0 && f < remaining - 0.2);
        let tyres_fading = adv.map_or(false, |a| a.wear_pct >= c.wear_limit * 0.85 && a.box_by_lap.is_some());
        parts.push(if gap_behind.map_or(false, |g| g < 1000) {
            "Strategy: defend, the car behind is within a second.".to_string()
        } else if let Some(g) = gap_ahead.filter(|g| *g < 1500) {
            format!("Strategy: attack, the car ahead is {:.1} seconds away.", g as f32 / 1000.0)
        } else if fuel_short {
            "Strategy: save fuel, lift and coast.".to_string()
        } else if tyres_fading {
            "Strategy: conserve the tyres and be smooth.".to_string()
        } else {
            "Strategy: manage the pace, gaps are comfortable.".to_string()
        });
        if c.team_mode && !self.team_text.is_empty() {
            parts.push(self.team_text.clone());
        }
        Some(parts.join(" "))
    }

    fn update_car(&mut self, k: usize, i: usize, s: &GameState, c: &StratCfg) {
        let l = s.laps[i];
        let d = s.damage[i];
        let wear = d.tyre_wear.iter().cloned().fold(0.0, f32::max);
        let ctx = &mut self.cars[k];
        if l.lap_num != ctx.last_lap {
            ctx.last_lap = l.lap_num;
            ctx.stint.on_lap(l.num_pit_stops, l.lap_num, wear);
            if k == 0 {
                self.fuel.on_lap(l.num_pit_stops, l.lap_num, s.status[i].fuel_in_tank);
            }
            ctx.gap_hist.push(l.delta_front_ms);
            if ctx.gap_hist.len() > 6 {
                ctx.gap_hist.remove(0);
            }
        }
        ctx.advice = Some(ctx.stint.advise(&PitInputs {
            lap: l.lap_num,
            total_laps: s.session.total_laps,
            wear_max: wear,
            front_wing: d.fl_wing.max(d.fr_wing),
            rear_wing: d.rear_wing,
            safety_car: s.session.safety_car,
            pit_loss_s: c.pit_loss_s,
            wear_limit: c.wear_limit,
        }));
    }

    fn pit_calls(&mut self, k: usize, i: usize, s: &GameState, c: &StratCfg, out: &mut Vec<Call>) {
        let l = s.laps[i];
        let d = s.damage[i];
        let who = label(c, k);
        let ctx = &mut self.cars[k];
        let Some(adv) = ctx.advice.clone() else { return };
        let bucket = d.fl_wing.max(d.fr_wing).max(d.rear_wing) / 10;
        if bucket >= 1 && bucket != ctx.wing_bucket {
            ctx.wing_bucket = bucket;
            if let Some(n) = &adv.wing_note {
                out.push(call(Topic::Wing, format!("{who}{n}"), adv.urgency == Urgency::Now));
            }
        } else if bucket == 0 {
            ctx.wing_bucket = 0;
        }
        // Say so when the decision changes, so the driver is not left acting on an old call.
        let (prev_u, prev_b, prev_w, seen) = (ctx.last_urgency, ctx.last_box_by, ctx.last_wing_box, ctx.seen_advice);
        ctx.seen_advice = true;
        ctx.last_urgency = adv.urgency;
        ctx.last_box_by = adv.box_by_lap;
        ctx.last_wing_box = adv.wing_box;
        if seen {
            let revised = if prev_u != Urgency::None && adv.urgency == Urgency::None {
                Some(format!("{who}Change of plan, stay out. {}", adv.headline))
            } else if let (Some(pw), Some(nw)) = (prev_w, adv.wing_box) {
                if pw == nw {
                    None
                } else if nw {
                    Some(format!("{who}Change of plan, the wing damage is now worth a stop. {}", adv.wing_note.clone().unwrap_or_default()))
                } else {
                    Some(format!("{who}Change of plan, stay out, the wing damage is no longer worth a stop. {}", adv.wing_note.clone().unwrap_or_default()))
                }
            } else {
                None
            };
            let revised = revised.or_else(|| match (prev_b, adv.box_by_lap) {
                (Some(p), Some(n)) if p.abs_diff(n) >= 2 => Some(format!("{who}Update, the latest lap to box is now lap {n}, it was lap {p}.")),
                (Some(_), None) if adv.urgency == Urgency::None => Some(format!("{who}Update, the tyres will now last to the finish. No stop needed.")),
                _ => None,
            });
            if let Some(t) = revised {
                ctx.pit_call_lap = l.lap_num;
                out.push(call(Topic::Pit, t, false));
                return;
            }
        }
        if ctx.pit_call_lap == l.lap_num {
            return;
        }
        let text = match adv.urgency {
            Urgency::Now => {
                let reason = adv.wing_note.clone().filter(|n| n.contains("Box")).unwrap_or(adv.headline.clone());
                Some((format!("{who}{} {reason}", phrases::box_call(None)), true))
            }
            Urgency::Soon => Some((format!("{who}Tyres are getting close. {}", adv.headline), false)),
            Urgency::None if l.lap_num % 4 == 0 && adv.laps_left.is_some() => Some((format!("{who}{}", adv.headline), false)),
            Urgency::None => None,
        };
        if let Some((t, urgent)) = text {
            ctx.pit_call_lap = l.lap_num;
            out.push(call(Topic::Pit, t, urgent));
        }
    }

    fn race_calls(&mut self, s: &GameState, c: &StratCfg, out: &mut Vec<Call>) {
        let me = s.me();
        let l = s.laps[me];
        if l.lap_num < 2 {
            return;
        }
        let who = label(c, 0);
        let gap_ahead = if l.position > 1 && l.delta_front_ms > 0 { Some(l.delta_front_ms) } else { None };
        let gap_behind = s.car_behind(me).map(|b| s.laps[b].delta_front_ms).filter(|g| *g > 0);
        let st = s.status[me];
        let total = s.session.total_laps as f32;
        let remaining = if total > 0.0 { total - l.lap_num as f32 + 1.0 } else { 0.0 };
        let adv = self.cars[0].advice.as_ref();
        let tyres_fading = adv.map_or(false, |a| a.wear_pct >= c.wear_limit * 0.85 && a.box_by_lap.is_some());
        let fuel = self.fuel.view(st.fuel_in_tank, st.fuel_laps_remaining, c.ignore_fuel_label);
        // Fuel calls use only the tank level, never the game's label. The label can be wrong (about
        // 2 laps with a full tank), so with no burn rate yet there is simply no fuel call.
        let fuel_laps = fuel.own;
        let fuel_short = remaining > 0.0 && st.fuel_capacity > 0.0 && fuel_laps.map_or(false, |f| f < remaining - 0.2);
        if fuel.mismatch && !self.fuel_note && !c.ignore_fuel_label {
            self.fuel_note = true;
            out.push(call(
                Topic::Fuel,
                format!(
                    "{who}The game's fuel reading of {:.1} laps does not match the tank. By my numbers you have about {:.0} laps of fuel, so I am using that.",
                    st.fuel_laps_remaining,
                    fuel.own.unwrap_or(0.0)
                ),
                false,
            ));
        } else if !fuel.mismatch {
            self.fuel_note = false;
        }

        if gap_behind.map_or(false, |g| g < DRS_RANGE_MS) {
            out.push(call(Topic::Defend, format!("{who}Car behind is within a second. Defend your position."), false));
        } else if gap_ahead.map_or(false, |g| g < DRS_RANGE_MS) {
            out.push(call(Topic::Push, format!("{who}Car ahead is within a second. Push now, you have DRS."), false));
        } else if let Some(g) = gap_ahead.filter(|g| *g < 4000) {
            let h = &self.cars[0].gap_hist;
            if h.len() >= 3 {
                let closing = (h[h.len() - 3] as f32 - h[h.len() - 1] as f32) / 2.0;
                if closing > 200.0 {
                    out.push(call(
                        Topic::Push,
                        format!("{who}You are catching the car ahead by {:.1} seconds a lap, gap is {:.1}. Keep pushing.", closing / 1000.0, g as f32 / 1000.0),
                        false,
                    ));
                }
            }
        }
        if fuel_short {
            out.push(call(
                Topic::Fuel,
                format!("{who}Fuel is short by about {:.1} laps. Lean the mixture and lift and coast.", remaining - fuel_laps.unwrap_or(0.0)),
                false,
            ));
        }
        if st.ers_store < ERS_LOW_J && st.fuel_capacity > 0.0 {
            out.push(call(Topic::Ers, format!("{who}Battery is low. Harvest through the next sector."), false));
        }
        if tyres_fading && !fuel_short {
            out.push(call(Topic::Tyres, format!("{who}Tyres are fading. Be smooth and look after them."), false));
        }
        let comfy = |g: Option<u32>| g.map_or(true, |g| g > COMFORTABLE_MS);
        if comfy(gap_ahead) && comfy(gap_behind) && l.position > 0 && !tyres_fading && !fuel_short {
            out.push(call(Topic::Info, format!("{who}Gaps are comfortable on both sides. Manage the pace and bring it home."), false));
        }
    }

    fn bias_calls(&mut self, s: &GameState, out: &mut Vec<Call>) {
        let lap = s.laps[s.me()].lap_num;
        if lap == self.bias_lap {
            return;
        }
        self.bias_lap = lap;
        let bias = s.status[s.me()].brake_bias;
        let (f, r) = (self.lock_front, self.lock_rear);
        if f > r + 2 {
            out.push(call(Topic::Bias, format!("You locked the fronts {f} times this lap. Move brake bias rearward one point, now {bias}."), false));
            self.reset_locks();
        } else if r > f + 2 {
            out.push(call(Topic::Bias, format!("You locked the rears {r} times this lap. Move brake bias forward one point, now {bias}."), false));
            self.reset_locks();
        } else if lap % 3 == 0 {
            self.reset_locks();
        }
    }

    fn team_calls(&mut self, s: &GameState, c: &StratCfg, out: &mut Vec<Call>) {
        let (a, Some(b)) = (s.me(), s.secondary) else { return };
        let (la, lb) = (s.laps[a], s.laps[b]);
        if la.position == 0 || lb.position == 0 {
            return;
        }
        let pts = |p: u8| POINTS.get(p as usize - 1).copied().unwrap_or(0) as u32;
        let (pa, pb) = (pts(la.position), pts(lb.position));
        self.team_text = format!(
            "Team points if the race ended now: P{} {} + P{} {} = {}",
            la.position, pa, lb.position, pb, pa + pb
        );
        let lap = la.lap_num;
        if lap == self.team_call_lap || lap < 2 {
            return;
        }
        let (front, rear, front_k, rear_k) = if la.position < lb.position { (la, lb, 0usize, 1usize) } else { (lb, la, 1, 0) };
        let name = |k: usize| if k == 0 { "one" } else { "two" };
        let mut said = false;
        if rear.position == front.position + 1 && rear.delta_front_ms < 1500 {
            if front.last_lap_ms > 0 && rear.last_lap_ms > 0 && front.last_lap_ms > rear.last_lap_ms + 400 && rear.delta_front_ms < 1200 {
                out.push(call(
                    Topic::Team,
                    format!("Driver {}, driver {} is quicker. Let them through, you can swap back if it does not work.", name(front_k), name(rear_k)),
                    false,
                ));
            } else {
                out.push(call(Topic::Team, "Both cars, hold position. Team points come first, no contact.", false));
            }
            said = true;
        }
        let (aa, ab) = (self.cars[0].advice.as_ref(), self.cars[1].advice.as_ref());
        if let (Some(aa), Some(ab)) = (aa, ab) {
            if let (Some(ba), Some(bb)) = (aa.box_by_lap, ab.box_by_lap) {
                if ba.min(bb).saturating_sub(lap) <= 4 && ba.abs_diff(bb) <= 1 {
                    let (first, second, fb, sb) = if ba < bb || (ba == bb && aa.wear_pct >= ab.wear_pct) { (0, 1, ba, bb) } else { (1, 0, bb, ba) };
                    let stay_to = fb + 2;
                    let text = if sb >= stay_to {
                        format!("Do not double stack. Box driver {} on lap {}, driver {} stays out until lap {}.", name(first), fb, name(second), stay_to)
                    } else {
                        "Both cars need to stop together and a double stack cannot be avoided. Prepare the crew.".to_string()
                    };
                    out.push(call(Topic::Team, text, false));
                    said = true;
                }
            }
        }
        let _ = c;
        if said {
            self.team_call_lap = lap;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> StratCfg {
        StratCfg { pit_advice: true, team_mode: false, wear_limit: 70.0, pit_loss_s: 22.0, ignore_fuel_label: false }
    }

    fn race() -> GameState {
        let mut s = GameState::default();
        s.session.session_type = 15;
        s.session.total_laps = 50;
        for (i, p) in [(0usize, 3u8), (1, 4), (2, 2)] {
            s.laps[i].position = p;
            s.laps[i].lap_num = 10;
            s.status[i].fuel_capacity = 110.0;
            s.status[i].fuel_laps_remaining = 60.0;
            s.status[i].ers_store = 3_000_000.0;
        }
        s.laps[0].delta_front_ms = 6000;
        s.laps[1].delta_front_ms = 6000;
        s.laps[2].delta_front_ms = 6000;
        s
    }

    fn texts(c: &[Call]) -> String {
        c.iter().map(|c| c.text.clone()).collect::<Vec<_>>().join(" | ")
    }

    #[test]
    fn attack_defend_and_comfortable() {
        let mut st = Strategy::default();
        let mut s = race();
        assert!(texts(&st.tick(&s, &cfg())).contains("comfortable"));
        s.laps[0].delta_front_ms = 800;
        assert!(texts(&st.tick(&s, &cfg())).contains("Push now"));
        s.laps[1].delta_front_ms = 700;
        let t = texts(&st.tick(&s, &cfg()));
        assert!(t.contains("Defend") && !t.contains("Push now"), "{t}");
    }

    #[test]
    fn fuel_short_and_low_battery() {
        let mut st = Strategy::default();
        let mut s = race();
        for lap in 5..=9u8 {
            s.laps[0].lap_num = lap;
            s.status[0].fuel_in_tank = 100.0 - 2.0 * lap as f32;
            st.tick(&s, &cfg());
        }
        s.laps[0].lap_num = 10;
        s.status[0].fuel_in_tank = 80.0; // 40 laps at 2 kg a lap, 41 to go
        s.status[0].fuel_laps_remaining = 40.0;
        s.status[0].ers_store = 100_000.0;
        let t = texts(&st.tick(&s, &cfg()));
        assert!(t.contains("Fuel is short") && t.contains("Battery is low"), "{t}");
    }

    #[test]
    fn no_calls_in_the_pit_lane_or_before_lap_two() {
        let mut st = Strategy::default();
        let mut s = race();
        s.laps[0].pit_status = 1;
        assert!(st.tick(&s, &cfg()).is_empty());
        s.laps[0].pit_status = 0;
        s.laps[0].lap_num = 1;
        s.laps[0].delta_front_ms = 500;
        assert!(!texts(&st.tick(&s, &cfg())).contains("Push now"));
    }

    #[test]
    fn brake_bias_from_front_lockups() {
        let mut st = Strategy::default();
        let mut s = race();
        s.status[0].brake_bias = 56;
        st.tick(&s, &cfg());
        st.lock_front = 5;
        s.laps[0].lap_num = 11;
        let t = texts(&st.tick(&s, &cfg()));
        assert!(t.contains("fronts") && t.contains("rearward"), "{t}");
        assert_eq!(st.lock_counts(), (0, 0));
    }

    #[test]
    fn counts_lockups_from_slip() {
        let mut st = Strategy::default();
        let mut s = race();
        s.telem[0].brake = 0.9;
        s.telem[0].speed_kph = 200;
        s.slip = [0.0, 0.0, -0.6, -0.1];
        st.on_frame(&s);
        st.on_frame(&s); // debounced
        assert_eq!(st.lock_counts(), (1, 0));
    }

    #[test]
    fn team_hold_position_swap_and_points() {
        let mut st = Strategy::default();
        let c = StratCfg { team_mode: true, ..cfg() };
        let mut s = race();
        s.secondary = Some(1); // drivers in P3 and P4
        s.laps[1].delta_front_ms = 900;
        let t = texts(&st.tick(&s, &c));
        assert!(t.contains("hold position"), "{t}");
        assert!(st.team_text.contains("= 27"), "{}", st.team_text);
        s.laps[0].lap_num = 11;
        s.laps[1].lap_num = 11;
        s.laps[0].last_lap_ms = 92_000;
        s.laps[1].last_lap_ms = 91_000;
        let t = texts(&st.tick(&s, &c));
        assert!(t.contains("is quicker"), "{t}");
    }

    #[test]
    fn bugged_fuel_label_does_not_trigger_alerts() {
        let mut st = Strategy::default();
        let mut s = race();
        s.session.total_laps = 20;
        let mut all = String::new();
        for lap in 5..=9u8 {
            s.laps[0].lap_num = lap;
            s.status[0].fuel_in_tank = 100.0 - 1.8 * lap as f32;
            s.status[0].fuel_laps_remaining = 2.3; // the game bug
            all += &texts(&st.tick(&s, &cfg()));
        }
        s.laps[0].lap_num = 10;
        s.status[0].fuel_in_tank = 100.0 - 1.8 * 10.0;
        all += &texts(&st.tick(&s, &cfg()));
        assert_eq!(all.matches("does not match the tank").count(), 1, "said exactly once: {all}");
        assert!(!all.contains("Fuel is short"), "{all}");
        // Told to ignore the label with no data of its own yet: still no fuel alert.
        let mut fresh = Strategy::default();
        let mut s2 = race();
        s2.status[0].fuel_laps_remaining = 2.3;
        let c = StratCfg { ignore_fuel_label: true, ..cfg() };
        assert!(!texts(&fresh.tick(&s2, &c)).contains("Fuel"));
    }

    #[test]
    fn pit_advice_is_race_only() {
        let mut st = Strategy::default();
        let mut s = race();
        s.session.session_type = 18; // time trial
        s.damage[0].rear_wing = 80;
        assert!(st.tick(&s, &cfg()).is_empty());
        s.session.session_type = 15;
        assert!(texts(&st.tick(&s, &cfg())).contains("Box"));
    }

    #[test]
    fn decision_changes_are_announced() {
        let mut st = Strategy::default();
        let mut s = race();
        s.damage[0].tyre_wear = [50.0; 4];
        s.session.safety_car = 1;
        let t = texts(&st.tick(&s, &cfg()));
        assert!(t.contains("Safety car"), "{t}");
        s.session.safety_car = 0; // green flag again, the cheap stop is gone
        let t = texts(&st.tick(&s, &cfg()));
        assert!(t.contains("Change of plan, stay out"), "{t}");
    }

    #[test]
    fn briefing_covers_pit_bias_and_strategy() {
        let mut st = Strategy::default();
        let mut s = race();
        s.status[0].brake_bias = 56;
        s.laps[0].delta_front_ms = 1200;
        st.tick(&s, &cfg());
        let b = st.briefing(&s, &cfg()).unwrap();
        assert!(b.starts_with("Lap 11 of 50."), "{b}");
        assert!(b.contains("Pit:") && b.contains("Brake bias 56, no change.") && b.contains("Strategy: attack"), "{b}");
        st.lock_front = 5;
        assert!(st.briefing(&s, &cfg()).unwrap().contains("move it rearward one point"));
        s.laps[1].delta_front_ms = 600; // car behind is close
        assert!(st.briefing(&s, &cfg()).unwrap().contains("Strategy: defend"));
        s.laps[0].lap_num = 49;
        assert!(st.briefing(&s, &cfg()).unwrap().contains("Last lap."));
        s.laps[0].lap_num = 50;
        assert!(st.briefing(&s, &cfg()).is_none(), "no briefing once the final lap is under way");
        s.laps[0].lap_num = 10;
        s.session.session_type = 18;
        assert!(st.briefing(&s, &cfg()).is_none(), "race only");
    }

    #[test]
    fn team_pit_stagger() {
        let mut st = Strategy::default();
        let c = StratCfg { team_mode: true, ..cfg() };
        let mut s = race();
        s.secondary = Some(1);
        s.laps[1].delta_front_ms = 9000;
        for lap in 5..=10u8 {
            for i in 0..2 {
                s.laps[i].lap_num = lap;
                s.damage[i].tyre_wear = [10.0 + lap as f32 * 5.0; 4];
            }
            st.tick(&s, &c);
        }
        s.laps[0].lap_num = 11;
        s.laps[1].lap_num = 11;
        s.damage[0].tyre_wear = [60.0; 4];
        s.damage[1].tyre_wear = [60.0; 4];
        st.tick(&s, &c);
        s.laps[0].lap_num = 12;
        s.laps[1].lap_num = 12;
        s.damage[0].tyre_wear = [65.0; 4];
        s.damage[1].tyre_wear = [65.0; 4];
        let t = texts(&st.tick(&s, &c));
        assert!(t.contains("double stack"), "{t}");
    }
}
