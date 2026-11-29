//! Track id to name. Ids follow the EA UDP specification for F1 25. They were written from the
//! published list, so check any track you drive. An id not in the table shows as "Track N", and
//! a newly added track (for example in the 2026 pack) only needs one line added here.

const TRACKS: &[(i8, &str)] = &[
    (0, "Melbourne"),
    (1, "Paul Ricard"),
    (2, "Shanghai"),
    (3, "Sakhir (Bahrain)"),
    (4, "Catalunya"),
    (5, "Monaco"),
    (6, "Montreal"),
    (7, "Silverstone"),
    (8, "Hockenheim"),
    (9, "Hungaroring"),
    (10, "Spa"),
    (11, "Monza"),
    (12, "Singapore"),
    (13, "Suzuka"),
    (14, "Abu Dhabi"),
    (15, "Texas"),
    (16, "Brazil"),
    (17, "Austria"),
    (18, "Sochi"),
    (19, "Mexico"),
    (20, "Baku (Azerbaijan)"),
    (21, "Sakhir Short"),
    (22, "Silverstone Short"),
    (23, "Texas Short"),
    (24, "Suzuka Short"),
    (25, "Hanoi"),
    (26, "Zandvoort"),
    (27, "Imola"),
    (28, "Portimao"),
    (29, "Jeddah"),
    (30, "Miami"),
    (31, "Las Vegas"),
    (32, "Losail"),
    (39, "Silverstone (Reverse)"),
    (40, "Austria (Reverse)"),
    (41, "Zandvoort (Reverse)"),
];

pub fn name(id: i8) -> String {
    if id < 0 {
        return "Unknown track".to_string();
    }
    TRACKS.iter().find(|t| t.0 == id).map_or_else(|| format!("Track {id}"), |t| t.1.to_string())
}

/// Stable key for file names: lowercase letters and digits only, with the id so two layouts of
/// one circuit never share a file.
pub fn key(id: i8) -> String {
    let n: String = name(id).to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    format!("{id}-{}", n.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_keys_and_unknowns() {
        assert_eq!(name(5), "Monaco");
        assert_eq!(name(99), "Track 99");
        assert_eq!(name(-1), "Unknown track");
        assert_eq!(key(3), "3-sakhir-bahrain");
        assert_eq!(key(39), "39-silverstone-reverse");
        let mut ids: Vec<_> = TRACKS.iter().map(|t| t.0).collect();
        ids.dedup();
        assert_eq!(ids.len(), TRACKS.len());
    }
}
