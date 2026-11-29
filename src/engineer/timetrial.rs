//! Lap analysis for time trial and practice. Standard library only.
//!
//! These are heuristics tuned by feel, not ground truth. Thresholds are constants so they are
//! easy to adjust after testing on a real car.

use super::lap::{corners, Corner, Lap};

const LATE_THROTTLE_M: f32 = 40.0;
const COAST_M: f32 = 30.0;
const BRAKE_POINT_VARIANCE_M: f32 = 8.0;
const THROTTLE_POINT_VARIANCE_M: f32 = 15.0;
const MIN_SPEED_VARIANCE_KPH: f32 = 6.0;
const SLOW_CORNER_KPH: f32 = 200.0;
const TYRE_TEMP_GAP_C: f32 = 12.0;

#[derive(Clone, Debug)]
pub struct Finding {
    /// 3 = costs the most time, 1 = minor.
    pub severity: u8,
    pub text: String,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct SetupHints {
    pub front_locks: u32,
    pub rear_locks: u32,
    pub front_inner_c: f32,
    pub rear_inner_c: f32,
    pub brake_bias: u8,
}

fn nearest<'a>(list: &'a [Corner], to: &Corner) -> Option<&'a Corner> {
    list.iter()
        .filter(|c| (c.brake_start - to.brake_start).abs() < 120.0)
        .min_by(|a, b| {
            let (da, db) = ((a.brake_start - to.brake_start).abs(), (b.brake_start - to.brake_start).abs());
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })
}

/// `laps` holds one or two clean laps. With two, consistency between them is also checked.
pub fn analyse(laps: &[Lap], hints: &SetupHints) -> Vec<Finding> {
    let mut out = Vec::new();
    let Some(best) = laps.iter().filter(|l| l.time_ms > 0).min_by_key(|l| l.time_ms).or(laps.first()) else {
        return out;
    };
    let main = corners(best);
    let other = laps.iter().find(|l| !std::ptr::eq(*l, best)).map(corners);
    if main.is_empty() {
        out.push(Finding { severity: 1, text: "No braking zones detected. Complete a full clean lap.".into() });
    }
    for (i, c) in main.iter().enumerate() {
        let tag = format!("T{} ({:.0} m)", i + 1, c.brake_start);
        if c.min_speed < SLOW_CORNER_KPH && c.throttle_delay_m > LATE_THROTTLE_M {
            out.push(Finding {
                severity: if c.throttle_delay_m > 2.0 * LATE_THROTTLE_M { 3 } else { 2 },
                text: format!("{tag}: full throttle comes {:.0} m after the slowest point. Get back on the power earlier.", c.throttle_delay_m),
            });
        }
        if c.early_throttle {
            out.push(Finding {
                severity: 2,
                text: format!("{tag}: heavy throttle while still turning hard. Wait for the car to straighten or you will get wheelspin."),
            });
        }
        if c.coast_m > COAST_M {
            out.push(Finding {
                severity: 2,
                text: format!("{tag}: {:.0} m of coasting between brake release and throttle. Release the brake and pick up the throttle sooner.", c.coast_m),
            });
        }
        if let Some(o) = other.as_ref().and_then(|list| nearest(list, c)) {
            let db = (o.brake_start - c.brake_start).abs();
            if db > BRAKE_POINT_VARIANCE_M {
                out.push(Finding { severity: 2, text: format!("{tag}: brake point moved {db:.0} m between laps. Choose one marker and repeat it.") });
            }
            let dt = (o.throttle_on - c.throttle_on).abs();
            if dt > THROTTLE_POINT_VARIANCE_M {
                out.push(Finding { severity: 1, text: format!("{tag}: throttle point moved {dt:.0} m between laps.") });
            }
            let ds = (o.min_speed - c.min_speed).abs();
            if ds > MIN_SPEED_VARIANCE_KPH {
                out.push(Finding { severity: 1, text: format!("{tag}: minimum speed changed by {ds:.0} kph between laps, so entry speed is inconsistent.") });
            }
        }
    }
    if hints.front_locks > hints.rear_locks + 2 {
        out.push(Finding {
            severity: 3,
            text: format!("Front wheels locked {} times against {} at the rear. Move brake bias rearward by one or two points from {}.", hints.front_locks, hints.rear_locks, hints.brake_bias),
        });
    } else if hints.rear_locks > hints.front_locks + 2 {
        out.push(Finding {
            severity: 3,
            text: format!("Rear wheels locked {} times against {} at the front. Move brake bias forward by one or two points from {}.", hints.rear_locks, hints.front_locks, hints.brake_bias),
        });
    }
    let gap = hints.front_inner_c - hints.rear_inner_c;
    if gap > TYRE_TEMP_GAP_C {
        out.push(Finding { severity: 1, text: "Front tyres run much hotter than the rears, which can mean understeer. Low confidence: check front wing and front suspension settings.".into() });
    } else if -gap > TYRE_TEMP_GAP_C {
        out.push(Finding { severity: 1, text: "Rear tyres run much hotter than the fronts, which can mean power oversteer or wheelspin. Low confidence: check rear wing and differential settings.".into() });
    }
    out.sort_by(|a, b| b.severity.cmp(&a.severity));
    out
}

