//! UDP packet parser for EA SPORTS F1 25 and the F1 25 2026 Season Pack (F1 26).
//!
//! Standard library only, so it can be tested in isolation. Per-car arrays are split by the
//! stride found in the packet itself. If the stride is larger than the known layout (a new
//! game version added fields) the packet is still read, but `layout_ok` is false so the UI can
//! warn. If it is smaller the packet is rejected rather than misread.

pub const HEADER_LEN: usize = 29;
pub const MAX_CARS: usize = 22;

pub const ID_MOTION: u8 = 0;
pub const ID_SESSION: u8 = 1;
pub const ID_LAP_DATA: u8 = 2;
pub const ID_EVENT: u8 = 3;
pub const ID_CAR_TELEMETRY: u8 = 6;
pub const ID_CAR_STATUS: u8 = 7;
pub const ID_FINAL: u8 = 8;
pub const ID_CAR_DAMAGE: u8 = 10;
pub const ID_MOTION_EX: u8 = 13;

#[derive(Debug, Clone, Copy, Default)]
pub struct Header {
    pub format: u16,
    pub game_year: u8,
    pub packet_id: u8,
    pub session_uid: u64,
    pub session_time: f32,
    pub frame: u32,
    pub player: u8,
    pub secondary: u8,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SessionInfo {
    pub weather: u8,
    pub track_temp: i8,
    pub air_temp: i8,
    pub total_laps: u8,
    pub track_length: u16,
    pub session_type: u8,
    pub track_id: i8,
    pub safety_car: u8,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct LapInfo {
    pub last_lap_ms: u32,
    pub current_lap_ms: u32,
    pub delta_front_ms: u32,
    pub delta_leader_ms: u32,
    pub lap_distance: f32,
    pub total_distance: f32,
    pub position: u8,
    pub lap_num: u8,
    pub pit_status: u8,
    pub num_pit_stops: u8,
    pub sector: u8,
    pub lap_invalid: bool,
    pub penalties_s: u8,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CarTelemetry {
    pub speed_kph: u16,
    pub throttle: f32,
    pub steer: f32,
    pub brake: f32,
    pub gear: i8,
    pub rpm: u16,
    pub drs: bool,
    pub brake_temp: [u16; 4],
    pub tyre_surface: [u8; 4],
    pub tyre_inner: [u8; 4],
    pub engine_temp: u16,
    pub tyre_pressure: [f32; 4],
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CarStatus {
    pub fuel_mix: u8,
    pub brake_bias: u8,
    pub fuel_in_tank: f32,
    pub fuel_capacity: f32,
    pub fuel_laps_remaining: f32,
    pub tyre_compound: u8,
    pub visual_compound: u8,
    pub tyre_age_laps: u8,
    pub fia_flag: i8,
    pub ers_store: f32,
    pub ers_mode: u8,
    pub ers_deployed: f32,
    /// The game says DRS (or the 2026 equivalent) can be used right now. Offset checked against
    /// the F1 25 layout, but not yet against a real 2026 packet.
    pub drs_allowed: bool,
    pub drs_distance: u16,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CarMotion {
    pub x: f32,
    pub z: f32,
    /// The car's right-hand direction on the ground plane, unit length. Gives a left or right sign
    /// without assuming the game's coordinate handedness.
    pub rx: f32,
    pub rz: f32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FinalCar {
    pub position: u8,
    pub num_laps: u8,
    pub grid: u8,
    pub points: u8,
    pub pit_stops: u8,
    /// 2 active, 3 finished, 4 did not finish, 5 disqualified, 6 not classified, 7 retired.
    pub result_status: u8,
    pub best_lap_ms: u32,
    pub total_time_s: f64,
    pub penalties_s: u8,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CarDamage {
    pub tyre_wear: [f32; 4],
    pub tyre_damage: [u8; 4],
    pub brake_damage: [u8; 4],
    pub fl_wing: u8,
    pub fr_wing: u8,
    pub rear_wing: u8,
    pub floor: u8,
    pub diffuser: u8,
    pub sidepod: u8,
    pub gearbox: u8,
    pub engine: u8,
}

#[derive(Debug, Clone)]
pub enum Body {
    Session(SessionInfo),
    Lap(Vec<LapInfo>),
    Telemetry(Vec<CarTelemetry>),
    Status(Vec<CarStatus>),
    Damage(Vec<CarDamage>),
    Motion(Vec<CarMotion>),
    Final(Vec<FinalCar>),
    /// Wheel slip ratio of the player car, ordered RL, RR, FL, FR.
    MotionEx([f32; 4]),
    Event([u8; 4]),
    /// Known packet id, but the layout was too small to read safely.
    Unsupported(u8),
    Other(u8),
}

#[derive(Debug, Clone)]
pub struct Parsed {
    pub header: Header,
    pub body: Body,
    pub layout_ok: bool,
}

fn u8at(b: &[u8], o: usize) -> u8 { b[o] }
fn i8at(b: &[u8], o: usize) -> i8 { b[o] as i8 }
fn u16at(b: &[u8], o: usize) -> u16 { u16::from_le_bytes([b[o], b[o + 1]]) }
fn i16at(b: &[u8], o: usize) -> i16 { i16::from_le_bytes([b[o], b[o + 1]]) }
fn u32at(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
fn u64at(b: &[u8], o: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[o..o + 8]);
    u64::from_le_bytes(a)
}
fn f32at(b: &[u8], o: usize) -> f32 { f32::from_bits(u32at(b, o)) }
fn f32x4(b: &[u8], o: usize) -> [f32; 4] { [f32at(b, o), f32at(b, o + 4), f32at(b, o + 8), f32at(b, o + 12)] }
fn u8x4(b: &[u8], o: usize) -> [u8; 4] { [b[o], b[o + 1], b[o + 2], b[o + 3]] }
fn ms(ms_part: u16, minutes: u8) -> u32 { minutes as u32 * 60_000 + ms_part as u32 }

pub fn parse_header(buf: &[u8]) -> Option<Header> {
    if buf.len() < HEADER_LEN {
        return None;
    }
    Some(Header {
        format: u16at(buf, 0),
        game_year: u8at(buf, 2),
        packet_id: u8at(buf, 6),
        session_uid: u64at(buf, 7),
        session_time: f32at(buf, 15),
        frame: u32at(buf, 19),
        player: u8at(buf, 27),
        secondary: u8at(buf, 28),
    })
}

/// Splits the per-car array into `MAX_CARS` records. Returns the records and the stride found.
fn cars<T>(payload: &[u8], trailer: usize, min_stride: usize, f: impl Fn(&[u8], usize) -> T) -> Option<(Vec<T>, usize)> {
    let body = payload.len().checked_sub(trailer)?;
    let stride = body / MAX_CARS;
    if stride < min_stride {
        return None;
    }
    let v = (0..MAX_CARS).map(|i| f(&payload[i * stride..(i + 1) * stride], stride)).collect();
    Some((v, stride))
}

pub fn parse(buf: &[u8]) -> Option<Parsed> {
    let header = parse_header(buf)?;
    let p = &buf[HEADER_LEN..];
    let mut layout_ok = true;
    let body = match header.packet_id {
        ID_SESSION if p.len() >= 126 => Body::Session(SessionInfo {
            weather: u8at(p, 0),
            track_temp: i8at(p, 1),
            air_temp: i8at(p, 2),
            total_laps: u8at(p, 3),
            track_length: u16at(p, 4),
            session_type: u8at(p, 6),
            track_id: i8at(p, 7),
            safety_car: u8at(p, 124),
        }),
        ID_LAP_DATA => match cars(p, 2, 57, |c, _| LapInfo {
            last_lap_ms: u32at(c, 0),
            current_lap_ms: u32at(c, 4),
            delta_front_ms: ms(u16at(c, 14), u8at(c, 16)),
            delta_leader_ms: ms(u16at(c, 17), u8at(c, 19)),
            lap_distance: f32at(c, 20),
            total_distance: f32at(c, 24),
            position: u8at(c, 32),
            lap_num: u8at(c, 33),
            pit_status: u8at(c, 34),
            num_pit_stops: u8at(c, 35),
            sector: u8at(c, 36),
            lap_invalid: u8at(c, 37) != 0,
            penalties_s: u8at(c, 38),
        }) {
            Some((v, stride)) => {
                layout_ok = stride == 57;
                Body::Lap(v)
            }
            None => Body::Unsupported(header.packet_id),
        },
        ID_CAR_TELEMETRY => match cars(p, 3, 60, |c, _| CarTelemetry {
            speed_kph: u16at(c, 0),
            throttle: f32at(c, 2),
            steer: f32at(c, 6),
            brake: f32at(c, 10),
            gear: i8at(c, 15),
            rpm: u16at(c, 16),
            drs: u8at(c, 18) != 0,
            brake_temp: [u16at(c, 22), u16at(c, 24), u16at(c, 26), u16at(c, 28)],
            tyre_surface: u8x4(c, 30),
            tyre_inner: u8x4(c, 34),
            engine_temp: u16at(c, 38),
            tyre_pressure: f32x4(c, 40),
        }) {
            Some((v, stride)) => {
                layout_ok = stride == 60;
                Body::Telemetry(v)
            }
            None => Body::Unsupported(header.packet_id),
        },
        ID_CAR_STATUS => match cars(p, 0, 55, |c, _| CarStatus {
            fuel_mix: u8at(c, 2),
            brake_bias: u8at(c, 3),
            fuel_in_tank: f32at(c, 5),
            fuel_capacity: f32at(c, 9),
            fuel_laps_remaining: f32at(c, 13),
            tyre_compound: u8at(c, 25),
            visual_compound: u8at(c, 26),
            tyre_age_laps: u8at(c, 27),
            fia_flag: i8at(c, 28),
            ers_store: f32at(c, 37),
            ers_mode: u8at(c, 41),
            ers_deployed: f32at(c, 50),
            drs_allowed: u8at(c, 22) == 1,
            drs_distance: u16at(c, 23),
        }) {
            Some((v, stride)) => {
                layout_ok = stride == 55;
                Body::Status(v)
            }
            None => Body::Unsupported(header.packet_id),
        },
        ID_CAR_DAMAGE => match cars(p, 0, 42, |c, stride| {
            // F1 24 layout is 42 bytes. F1 25 added four tyre blister bytes, making it 46.
            let w = if stride >= 46 { 28 } else { 24 };
            CarDamage {
                tyre_wear: f32x4(c, 0),
                tyre_damage: u8x4(c, 16),
                brake_damage: u8x4(c, 20),
                fl_wing: u8at(c, w),
                fr_wing: u8at(c, w + 1),
                rear_wing: u8at(c, w + 2),
                floor: u8at(c, w + 3),
                diffuser: u8at(c, w + 4),
                sidepod: u8at(c, w + 5),
                gearbox: u8at(c, w + 8),
                engine: u8at(c, w + 9),
            }
        }) {
            Some((v, stride)) => {
                layout_ok = stride == 42 || stride == 46;
                Body::Damage(v)
            }
            None => Body::Unsupported(header.packet_id),
        },
        ID_MOTION => match cars(p, 0, 60, |c, _| CarMotion {
            x: f32at(c, 0),
            z: f32at(c, 8),
            rx: i16at(c, 30) as f32 / 32767.0,
            rz: i16at(c, 34) as f32 / 32767.0,
        }) {
            Some((v, stride)) => {
                layout_ok = stride == 60;
                Body::Motion(v)
            }
            None => Body::Unsupported(header.packet_id),
        },
        ID_FINAL if !p.is_empty() => match cars(&p[1..], 0, 46, |c, _| FinalCar {
            position: u8at(c, 0),
            num_laps: u8at(c, 1),
            grid: u8at(c, 2),
            points: u8at(c, 3),
            pit_stops: u8at(c, 4),
            result_status: u8at(c, 5),
            best_lap_ms: u32at(c, 7),
            total_time_s: f64::from_bits(u64at(c, 11)),
            penalties_s: u8at(c, 19),
        }) {
            Some((v, stride)) => {
                layout_ok = stride == 46;
                Body::Final(v)
            }
            None => Body::Unsupported(header.packet_id),
        },
        ID_MOTION_EX if p.len() >= 80 => Body::MotionEx(f32x4(p, 64)),
        ID_EVENT if p.len() >= 4 => Body::Event([p[0], p[1], p[2], p[3]]),
        id @ (ID_SESSION | ID_MOTION_EX | ID_EVENT | ID_FINAL) => Body::Unsupported(id),
        id => Body::Other(id),
    };
    Some(Parsed { header, body, layout_ok })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(id: u8, player: u8, secondary: u8) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend(2025u16.to_le_bytes());
        v.extend([25, 1, 0, 1, id]);
        v.extend(7u64.to_le_bytes());
        v.extend(1.5f32.to_le_bytes());
        v.extend(10u32.to_le_bytes());
        v.extend(10u32.to_le_bytes());
        v.extend([player, secondary]);
        assert_eq!(v.len(), HEADER_LEN);
        v
    }

    fn packet(id: u8, payload_len: usize) -> Vec<u8> {
        let mut v = header(id, 3, 255);
        v.resize(HEADER_LEN + payload_len, 0);
        v
    }

    fn put_f32(b: &mut [u8], o: usize, x: f32) { b[o..o + 4].copy_from_slice(&x.to_le_bytes()); }
    fn put_u16(b: &mut [u8], o: usize, x: u16) { b[o..o + 2].copy_from_slice(&x.to_le_bytes()); }
    fn put_u32(b: &mut [u8], o: usize, x: u32) { b[o..o + 4].copy_from_slice(&x.to_le_bytes()); }

    #[test]
    fn header_fields() {
        let h = parse_header(&header(6, 4, 9)).unwrap();
        assert_eq!((h.format, h.game_year, h.packet_id), (2025, 25, 6));
        assert_eq!((h.session_uid, h.frame, h.player, h.secondary), (7, 10, 4, 9));
        assert!((h.session_time - 1.5).abs() < 1e-6);
        assert!(parse_header(&[0u8; 28]).is_none());
    }

    #[test]
    fn lap_data() {
        let mut b = packet(ID_LAP_DATA, 22 * 57 + 2);
        let c = HEADER_LEN + 3 * 57;
        put_u32(&mut b, c, 91_234);
        put_u32(&mut b, c + 4, 45_000);
        put_u16(&mut b, c + 14, 500);
        b[c + 16] = 0;
        put_u16(&mut b, c + 17, 12_345);
        b[c + 19] = 1;
        put_f32(&mut b, c + 20, 1234.5);
        b[c + 32] = 5;
        b[c + 33] = 7;
        b[c + 35] = 2;
        b[c + 37] = 1;
        let r = parse(&b).unwrap();
        assert!(r.layout_ok);
        let Body::Lap(v) = r.body else { panic!("not lap data") };
        assert_eq!(v.len(), MAX_CARS);
        let l = v[3];
        assert_eq!((l.last_lap_ms, l.current_lap_ms), (91_234, 45_000));
        assert_eq!((l.delta_front_ms, l.delta_leader_ms), (500, 72_345));
        assert_eq!((l.position, l.lap_num, l.num_pit_stops), (5, 7, 2));
        assert!(l.lap_invalid);
        assert!((l.lap_distance - 1234.5).abs() < 1e-3);
        assert_eq!(v[0].position, 0);
    }

    #[test]
    fn car_telemetry() {
        let mut b = packet(ID_CAR_TELEMETRY, 22 * 60 + 3);
        let c = HEADER_LEN;
        put_u16(&mut b, c, 312);
        put_f32(&mut b, c + 2, 0.75);
        put_f32(&mut b, c + 6, -0.2);
        put_f32(&mut b, c + 10, 0.5);
        b[c + 15] = 7;
        b[c + 18] = 1;
        put_u16(&mut b, c + 22, 640);
        b[c + 34..c + 38].copy_from_slice(&[90, 91, 99, 100]);
        put_f32(&mut b, c + 40, 23.5);
        let r = parse(&b).unwrap();
        assert!(r.layout_ok);
        let Body::Telemetry(v) = r.body else { panic!("not telemetry") };
        let t = v[0];
        assert_eq!((t.speed_kph, t.gear, t.drs), (312, 7, true));
        assert!((t.throttle - 0.75).abs() < 1e-6 && (t.steer + 0.2).abs() < 1e-6 && (t.brake - 0.5).abs() < 1e-6);
        assert_eq!((t.brake_temp[0], t.tyre_inner), (640, [90, 91, 99, 100]));
        assert!((t.tyre_pressure[0] - 23.5).abs() < 1e-6);
    }

    #[test]
    fn car_status() {
        let mut b = packet(ID_CAR_STATUS, 22 * 55);
        let c = HEADER_LEN + 55;
        b[c + 3] = 56;
        put_f32(&mut b, c + 5, 30.0);
        put_f32(&mut b, c + 13, 12.5);
        b[c + 25] = 17;
        b[c + 27] = 9;
        put_f32(&mut b, c + 37, 2_000_000.0);
        let Body::Status(v) = parse(&b).unwrap().body else { panic!("not status") };
        let s = v[1];
        assert_eq!((s.brake_bias, s.tyre_compound, s.tyre_age_laps), (56, 17, 9));
        assert!((s.fuel_in_tank - 30.0).abs() < 1e-6 && (s.fuel_laps_remaining - 12.5).abs() < 1e-6);
        assert!((s.ers_store - 2_000_000.0).abs() < 1.0);
    }

    #[test]
    fn damage_f1_25_and_f1_24_layouts() {
        for (stride, wing_at) in [(46usize, 28usize), (42, 24)] {
            let mut b = packet(ID_CAR_DAMAGE, 22 * stride);
            let c = HEADER_LEN + 2 * stride;
            put_f32(&mut b, c, 41.0);
            put_f32(&mut b, c + 12, 55.0);
            b[c + wing_at] = 30;
            b[c + wing_at + 1] = 12;
            b[c + wing_at + 2] = 5;
            let r = parse(&b).unwrap();
            assert!(r.layout_ok, "stride {stride}");
            let Body::Damage(v) = r.body else { panic!("not damage") };
            let d = v[2];
            assert_eq!((d.fl_wing, d.fr_wing, d.rear_wing), (30, 12, 5), "stride {stride}");
            assert!((d.tyre_wear[0] - 41.0).abs() < 1e-6 && (d.tyre_wear[3] - 55.0).abs() < 1e-6);
        }
    }

    #[test]
    fn unknown_larger_layout_is_flagged_but_readable() {
        let b = packet(ID_CAR_TELEMETRY, 22 * 64 + 3);
        let r = parse(&b).unwrap();
        assert!(!r.layout_ok);
        assert!(matches!(r.body, Body::Telemetry(_)));
    }

    #[test]
    fn too_small_layout_is_rejected() {
        let r = parse(&packet(ID_CAR_TELEMETRY, 22 * 50 + 3)).unwrap();
        assert!(matches!(r.body, Body::Unsupported(ID_CAR_TELEMETRY)));
        assert!(matches!(parse(&packet(ID_LAP_DATA, 10)).unwrap().body, Body::Unsupported(_)));
    }

    #[test]
    fn drs_flag_motion_and_final_classification() {
        let mut b = packet(ID_CAR_STATUS, 22 * 55);
        let c = HEADER_LEN + 4 * 55;
        b[c + 22] = 1;
        put_u16(&mut b, c + 23, 310);
        let Body::Status(v) = parse(&b).unwrap().body else { panic!("not status") };
        assert!(v[4].drs_allowed && v[4].drs_distance == 310 && !v[0].drs_allowed);

        let mut m = packet(ID_MOTION, 22 * 60);
        let c = HEADER_LEN + 3 * 60;
        put_f32(&mut m, c, 120.5);
        put_f32(&mut m, c + 8, -40.25);
        m[c + 30..c + 32].copy_from_slice(&(16384i16).to_le_bytes());
        m[c + 34..c + 36].copy_from_slice(&(-16384i16).to_le_bytes());
        let r = parse(&m).unwrap();
        assert!(r.layout_ok);
        let Body::Motion(v) = r.body else { panic!("not motion") };
        assert!((v[3].x - 120.5).abs() < 1e-4 && (v[3].z + 40.25).abs() < 1e-4);
        assert!((v[3].rx - 0.5).abs() < 1e-3 && (v[3].rz + 0.5).abs() < 1e-3);

        let mut f = packet(ID_FINAL, 1 + 22 * 46);
        f[HEADER_LEN] = 20;
        let c = HEADER_LEN + 1 + 46; // car 1
        f[c] = 3;
        f[c + 1] = 57;
        f[c + 2] = 7;
        f[c + 3] = 15;
        f[c + 5] = 3;
        put_u32(&mut f, c + 7, 91_000);
        f[c + 11..c + 19].copy_from_slice(&5400.5f64.to_le_bytes());
        let r = parse(&f).unwrap();
        assert!(r.layout_ok);
        let Body::Final(v) = r.body else { panic!("not final") };
        assert_eq!((v[1].position, v[1].num_laps, v[1].grid, v[1].points, v[1].result_status), (3, 57, 7, 15, 3));
        assert_eq!(v[1].best_lap_ms, 91_000);
        assert!((v[1].total_time_s - 5400.5).abs() < 1e-6);
        assert!(matches!(parse(&packet(ID_FINAL, 10)).unwrap().body, Body::Unsupported(ID_FINAL)));
    }

    #[test]
    fn session_motion_ex_event() {
        let mut b = packet(ID_SESSION, 200);
        let p = HEADER_LEN;
        b[p + 3] = 57;
        put_u16(&mut b, p + 4, 5412);
        b[p + 6] = 15;
        b[p + 7] = 11;
        b[p + 124] = 1;
        let Body::Session(s) = parse(&b).unwrap().body else { panic!("not session") };
        assert_eq!((s.total_laps, s.track_length, s.session_type, s.track_id, s.safety_car), (57, 5412, 15, 11, 1));

        let mut m = packet(ID_MOTION_EX, 208);
        put_f32(&mut m, HEADER_LEN + 64, -0.4);
        put_f32(&mut m, HEADER_LEN + 76, 0.1);
        let Body::MotionEx(s) = parse(&m).unwrap().body else { panic!("not motion ex") };
        assert!((s[0] + 0.4).abs() < 1e-6 && (s[3] - 0.1).abs() < 1e-6);

        let mut e = packet(ID_EVENT, 12);
        e[HEADER_LEN..HEADER_LEN + 4].copy_from_slice(b"SCAR");
        assert!(matches!(parse(&e).unwrap().body, Body::Event(c) if &c == b"SCAR"));
        assert!(matches!(parse(&packet(99, 100)).unwrap().body, Body::Other(99)));
    }
}
