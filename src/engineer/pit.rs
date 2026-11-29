//! Pit advisor. Standard library only.
//!
//! Tyre life is a straight-line projection of recent wear per lap to the wear limit. Wing damage
//! compares an estimated time loss per lap against the cost of a stop. Both are estimates and
//! the constants below are the first things to tune.

const SECONDS_LOST_PER_WING_PCT: f32 = 0.012;
const MIN_RATE: f32 = 0.05;

#[derive(Clone, Copy, Debug)]
pub struct PitInputs {
    pub lap: u8,
    pub total_laps: u8,
    /// Wear of the worst tyre, percent.
    pub wear_max: f32,
    pub front_wing: u8,
    pub rear_wing: u8,
    /// 0 none, 1 full safety car, 2 virtual safety car.
    pub safety_car: u8,
    /// Time lost by a normal stop, seconds.
    pub pit_loss_s: f32,
    /// Wear at which the tyres are considered finished, percent.
    pub wear_limit: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Urgency {
    #[default]
    None,
    Soon,
    Now,
}

#[derive(Clone, Debug)]
pub struct PitAdvice {
    pub wear_pct: f32,
    pub rate_per_lap: Option<f32>,
    pub laps_left: Option<f32>,
    /// Last lap on which the driver can still box before the tyres reach the limit.
    pub box_by_lap: Option<u8>,
    pub urgency: Urgency,
    pub headline: String,
    pub wing_note: Option<String>,
    /// Some(true) when the wing damage alone makes a stop worthwhile, Some(false) when staying out is better.
    pub wing_box: Option<bool>,
}

#[derive(Default, Clone)]
pub struct StintTracker {
    stops: u8,
    points: Vec<(u8, f32)>,
}

impl StintTracker {
    /// Call once per lap with the worst tyre wear. A change in stop count starts a new stint.
    pub fn on_lap(&mut self, stops: u8, lap: u8, wear: f32) {
        if stops != self.stops {
            self.points.clear();
            self.stops = stops;
        }
        if self.points.last().map_or(true, |p| p.0 != lap) {
            self.points.push((lap, wear));
            if self.points.len() > 6 {
                self.points.remove(0);
            }
        }
    }

