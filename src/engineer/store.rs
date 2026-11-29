//! Saves every clean lap to disk per track, keeps the personal best, and loads reference laps
//! imported from other sources. Standard library only.
//!
//! Lap file: a first line `# time_ms=<n> lap=<n>`, then rows `dist,speed,throttle,brake,steer`
//! and optionally `x,z` (world position) and `rx,rz` (the car's right-hand direction) for the
//! racing line comparison. Missing columns count as unknown, so older and hand-made files load. The same format is used for
//! imported reference laps, so a record lap from any source only needs converting to it.

use super::lap::{Lap, Sample};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const STEP_M: f32 = 4.0;
const KEEP_LAPS: usize = 200;

pub fn root() -> PathBuf {
    match std::env::var_os("APPDATA") {
        Some(d) => PathBuf::from(d).join("Pitcomms").join("laps"),
        None => PathBuf::from("laps"),
    }
}

/// Keeps one sample about every `STEP_M` metres so files stay small.
fn thin(lap: &Lap) -> Vec<Sample> {
    let mut out: Vec<Sample> = Vec::new();
    for s in &lap.samples {
        if out.last().map_or(true, |l| s.dist - l.dist >= STEP_M) {
            out.push(*s);
        }
    }
    out
}

pub fn write_lap(path: &Path, lap: &Lap) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut f = std::io::BufWriter::new(fs::File::create(path)?);
    writeln!(f, "# time_ms={} lap={}", lap.time_ms, lap.num)?;
    for s in thin(lap) {
        writeln!(f, "{:.1},{:.1},{:.3},{:.3},{:.3},{:.2},{:.2},{:.3},{:.3}", s.dist, s.speed, s.throttle, s.brake, s.steer, s.x, s.z, s.rx, s.rz)?;
    }
    f.flush()
}

pub fn read_lap(path: &Path) -> Result<Lap, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut lap = Lap::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(h) = line.strip_prefix('#') {
            for kv in h.split_whitespace() {
                match kv.split_once('=') {
                    Some(("time_ms", v)) => lap.time_ms = v.parse().unwrap_or(0),
                    Some(("lap", v)) => lap.num = v.parse().unwrap_or(0),
                    _ => {}
                }
            }
            continue;
        }
        let f: Vec<f32> = line.split(',').map_while(|c| c.trim().parse::<f32>().ok()).collect();
        if f.len() >= 5 {
            let at = |i: usize| f.get(i).copied().unwrap_or(0.0);
            lap.samples.push(Sample { dist: f[0], speed: f[1], throttle: f[2], brake: f[3], steer: f[4], x: at(5), z: at(6), rx: at(7), rz: at(8) });
        } else if lap.samples.is_empty() && f.len() < 5 {
            continue; // a column header row from a hand-made import
        } else {
            return Err(format!("{}: bad row '{line}'", path.display()));
        }
    }
    if lap.samples.len() < 50 {
        return Err(format!("{}: too few samples to use", path.display()));
    }
    lap.samples.sort_by(|a, b| a.dist.partial_cmp(&b.dist).unwrap_or(std::cmp::Ordering::Equal));
    Ok(lap)
}

pub struct TrackStore {
    pub dir: PathBuf,
}

impl TrackStore {
    pub fn new(base: &Path, track_key: &str) -> Self {
        Self { dir: base.join(track_key) }
    }

    fn best_path(&self) -> PathBuf {
        self.dir.join("best.csv")
    }

    pub fn best(&self) -> Option<Lap> {
        read_lap(&self.best_path()).ok()
    }

    /// Saves a clean lap. Returns true when it is a new personal best.
    pub fn save(&self, lap: &Lap) -> std::io::Result<bool> {
        write_lap(&self.dir.join("history").join(format!("lap-{:04}-{}.csv", lap.num, lap.time_ms)), lap)?;
        let is_best = lap.time_ms > 0 && self.best().map_or(true, |b| lap.time_ms < b.time_ms);
        if is_best {
            write_lap(&self.best_path(), lap)?;
        }
        self.prune();
        Ok(is_best)
    }

