//! Own fuel estimate from the tank level, used when the game's "laps of fuel" label is wrong.
//! Standard library only.
//!
//! F1 25 can show a fuel label of about 2 laps while the tank is full. The tank level is a
//! different field and is not affected, so burn per lap is measured from it directly.

#[derive(Default, Clone)]
pub struct FuelModel {
    stops: u8,
    last: Option<(u8, f32)>,
    burns: Vec<f32>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FuelView {
    /// Laps of fuel to trust, or None when there is no usable number yet.
    pub laps: Option<f32>,
    pub own: Option<f32>,
    /// True when the game's label and the tank level disagree badly.
    pub mismatch: bool,
}

impl FuelModel {
    /// Call once per new lap with the fuel in the tank, in kilograms.
    pub fn on_lap(&mut self, stops: u8, lap: u8, tank: f32) {
        if stops != self.stops {
            self.stops = stops;
            self.last = None; // a stop changes the tank, so the difference is not a burn
        }
        if let Some((l, f)) = self.last {
            let burn = f - tank;
            if lap == l + 1 && burn > 0.05 && burn < 10.0 {
                self.burns.push(burn);
                if self.burns.len() > 5 {
                    self.burns.remove(0);
                }
            }
        }
        self.last = Some((lap, tank));
    }

    pub fn burn_per_lap(&self) -> Option<f32> {
        if self.burns.len() < 2 {
            return None;
        }
        let recent = &self.burns[self.burns.len().saturating_sub(3)..];
        Some(recent.iter().sum::<f32>() / recent.len() as f32)
    }

    /// `label` is the game's laps-of-fuel value. With `ignore_label` the label is never used.
    pub fn view(&self, tank: f32, label: f32, ignore_label: bool) -> FuelView {
        let own = self.burn_per_lap().filter(|b| *b > 0.0 && tank > 0.0).map(|b| tank / b);
        let mismatch = own.map_or(false, |o| (o - label).abs() > (0.25 * o).max(1.5));
        let laps = if ignore_label || mismatch { own } else { own.or(Some(label)) };
        let laps = match (laps, own) {
            (None, _) if !ignore_label => Some(label),
            (l, _) => l,
        };
        FuelView { laps, own, mismatch }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(burn: f32, laps: u8) -> FuelModel {
        let mut m = FuelModel::default();
        for l in 1..=laps {
            m.on_lap(0, l, 100.0 - burn * (l - 1) as f32);
        }
        m
    }

    #[test]
    fn measures_burn_and_ignores_stops_and_gaps() {
        let m = model(1.8, 5);
        assert!((m.burn_per_lap().unwrap() - 1.8).abs() < 1e-3);
        let mut m = model(1.8, 4);
        m.on_lap(1, 5, 105.0); // a stop refuelled the car
        assert!((m.burn_per_lap().unwrap() - 1.8).abs() < 1e-3);
        m.on_lap(1, 9, 80.0); // missed laps, not a one lap burn
        assert!((m.burn_per_lap().unwrap() - 1.8).abs() < 1e-3);
        assert!(model(1.8, 2).burn_per_lap().is_none());
    }

    #[test]
    fn bugged_label_is_overruled_by_the_tank() {
        let m = model(1.8, 4); // 94.6 kg left, about 52 laps
        let v = m.view(94.6, 2.3, false);
        assert!(v.mismatch);
        assert!((v.laps.unwrap() - 52.6).abs() < 1.0);
    }

    #[test]
    fn agreeing_label_is_kept_and_fallbacks_work() {
        let m = model(1.8, 4);
        let v = m.view(94.6, 51.0, false);
        assert!(!v.mismatch);
        assert!(v.laps.is_some());
        let none = FuelModel::default();
        assert_eq!(none.view(100.0, 38.0, false).laps, Some(38.0)); // no data yet: use the label
        assert_eq!(none.view(100.0, 2.3, true).laps, None); // told to ignore the label, no data yet
        assert!((m.view(94.6, 51.0, true).laps.unwrap() - 52.6).abs() < 1.0);
    }
}
