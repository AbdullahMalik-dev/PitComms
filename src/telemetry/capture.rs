//! Raw UDP packet capture. Standard library only.
//!
//! File format: the 8 bytes "PWCAP001", then repeated records of
//! [u32 length][u32 milliseconds since capture start][packet bytes], all little endian.
//! Captures let packets from the real game be replayed through the parser and engineer logic
//! on another machine, and let layout differences between game versions be checked.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::time::Instant;

const MAGIC: &[u8; 8] = b"PWCAP001";
const MAX_PACKET: usize = 4096;

pub struct CaptureWriter {
    out: BufWriter<File>,
    start: Instant,
    pub packets: u64,
}

impl CaptureWriter {
    pub fn create(path: &Path) -> io::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut out = BufWriter::new(File::create(path)?);
        out.write_all(MAGIC)?;
        Ok(Self { out, start: Instant::now(), packets: 0 })
    }

    pub fn write(&mut self, packet: &[u8]) -> io::Result<()> {
        let ms = self.start.elapsed().as_millis().min(u32::MAX as u128) as u32;
        self.write_at(ms, packet)
    }

    pub fn write_at(&mut self, ms: u32, packet: &[u8]) -> io::Result<()> {
        self.out.write_all(&(packet.len() as u32).to_le_bytes())?;
        self.out.write_all(&ms.to_le_bytes())?;
        self.out.write_all(packet)?;
        self.packets += 1;
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<u64> {
        self.out.flush()?;
        Ok(self.packets)
    }
}

pub struct CaptureReader<R: Read> {
    input: R,
}

impl CaptureReader<BufReader<File>> {
    pub fn open(path: &Path) -> io::Result<Self> {
        Self::new(BufReader::new(File::open(path)?))
    }
}

impl<R: Read> CaptureReader<R> {
    pub fn new(mut input: R) -> io::Result<Self> {
        let mut m = [0u8; 8];
        input.read_exact(&mut m)?;
        if &m != MAGIC {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "not a Pitcomms capture file"));
        }
        Ok(Self { input })
    }
}

impl<R: Read> Iterator for CaptureReader<R> {
    /// (milliseconds since start, packet bytes)
    type Item = (u32, Vec<u8>);

    fn next(&mut self) -> Option<Self::Item> {
        let mut h = [0u8; 8];
        self.input.read_exact(&mut h).ok()?;
        let len = u32::from_le_bytes([h[0], h[1], h[2], h[3]]) as usize;
        let ms = u32::from_le_bytes([h[4], h[5], h[6], h[7]]);
        if len > MAX_PACKET {
            return None;
        }
        let mut buf = vec![0u8; len];
        self.input.read_exact(&mut buf).ok()?;
        Some((ms, buf))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_truncation() {
        let dir = std::env::temp_dir().join(format!("pwcap_test_{}", std::process::id()));
        let path = dir.join("a.pwcap");
        let mut w = CaptureWriter::create(&path).unwrap();
        w.write_at(5, &[1, 2, 3]).unwrap();
        w.write_at(40, &[9; 100]).unwrap();
        assert_eq!(w.finish().unwrap(), 2);
        let recs: Vec<_> = CaptureReader::open(&path).unwrap().collect();
        assert_eq!(recs.len(), 2);
        assert_eq!((recs[0].0, recs[0].1.clone()), (5, vec![1, 2, 3]));
        assert_eq!(recs[1].1.len(), 100);

        // A file cut off mid-record (game closed, power loss) still yields the complete records.
        let bytes = std::fs::read(&path).unwrap();
        let cut = CaptureReader::new(&bytes[..bytes.len() - 20]).unwrap().count();
        assert_eq!(cut, 1);
        assert!(CaptureReader::new(&b"NOTACAPTURE"[..]).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