    fn prune(&self) {
        let Ok(rd) = fs::read_dir(self.dir.join("history")) else { return };
        let mut files: Vec<(std::time::SystemTime, PathBuf)> =
            rd.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
        if files.len() <= KEEP_LAPS {
            return;
        }
        files.sort();
        for (_, p) in &files[..files.len() - KEEP_LAPS] {
            let _ = fs::remove_file(p);
        }
    }

    /// Imported reference laps: any `*.csv` in the `refs` folder. Returns (display name, lap).
    pub fn references(&self) -> Vec<(String, Lap)> {
        let Ok(rd) = fs::read_dir(self.dir.join("refs")) else { return Vec::new() };
        let mut out: Vec<(String, Lap)> = rd
            .flatten()
            .filter(|e| e.path().extension().map_or(false, |x| x.eq_ignore_ascii_case("csv")))
            .filter_map(|e| {
                let name = e.path().file_stem()?.to_string_lossy().to_string();
                read_lap(&e.path()).ok().map(|l| (name, l))
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    pub fn refs_dir(&self) -> PathBuf {
        self.dir.join("refs")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lap(time_ms: u32, num: u8) -> Lap {
        let samples = (0..2000).map(|k| Sample { dist: k as f32, speed: 100.0 + (k % 50) as f32, throttle: 0.5, brake: 0.0, steer: -0.1, x: k as f32 * 2.0, z: -7.5, rx: 0.0, rz: 1.0 }).collect();
        Lap { samples, time_ms, num }
    }

    fn tmp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("pwstore_{}_{name}", std::process::id()))
    }

    #[test]
    fn round_trip_thins_samples() {
        let d = tmp("rt");
        let p = d.join("x.csv");
        write_lap(&p, &lap(90_123, 4)).unwrap();
        let r = read_lap(&p).unwrap();
        assert_eq!((r.time_ms, r.num), (90_123, 4));
        assert_eq!(r.samples.len(), 500); // 2000 m at one sample per 4 m
        assert!((r.samples[1].dist - 4.0).abs() < 0.1 && (r.samples[1].steer + 0.1).abs() < 1e-3);
        assert!((r.samples[1].x - 8.0).abs() < 0.05 && (r.samples[1].z + 7.5).abs() < 0.05 && (r.samples[1].rz - 1.0).abs() < 1e-3);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn best_only_improves_and_history_is_kept() {
        let d = tmp("best");
        let s = TrackStore::new(&d, "3-sakhir");
        assert!(s.save(&lap(91_000, 1)).unwrap());
        assert!(!s.save(&lap(92_000, 2)).unwrap());
        assert!(s.save(&lap(90_500, 3)).unwrap());
        assert_eq!(s.best().unwrap().time_ms, 90_500);
        assert_eq!(fs::read_dir(d.join("3-sakhir").join("history")).unwrap().count(), 3);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn imports_with_header_row_and_extra_columns_and_rejects_junk() {
        let d = tmp("imp");
        let s = TrackStore::new(&d, "t");
        fs::create_dir_all(s.refs_dir()).unwrap();
        let mut text = String::from("dist,speed,throttle,brake,steer,x,z\n# time_ms=88000\n");
        for k in 0..100 {
            text += &format!("{},{},1,0,0,5.5,6.5\n", k * 5, 200 + k);
        }
        fs::write(s.refs_dir().join("world-record.csv"), text).unwrap();
        fs::write(s.refs_dir().join("broken.csv"), "dist,speed\n1,2\n").unwrap();
        fs::write(s.refs_dir().join("notes.txt"), "ignored").unwrap();
        let refs = s.references();
        assert_eq!(refs.len(), 1);
        assert_eq!((refs[0].0.as_str(), refs[0].1.time_ms, refs[0].1.samples.len()), ("world-record", 88_000, 100));
        let _ = fs::remove_dir_all(d);
    }
}
