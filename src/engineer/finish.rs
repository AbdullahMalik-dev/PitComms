//! Radio messages at the end of a race. Fixed wording by finishing position. Standard library only.

/// Result status values from the final classification packet.
pub const FINISHED: u8 = 3;
pub const DID_NOT_FINISH: u8 = 4;
pub const DISQUALIFIED: u8 = 5;
pub const NOT_CLASSIFIED: u8 = 6;
pub const RETIRED: u8 = 7;

pub fn congratulation(position: u8, grid: u8, status: u8) -> String {
    match status {
        DID_NOT_FINISH | RETIRED => return "That is the end of our race today. We did not see the flag. We will go through what happened. Head up, we go again.".to_string(),
        DISQUALIFIED => return "We have been disqualified. We will look into it with the team and come back stronger.".to_string(),
        NOT_CLASSIFIED => return "Not classified this time. We will review it together and come back stronger.".to_string(),
        _ => {}
    }
    let mut text = match position {
        0 => return "Chequered flag. Good work today.".to_string(),
        1 => "That is P1! Brilliant, brilliant drive. Congratulations, that is the win.".to_string(),
        2 => "P2! Great drive, that is a podium. Well done.".to_string(),
        3 => "P3! That is a podium, good job. Well done.".to_string(),
        4 => "P4, just off the podium but a strong drive. Good points.".to_string(),
        5..=10 => format!("P{position}, points in the bag. Good drive."),
        _ => format!("P{position}. Not the result we wanted, but we will learn from it and come back stronger."),
    };
    if grid > 0 && position > 0 && position < grid {
        let n = grid - position;
        text.push_str(&format!(" You gained {n} {} from the start.", if n == 1 { "place" } else { "places" }));
    }
    text
}

pub fn team_line(points: u32) -> String {
    format!("Team total from this race, {points} {}.", if points == 1 { "point" } else { "points" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wording_by_position() {
        assert!(congratulation(1, 1, FINISHED).starts_with("That is P1"));
        assert!(congratulation(2, 2, FINISHED).contains("podium"));
        assert!(congratulation(3, 3, FINISHED).starts_with("P3"));
        assert!(congratulation(4, 4, FINISHED).contains("just off the podium"));
        assert_eq!(congratulation(7, 7, FINISHED), "P7, points in the bag. Good drive.");
        assert!(congratulation(10, 10, FINISHED).contains("points in the bag"));
        assert!(congratulation(11, 11, FINISHED).starts_with("P11. Not the result"));
        assert!(congratulation(18, 18, FINISHED).contains("come back stronger"));
    }

    #[test]
    fn places_gained_and_non_finishers() {
        assert!(congratulation(3, 8, FINISHED).ends_with("You gained 5 places from the start."));
        assert!(congratulation(9, 10, FINISHED).ends_with("You gained 1 place from the start."));
        assert!(!congratulation(5, 5, FINISHED).contains("gained"));
        assert!(!congratulation(8, 3, FINISHED).contains("gained"));
        assert!(congratulation(0, 0, DID_NOT_FINISH).contains("did not see the flag"));
        assert!(congratulation(12, 12, RETIRED).contains("did not see the flag"));
        assert!(congratulation(5, 5, DISQUALIFIED).contains("disqualified"));
        assert!(congratulation(20, 20, NOT_CLASSIFIED).contains("Not classified"));
        assert_eq!(congratulation(0, 0, FINISHED), "Chequered flag. Good work today.");
        assert_eq!(team_line(1), "Team total from this race, 1 point.");
        assert_eq!(team_line(33), "Team total from this race, 33 points.");
    }
}