    /// Least-squares wear per lap over the last five laps of the stint.
    pub fn rate(&self) -> Option<f32> {
        let pts = &self.points[self.points.len().saturating_sub(5)..];
        if pts.len() < 2 {
            return None;
        }
        let n = pts.len() as f32;
        let (sx, sy) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0 as f32, a.1 + p.1));
        let (mx, my) = (sx / n, sy / n);
        let num: f32 = pts.iter().map(|p| (p.0 as f32 - mx) * (p.1 - my)).sum();
        let den: f32 = pts.iter().map(|p| (p.0 as f32 - mx).powi(2)).sum();
        if den <= 0.0 { None } else { Some(num / den) }
    }

    pub fn advise(&self, i: &PitInputs) -> PitAdvice {
        let remaining = i.total_laps.saturating_sub(i.lap) as f32;
        let rate = self.rate().filter(|r| *r >= MIN_RATE);
        let laps_left = rate.map(|r| ((i.wear_limit - i.wear_max) / r).max(0.0));
        let lasts_to_end = i.total_laps > 0 && laps_left.map_or(false, |l| l >= remaining);
        let mut urgency = match laps_left {
            Some(l) if !lasts_to_end && l <= 1.0 => Urgency::Now,
            Some(l) if !lasts_to_end && l <= 3.0 => Urgency::Soon,
            _ => Urgency::None,
        };
        if i.wear_max >= i.wear_limit {
            urgency = Urgency::Now;
        }
        let box_by_lap = if lasts_to_end { None } else { laps_left.map(|l| (i.lap as f32 + l.floor()).min(255.0) as u8) };
        let mut headline = match (laps_left, box_by_lap) {
            (_, _) if i.wear_max >= i.wear_limit => "Tyres are past the wear limit. Box now.".to_string(),
            (Some(l), None) => format!("Tyres will last to the finish, about {:.0} laps of life left.", l),
            (Some(l), Some(b)) => format!("About {:.0} laps of tyre life left. Latest lap to box is lap {}.", l, b),
            _ => "Not enough laps in this stint to project tyre life yet.".to_string(),
        };

        let wing_pct = i.front_wing.max(i.rear_wing) as f32;
        let stop_cost = if i.safety_car > 0 { i.pit_loss_s * 0.5 } else { i.pit_loss_s };
        let mut wing_note = None;
        let mut wing_box = None;
        if wing_pct >= 10.0 {
            let per_lap = wing_pct * SECONDS_LOST_PER_WING_PCT;
            let total = per_lap * remaining;
            if wing_pct >= 60.0 {
                urgency = Urgency::Now;
                wing_box = Some(true);
                wing_note = Some(format!("Wing damage is {:.0} percent. Box now for a new wing.", wing_pct));
            } else if total > stop_cost {
                wing_box = Some(true);
                if urgency == Urgency::None {
                    urgency = Urgency::Soon;
                }
                wing_note = Some(format!(
                    "Wing damage {:.0} percent costs about {:.1} s a lap, {:.0} s to the flag against {:.0} s for a stop. Box.",
                    wing_pct, per_lap, total, stop_cost
                ));
            } else {
                wing_box = Some(false);
                wing_note = Some(format!(
                    "Wing damage {:.0} percent costs about {:.1} s a lap, {:.0} s to the flag against {:.0} s for a stop. Stay out.",
                    wing_pct, per_lap, total, stop_cost
                ));
            }
        }
        if i.safety_car > 0 && (i.wear_max > 40.0 || wing_pct >= 15.0) {
            urgency = Urgency::Now;
            headline = "Safety car. Cheap stop available, box now.".to_string();
        }
        PitAdvice { wear_pct: i.wear_max, rate_per_lap: rate, laps_left, box_by_lap, urgency, headline, wing_note, wing_box }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs() -> PitInputs {
        PitInputs { lap: 5, total_laps: 20, wear_max: 30.0, front_wing: 0, rear_wing: 0, safety_car: 0, pit_loss_s: 22.0, wear_limit: 70.0 }
    }

    fn stint() -> StintTracker {
        let mut s = StintTracker::default();
        for (lap, w) in [(1, 10.0), (2, 15.0), (3, 20.0), (4, 25.0), (5, 30.0)] {
            s.on_lap(0, lap, w);
        }
        s
    }

    #[test]
    fn projects_tyre_life_and_box_lap() {
        let s = stint();
        assert!((s.rate().unwrap() - 5.0).abs() < 1e-4);
        let a = s.advise(&inputs());
        assert_eq!(a.box_by_lap, Some(13));
        assert!((a.laps_left.unwrap() - 8.0).abs() < 1e-3);
        assert_eq!(a.urgency, Urgency::None);
    }

    #[test]
    fn tyres_that_last_to_the_flag_need_no_stop() {
        let a = stint().advise(&PitInputs { total_laps: 10, ..inputs() });
        assert_eq!(a.box_by_lap, None);
        assert_eq!(a.urgency, Urgency::None);
    }

    #[test]
    fn urgency_rises_near_the_limit() {
        let a = stint().advise(&PitInputs { wear_max: 62.0, ..inputs() });
        assert_eq!(a.urgency, Urgency::Soon);
        let a = stint().advise(&PitInputs { wear_max: 68.0, ..inputs() });
        assert_eq!(a.urgency, Urgency::Now);
    }

    #[test]
    fn new_stint_resets_projection() {
        let mut s = stint();
        s.on_lap(1, 6, 2.0);
        assert!(s.rate().is_none());
    }

    #[test]
    fn wing_damage_decision() {
        let s = stint();
        let stay = s.advise(&PitInputs { front_wing: 40, total_laps: 20, ..inputs() });
        assert!(stay.wing_note.unwrap().ends_with("Stay out."));
        let go = s.advise(&PitInputs { front_wing: 40, total_laps: 70, ..inputs() });
        assert!(go.wing_note.unwrap().ends_with("Box."));
        assert_eq!(go.urgency, Urgency::Soon);
        assert_eq!(s.advise(&PitInputs { rear_wing: 70, ..inputs() }).urgency, Urgency::Now);
    }

    #[test]
    fn safety_car_makes_a_stop_cheap() {
        let a = stint().advise(&PitInputs { safety_car: 1, wear_max: 50.0, ..inputs() });
        assert_eq!(a.urgency, Urgency::Now);
        assert!(a.headline.contains("Safety car"));
    }
}