#[cfg(test)]
mod tests {
    use super::super::lap::Sample;
    use super::*;

    /// Brake from `b0` to `b0 + 100`, slowest at `b0 + 100`, full throttle `delay` metres later.
    fn lap(b0: f32, delay: f32, ms: u32) -> Lap {
        let samples = (0..400)
            .map(|k| {
                let d = k as f32 * 5.0;
                let (speed, throttle, brake) = if d < b0 {
                    (300.0, 1.0, 0.0)
                } else if d < b0 + 100.0 {
                    (300.0 - (d - b0) * 2.2, 0.0, 1.0)
                } else if d < b0 + 100.0 + delay {
                    (80.0, 0.0, 0.0)
                } else {
                    (80.0 + (d - b0 - 100.0 - delay) * 0.3, 1.0, 0.0)
                };
                Sample { dist: d, speed, throttle, brake, steer: if (b0 + 80.0..b0 + 200.0).contains(&d) { 0.5 } else { 0.0 }, ..Default::default() }
            })
            .collect();
        Lap { samples, time_ms: ms, num: 1 }
    }

    #[test]
    fn late_throttle_and_coasting() {
        let f = analyse(&[lap(1000.0, 100.0, 90_000)], &SetupHints::default());
        assert!(f.iter().any(|x| x.text.contains("after the slowest point") && x.severity == 3));
        assert!(f.iter().any(|x| x.text.contains("coasting")));
        assert!(analyse(&[lap(1000.0, 10.0, 90_000)], &SetupHints::default()).iter().all(|x| !x.text.contains("slowest point")));
    }

    #[test]
    fn consistency_between_two_laps() {
        let f = analyse(&[lap(1000.0, 10.0, 90_000), lap(1020.0, 10.0, 90_500)], &SetupHints::default());
        assert!(f.iter().any(|x| x.text.contains("brake point moved")), "{f:?}");
    }

    #[test]
    fn brake_bias_from_lock_counts() {
        let h = SetupHints { front_locks: 6, rear_locks: 1, brake_bias: 56, ..Default::default() };
        let f = analyse(&[lap(1000.0, 10.0, 90_000)], &h);
        assert!(f.iter().any(|x| x.text.contains("rearward")));
        let h = SetupHints { front_locks: 0, rear_locks: 5, brake_bias: 56, ..Default::default() };
        assert!(analyse(&[lap(1000.0, 10.0, 90_000)], &h).iter().any(|x| x.text.contains("forward")));
        assert!(analyse(&[], &h).is_empty());
    }
}
