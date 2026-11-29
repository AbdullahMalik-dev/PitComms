//! Lap comparison on a common distance grid. Standard library only.
//!
//! Time is rebuilt by integrating distance over speed, then scaled so each lap ends at its real
//! lap time. That removes drift from speed sampling. The delta trace is current minus reference,
//! so a positive value means the current lap is behind.

use super::lap::{corners, Lap};

pub const GRID_M: f32 = 5.0;

#[derive(Clone, Debug)]
pub struct Series {
    pub speed: Vec<f32>,
    pub throttle: Vec<f32>,
    pub brake: Vec<f32>,
    pub steer: Vec<f32>,
    pub time: Vec<f32>,
}

#[derive(Clone, Debug)]
pub struct TurnDelta {
    pub turn: usize,
    pub start_m: f32,
    pub end_m: f32,
    /// Seconds gained (negative) or lost (positive) inside this turn's window.
    pub delta_s: f32,
    /// Where the car was relative to the reference line at the slowest point of the turn, in
    /// metres. Positive is to the right of the reference line. None without position data.
    pub apex_offset_m: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct Comparison {
    pub grid: Vec<f32>,
    pub cur: Series,
    pub reference: Series,
    pub delta: Vec<f32>,
    /// Sideways distance from the reference line along the lap, positive to the right.
    pub line_offset: Option<Vec<f32>>,
    pub turns: Vec<TurnDelta>,
    pub final_delta_s: f32,
}

fn at(l: &Lap, f: impl Fn(&super::lap::Sample) -> f32, d: f32) -> f32 {
    let s = &l.samples;
    let i = s.partition_point(|p| p.dist < d);
    if i == 0 {
        return f(&s[0]);
    }
    if i >= s.len() {
        return f(&s[s.len() - 1]);
    }
    let (a, b) = (&s[i - 1], &s[i]);
    let span = (b.dist - a.dist).max(1e-3);
    let t = ((d - a.dist) / span).clamp(0.0, 1.0);
    f(a) + (f(b) - f(a)) * t
}

fn series(l: &Lap, grid: &[f32]) -> Series {
    let speed: Vec<f32> = grid.iter().map(|d| at(l, |s| s.speed, *d)).collect();
    let mut time = vec![0.0f32; grid.len()];
    for k in 1..grid.len() {
        let v = ((speed[k] + speed[k - 1]) / 2.0 / 3.6).max(5.0);
        time[k] = time[k - 1] + (grid[k] - grid[k - 1]) / v;
    }
    let target = l.time_ms as f32 / 1000.0;
    let end = *time.last().unwrap_or(&0.0);
    // Only scale when the lap time is plausible against the integrated time (within 10 percent).
    if target > 0.0 && end > 0.0 && (target / end - 1.0).abs() < 0.10 {
        let k = target / end;
        time.iter_mut().for_each(|t| *t *= k);
    }
    Series {
        throttle: grid.iter().map(|d| at(l, |s| s.throttle, *d)).collect(),
        brake: grid.iter().map(|d| at(l, |s| s.brake, *d)).collect(),
        steer: grid.iter().map(|d| at(l, |s| s.steer, *d)).collect(),
        speed,
        time,
    }
}

fn has_position(l: &Lap) -> bool {
    l.samples.iter().filter(|s| s.x != 0.0 || s.z != 0.0).count() > l.samples.len() / 2
}

/// Sideways offset of `cur` from `reference` at each grid distance, using the reference car's own
/// right-hand direction for the sign. Needs position data in both laps.
fn line_offsets(cur: &Lap, reference: &Lap, grid: &[f32]) -> Option<Vec<f32>> {
    if !has_position(cur) || !has_position(reference) || reference.samples.iter().all(|s| s.rx == 0.0 && s.rz == 0.0) {
        return None;
    }
    Some(
        grid.iter()
            .map(|d| {
                let (cx, cz) = (at(cur, |s| s.x, *d), at(cur, |s| s.z, *d));
                let (rx, rz) = (at(reference, |s| s.x, *d), at(reference, |s| s.z, *d));
                let (ux, uz) = (at(reference, |s| s.rx, *d), at(reference, |s| s.rz, *d));
                let len = ux.hypot(uz);
                if len < 0.5 { 0.0 } else { ((cx - rx) * ux + (cz - rz) * uz) / len }
            })
            .collect(),
    )
}

pub fn compare(cur: &Lap, reference: &Lap) -> Option<Comparison> {
    if cur.samples.len() < 50 || reference.samples.len() < 50 {
        return None;
    }
    // Compare over the distance both laps cover.
    let end = cur.samples.last()?.dist.min(reference.samples.last()?.dist);
    let n = (end / GRID_M) as usize;
    if n < 20 {
        return None;
    }
    let grid: Vec<f32> = (0..=n).map(|k| k as f32 * GRID_M).collect();
    let (c, r) = (series(cur, &grid), series(reference, &grid));
    let delta: Vec<f32> = c.time.iter().zip(&r.time).map(|(a, b)| a - b).collect();
    let line_offset = line_offsets(cur, reference, &grid);
    let idx = |m: f32| ((m / GRID_M).max(0.0) as usize).min(grid.len() - 1);
    let turns = corners(reference)
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let (a, b) = (t.brake_start - 30.0, t.throttle_on + 60.0);
            TurnDelta {
                turn: i + 1,
                start_m: a.max(0.0),
                end_m: b,
                delta_s: delta[idx(b)] - delta[idx(a)],
                apex_offset_m: line_offset.as_ref().map(|o| o[idx(t.min_speed_dist)]),
            }
        })
        .collect();
    Some(Comparison { final_delta_s: *delta.last()?, grid, cur: c, reference: r, delta, line_offset, turns })
}

