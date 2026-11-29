//! Decides when to tell the driver that DRS (or 2026 overtake mode) is available.
//! Standard library only.
//!
//! The game flag says the system can be used, not that the moment is useful. A call is made only
//! when the car is on full throttle with a clear run ahead, judged from the braking points of the
//! reference lap, and at most once per time the flag turns on.

const MIN_SPEED_KPH: f32 = 150.0;
const MIN_THROTTLE: f32 = 0.9;
const MAX_BRAKE: f32 = 0.05;
/// Distance and time to the next braking point below which a call is not worth making.
const MIN_RUN_M: f32 = 200.0;
const MIN_RUN_S: f32 = 2.5;

#[derive(Clone, Copy, Debug, Default)]
pub struct DrsInput {
    pub allowed: bool,
    pub active: bool,
    pub throttle: f32,
    pub brake: f32,
    pub speed_kph: f32,
    /// Distance to the next braking point on the reference lap. None when there is no reference.
    pub next_brake_m: Option<f32>,
}

#[derive(Default)]
pub struct DrsGuard {
    latched: bool,
}

impl DrsGuard {
    /// Call every frame. Returns true when the driver should be told now.
    pub fn update(&mut self, i: &DrsInput) -> bool {
        if !i.allowed {
            self.latched = false;
            return false;
        }
        if self.latched {
            return false;
        }
        if i.active {
            self.latched = true; // already using it, nothing to say
            return false;
        }
        let Some(run) = i.next_brake_m else { return false };
        let mps = (i.speed_kph / 3.6).max(1.0);
        let ok = i.speed_kph >= MIN_SPEED_KPH && i.throttle >= MIN_THROTTLE && i.brake <= MAX_BRAKE && run >= MIN_RUN_M && run / mps >= MIN_RUN_S;
        if ok {
            self.latched = true;
        }
        ok
    }
}

pub fn wording(format: u16) -> &'static str {
    if format >= 2026 { "Overtake mode available." } else { "DRS available." }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn straight() -> DrsInput {
        DrsInput { allowed: true, active: false, throttle: 1.0, brake: 0.0, speed_kph: 280.0, next_brake_m: Some(600.0), ..Default::default() }
    }

    #[test]
    fn calls_once_on_a_long_straight() {
        let mut g = DrsGuard::default();
        assert!(g.update(&straight()));
        assert!(!g.update(&straight()), "only once while the flag stays on");
        assert!(!g.update(&DrsInput { allowed: false, ..straight() }));
        assert!(g.update(&straight()), "a new activation gets a new call");
    }

    #[test]
    fn stays_quiet_when_a_corner_is_close_or_the_driver_is_busy() {
        let mut g = DrsGuard::default();
        assert!(!g.update(&DrsInput { next_brake_m: Some(120.0), ..straight() }), "corner within 200 m");
        assert!(!g.update(&DrsInput { next_brake_m: Some(220.0), speed_kph: 320.0, ..straight() }), "under 2.5 s to the braking point");
        assert!(!g.update(&DrsInput { brake: 0.4, ..straight() }));
        assert!(!g.update(&DrsInput { throttle: 0.5, ..straight() }));
        assert!(!g.update(&DrsInput { speed_kph: 90.0, ..straight() }));
        assert!(!g.update(&DrsInput { next_brake_m: None, ..straight() }), "no reference lap yet");
        // None of the above latched, so a good moment in the same zone still gets the call.
        assert!(g.update(&straight()));
    }

    #[test]
    fn no_call_when_already_active_and_wording_follows_the_game_version() {
        let mut g = DrsGuard::default();
        assert!(!g.update(&DrsInput { active: true, ..straight() }));
        assert!(!g.update(&straight()));
        assert_eq!(wording(2025), "DRS available.");
        assert_eq!(wording(2026), "Overtake mode available.");
    }
}
