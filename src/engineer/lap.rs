//! Lap samples and corner extraction. Standard library only.

#[derive(Clone, Copy, Default, Debug)]
pub struct Sample {
    pub dist: f32,
    pub speed: f32,
    pub throttle: f32,
    pub brake: f32,
    pub steer: f32,
    /// World position on the ground plane and the car's right-hand direction. Zero when unknown.
    pub x: f32,
    pub z: f32,
    pub rx: f32,
    pub rz: f32,
}

#[derive(Clone, Default, Debug)]
pub struct Lap {
    pub samples: Vec<Sample>,
    pub time_ms: u32,
    pub num: u8,
}

/// One braking zone and the exit that follows it.
#[derive(Clone, Debug, Default)]
pub struct Corner {
    pub brake_start: f32,
    pub peak_brake: f32,
    pub min_speed: f32,
    pub min_speed_dist: f32,
    pub turn_in: Option<f32>,
    pub throttle_on: f32,
    /// Distance between the slowest point and full throttle.
    pub throttle_delay_m: f32,
    /// Distance covered with neither brake nor throttle between brake release and throttle.
    pub coast_m: f32,
    /// Heavy throttle applied before the slowest point while still at a large steering angle.
    pub early_throttle: bool,
    pub steer_peak: f32,
    /// Distance from turn-in to brake release.
    pub trail_m: f32,
}

pub fn corners(lap: &Lap) -> Vec<Corner> {
    let s = &lap.samples;
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        if s[i].brake <= 0.15 {
            i += 1;
            continue;
        }
        // A zone ends once the brake has been released for 25 m, which ignores brief flicker.
        let (mut end, mut j) = (i, i);
        let mut low_since: Option<f32> = None;
        while j < s.len() {
            if s[j].brake > 0.05 {
                low_since = None;
                end = j;
            } else if s[j].dist - *low_since.get_or_insert(s[j].dist) > 25.0 {
                break;
            }
            j += 1;
        }
        if let Some(c) = analyse(s, i, end) {
            out.push(c);
        }
        i = j.max(end + 1);
    }
    out
}

fn analyse(s: &[Sample], start: usize, end: usize) -> Option<Corner> {
    let peak = s[start..=end].iter().map(|x| x.brake).fold(0.0, f32::max);
    if peak < 0.3 {
        return None;
    }
    // Exit window: up to 250 m after braking ends, stopping at the next brake application.
    let limit = s[end].dist + 250.0;
    let mut wend = end;
    while wend + 1 < s.len() && s[wend + 1].dist <= limit && s[wend + 1].brake < 0.15 {
        wend += 1;
    }
    let mut mi = start;
    for k in start..=wend {
        if s[k].speed < s[mi].speed {
            mi = k;
        }
    }
    let turn_in = (start..=mi).find(|&k| s[k].steer.abs() > 0.15).map(|k| s[k].dist);
    let ton = (mi..=wend).find(|&k| s[k].throttle > 0.8);
    let throttle_on = ton.map_or(s[wend].dist, |k| s[k].dist);
    let coast_to = ton.unwrap_or(wend);
    let mut coast_m = 0.0;
    for k in end.max(1)..=coast_to {
        if s[k].throttle < 0.05 && s[k].brake < 0.05 {
            coast_m += (s[k].dist - s[k - 1].dist).max(0.0);
        }
    }
    let early_throttle = (end..=mi).any(|k| s[k].throttle > 0.5 && s[k].steer.abs() > 0.35);
    let steer_peak = s[start..=wend].iter().map(|x| x.steer.abs()).fold(0.0, f32::max);
    Some(Corner {
        brake_start: s[start].dist,
        peak_brake: peak,
        min_speed: s[mi].speed,
        min_speed_dist: s[mi].dist,
        turn_in,
        throttle_on,
        throttle_delay_m: (throttle_on - s[mi].dist).max(0.0),
        coast_m,
        early_throttle,
        steer_peak,
        trail_m: turn_in.map_or(0.0, |t| (s[end].dist - t).max(0.0)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lap(f: impl Fn(f32) -> (f32, f32, f32, f32)) -> Lap {
        let samples = (0..400)
            .map(|k| {
                let d = k as f32 * 5.0;
                let (speed, throttle, brake, steer) = f(d);
                Sample { dist: d, speed, throttle, brake, steer, ..Default::default() }
            })
            .collect();
        Lap { samples, time_ms: 90_000, num: 1 }
    }

    // One corner: brake 1000-1100 m, slowest at 1100 m, coast to 1180 m, full throttle after.
    fn one_corner(d: f32) -> (f32, f32, f32, f32) {
        match d {
            d if d < 1000.0 => (300.0, 1.0, 0.0, 0.0),
            d if d < 1100.0 => (300.0 - (d - 1000.0) * 2.2, 0.0, 1.0, if d >= 1080.0 { 0.3 } else { 0.0 }),
            d if d < 1180.0 => (80.0, 0.0, 0.0, 0.6),
            d => (80.0 + (d - 1180.0) * 0.3, 1.0, 0.0, 0.0),
        }
    }

    #[test]
    fn finds_corner_metrics() {
        let c = corners(&lap(one_corner));
        assert_eq!(c.len(), 1);
        let c = &c[0];
        assert_eq!(c.brake_start, 1000.0);
        assert_eq!(c.peak_brake, 1.0);
        assert!((c.min_speed - 80.0).abs() < 3.0);
        assert!((c.throttle_delay_m - 80.0).abs() <= 5.0, "delay {}", c.throttle_delay_m);
        assert!((c.coast_m - 80.0).abs() <= 6.0, "coast {}", c.coast_m);
        assert_eq!(c.turn_in, Some(1080.0));
        assert!((c.trail_m - 15.0).abs() <= 5.0, "trail {}", c.trail_m);
        assert!(!c.early_throttle);
    }

    #[test]
    fn flags_early_throttle_at_high_steering() {
        let l = lap(|d| {
            let (s, t, b, st) = one_corner(d);
            if (1100.0..1180.0).contains(&d) && d >= 1130.0 { (s, 0.7, b, st) } else { (s, t, b, st) }
        });
        // Slowest point is at 1100 m, so throttle after it is not early. Move the slowest point later.
        let l2 = lap(|d| match d {
            d if d < 1000.0 => (300.0, 1.0, 0.0, 0.0),
            d if d < 1060.0 => (300.0 - (d - 1000.0) * 3.0, 0.0, 1.0, 0.0),
            d if d < 1140.0 => (120.0 - (d - 1060.0) * 0.2, 0.7, 0.0, 0.5),
            d => (104.0 + (d - 1140.0), 1.0, 0.0, 0.0),
        });
        assert!(!corners(&l)[0].early_throttle);
        assert!(corners(&l2)[0].early_throttle);
    }

    #[test]
    fn merges_flicker_and_ignores_light_braking() {
        let l = lap(|d| match d {
            d if (1000.0..1050.0).contains(&d) || (1060.0..1100.0).contains(&d) => (200.0, 0.0, 0.9, 0.0),
            d if (1500.0..1540.0).contains(&d) => (250.0, 0.5, 0.2, 0.0),
            _ => (250.0, 1.0, 0.0, 0.0),
        });
        let c = corners(&l);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].brake_start, 1000.0);
        assert!(corners(&Lap::default()).is_empty());
    }
}