#[cfg(test)]
mod tests {
    use super::super::lap::Sample;
    use super::*;

    /// `slow` is a window (start, end, speed) in which the lap runs at a different speed.
    fn lap(base: f32, slow: Option<(f32, f32, f32)>, time_ms: u32) -> Lap {
        let samples: Vec<Sample> = (0..1000)
            .map(|k| {
                let d = k as f32 * 5.0;
                let speed = match slow {
                    Some((a, b, v)) if d >= a && d < b => v,
                    _ => base,
                };
                let brake = if (1000.0..1100.0).contains(&d) { 1.0 } else { 0.0 };
                Sample { dist: d, speed, throttle: 1.0 - brake, brake, steer: 0.0, ..Default::default() }
            })
            .collect();
        // time_ms of 0 means: use the time the speeds actually add up to, like a real recording.
        let time_ms = if time_ms == 0 {
            (samples.windows(2).map(|w| (w[1].dist - w[0].dist) / ((w[0].speed + w[1].speed) / 2.0 / 3.6)).sum::<f32>() * 1000.0) as u32
        } else {
            time_ms
        };
        Lap { samples, time_ms, num: 1 }
    }

    #[test]
    fn delta_grows_only_where_the_lap_is_slower() {
        let reference = lap(200.0, None, 0);
        let cur = lap(200.0, Some((1000.0, 1300.0, 150.0)), 0);
        let c = compare(&cur, &reference).unwrap();
        let i = |m: f32| (m / GRID_M) as usize;
        assert!(c.delta[i(900.0)].abs() < 0.01);
        assert!(c.delta[i(1400.0)] > 0.5, "slower window must cost time: {}", c.delta[i(1400.0)]);
        assert!((c.delta[i(4000.0)] - c.delta[i(1400.0)]).abs() < 0.05, "delta stays flat once speeds match again");
    }

    #[test]
    fn per_turn_delta_attributes_the_loss_to_the_turn() {
        let reference = lap(200.0, None, 0);
        let cur = lap(200.0, Some((1000.0, 1300.0, 150.0)), 0);
        let c = compare(&cur, &reference).unwrap();
        assert_eq!(c.turns.len(), 1);
        assert_eq!(c.turns[0].turn, 1);
        assert!(c.turns[0].delta_s > 0.3, "{:?}", c.turns[0]);
    }

    #[test]
    fn racing_line_offset_has_a_sign_from_the_reference_cars_right_hand_side() {
        // Both cars travel along +x. The reference car's right-hand direction is +z.
        let path = |dz: f32| {
            let mut l = lap(200.0, None, 0);
            for s in &mut l.samples {
                s.x = s.dist;
                s.z = if (1000.0..1200.0).contains(&s.dist) { dz } else { 0.0 };
                s.rx = 0.0;
                s.rz = 1.0;
            }
            l
        };
        let c = compare(&path(2.5), &path(0.0)).unwrap();
        let o = c.line_offset.as_ref().unwrap();
        assert!((o[(1100.0 / GRID_M) as usize] - 2.5).abs() < 1e-3, "right of the line is positive");
        assert!(o[(500.0 / GRID_M) as usize].abs() < 1e-3);
        assert!((c.turns[0].apex_offset_m.unwrap() - 2.5).abs() < 0.2, "{:?}", c.turns[0]);
        let c = compare(&path(-1.0), &path(0.0)).unwrap();
        assert!(c.line_offset.unwrap()[(1100.0 / GRID_M) as usize] < -0.9);
        // Without position data there is no line comparison, and nothing else breaks.
        assert!(compare(&lap(200.0, None, 0), &lap(200.0, None, 0)).unwrap().line_offset.is_none());
    }

    #[test]
    fn identical_laps_give_zero_and_short_data_is_rejected() {
        let a = lap(180.0, None, 92_000);
        let c = compare(&a, &a).unwrap();
        assert!(c.delta.iter().all(|d| d.abs() < 1e-4) && c.final_delta_s.abs() < 1e-4);
        let short = Lap { samples: a.samples[..10].to_vec(), time_ms: 1, num: 1 };
        assert!(compare(&short, &a).is_none());
    }

    #[test]
    fn time_scaling_matches_real_lap_time_when_plausible() {
        let a = lap(180.0, None, 92_000);
        let c = compare(&a, &a).unwrap();
        // 5000 m at 180 kph is 100 s, 92 s is 8 percent off so scaling applies.
        assert!((c.cur.time.last().unwrap() - 92.0 * 4995.0 / 5000.0).abs() < 0.5);
        let wild = lap(180.0, None, 30_000);
        assert!(*compare(&wild, &wild).unwrap().cur.time.last().unwrap() > 90.0, "implausible time is not used for scaling");
    }
}
