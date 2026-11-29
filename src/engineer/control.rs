//! Runtime alert controls driven from the chat box. Standard library only.
//!
//! Everything here lives in memory for the current run and is never saved, so a restart gives a
//! clean engineer. Typed text goes through `parse` (plain phrases). A reply from the AI provider
//! may carry directives like `[[mute fuel]]`, which go through `parse_directive`. Both produce the
//! same small set of commands, so neither a typed sentence nor the AI can change anything outside it.

use super::strategy::Topic;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command {
    Mute(Topic),
    Unmute(Topic),
    /// Alert more often about a topic.
    More(Topic),
    /// Back to the normal rate for a topic.
    Normal(Topic),
    MuteAll,
    ResetAll,
    IgnoreFuelLabel(bool),
    SetPitLoss(f32),
    SetWearLimit(f32),
}

#[derive(Default, Clone, Debug)]
pub struct Controls {
    muted: HashSet<Topic>,
    boosted: HashSet<Topic>,
    pub mute_all: bool,
    pub ignore_fuel_label: bool,
    pub pit_loss_s: Option<f32>,
    pub wear_limit: Option<f32>,
}

const TOPICS: &[(Topic, &[&str], &str)] = &[
    (Topic::Fuel, &["fuel"], "fuel"),
    (Topic::Tyres, &["tyre", "tire", "wear"], "tyre"),
    (Topic::Pit, &["pit", "box"], "pit"),
    (Topic::Wing, &["wing", "damage"], "wing"),
    (Topic::Drs, &["drs", "overtake", "boost"], "drs"),
    (Topic::Push, &["push", "attack"], "push"),
    (Topic::Defend, &["defend", "defence", "defense"], "defend"),
    (Topic::Ers, &["ers", "battery", "harvest"], "ers"),
    (Topic::Bias, &["bias", "lockup", "lock up"], "bias"),
    (Topic::Team, &["team"], "team"),
    (Topic::Info, &["gap", "comfortable", "pace"], "info"),
    (Topic::Brief, &["briefing", "brief"], "brief"),
];

pub fn topic_name(t: Topic) -> &'static str {
    TOPICS.iter().find(|x| x.0 == t).map_or("alert", |x| x.2)
}

fn topic_in(text: &str) -> Option<Topic> {
    // Longest keyword wins so "brake bias" is bias, not a pit call because of "box".
    TOPICS.iter().flat_map(|(t, kws, _)| kws.iter().map(move |k| (*t, *k))).filter(|(_, k)| text.contains(k)).max_by_key(|(_, k)| k.len()).map(|(t, _)| t)
}

fn number_in(text: &str) -> Option<f32> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.')).filter(|w| !w.is_empty()).find_map(|w| w.parse::<f32>().ok())
}

fn has_any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| text.contains(w))
}

fn checked_pit_loss(v: f32) -> Option<Command> {
    (10.0..=40.0).contains(&v).then_some(Command::SetPitLoss(v))
}

fn checked_wear(v: f32) -> Option<Command> {
    (30.0..=95.0).contains(&v).then_some(Command::SetWearLimit(v))
}

/// Plain typed phrases. Returns None for anything that is not clearly an alert control request,
/// so a question such as "should I stop for tyres?" still goes to the engineer as a question.
pub fn parse(input: &str) -> Option<Command> {
    let t = input.to_lowercase();
    let t = t.trim();
    if has_any(t, &["reset alerts", "reset the alerts", "alerts back to normal", "normal alerts"]) {
        return Some(Command::ResetAll);
    }
    if has_any(t, &["mute everything", "mute all", "stop all alerts", "no more alerts", "silence all", "radio silence"]) {
        return Some(Command::MuteAll);
    }
    if has_any(t, &["fuel"]) && has_any(t, &["wrong", "bug", "glitch", "incorrect", "ignore the fuel", "ignore fuel", "not right", "broken"]) {
        return Some(Command::IgnoreFuelLabel(true));
    }
    if has_any(t, &["trust the fuel", "use the game fuel", "fuel reading is fine", "fuel is fine now"]) {
        return Some(Command::IgnoreFuelLabel(false));
    }
    if t.contains("pit") && has_any(t, &["loss", "lose", "stop time"]) {
        if let Some(c) = number_in(t).and_then(checked_pit_loss) {
            return Some(c);
        }
    }
    if has_any(t, &["tyre limit", "tire limit", "wear limit", "tyre wear limit"]) {
        if let Some(c) = number_in(t).and_then(checked_wear) {
            return Some(c);
        }
    }
    let about = has_any(t, &["alert", "call", "warn", "telling", "tell me", "radio", "message", "remind", "update", "notif"]);
    let topic = topic_in(t)?;
    if has_any(t, &["unmute", "turn back on", "turn on", "resume", "start again", "back on", "enable"]) && (about || t.contains("unmute")) {
        return Some(Command::Unmute(topic));
    }
    if has_any(t, &["alert me more", "more alerts", "more calls", "warn me earlier", "warn me more", "tell me more", "more often", "more updates", "increase"]) && about {
        return Some(Command::More(topic));
    }
    if has_any(t, &["normal rate", "back to normal", "less often", "fewer"]) && about {
        return Some(Command::Normal(topic));
    }
    if (has_any(t, &["stop", "ignore", "disable", "turn off", "no more", "don't", "do not", "quit", "silence"]) && about) || t.starts_with("mute ") {
        return Some(Command::Mute(topic));
    }
    None
}

/// Strict directive grammar used for AI replies: `mute fuel`, `unmute fuel`, `more tyres`,
/// `normal tyres`, `reset`, `mute all`, `ignore fuel label`, `trust fuel label`, `pit loss 24`,
/// `wear limit 65`. Numbers are range checked.
pub fn parse_directive(d: &str) -> Option<Command> {
    let d = d.to_lowercase();
    let d = d.trim();
    match d {
        "reset" => return Some(Command::ResetAll),
        "mute all" => return Some(Command::MuteAll),
        "ignore fuel label" => return Some(Command::IgnoreFuelLabel(true)),
        "trust fuel label" => return Some(Command::IgnoreFuelLabel(false)),
        _ => {}
    }
    if let Some(v) = d.strip_prefix("pit loss ") {
        return v.trim().parse().ok().and_then(checked_pit_loss);
    }
    if let Some(v) = d.strip_prefix("wear limit ") {
        return v.trim().parse().ok().and_then(checked_wear);
    }
    let (verb, rest) = d.split_once(' ')?;
    let r = rest.trim();
    let topic = TOPICS.iter().find(|x| x.2 == r || x.1.iter().any(|k| r == *k || r.trim_end_matches('s') == *k))?.0;
    match verb {
        "mute" => Some(Command::Mute(topic)),
        "unmute" => Some(Command::Unmute(topic)),
        "more" => Some(Command::More(topic)),
        "normal" => Some(Command::Normal(topic)),
        _ => None,
    }
}

/// Splits `[[...]]` directives out of an AI reply. Returns the visible text and the commands.
pub fn extract_directives(reply: &str) -> (String, Vec<Command>) {
    let mut text = String::new();
    let mut cmds = Vec::new();
    let mut rest = reply;
    while let Some(a) = rest.find("[[") {
        text.push_str(&rest[..a]);
        match rest[a + 2..].find("]]") {
            Some(b) => {
                if let Some(c) = parse_directive(&rest[a + 2..a + 2 + b]) {
                    cmds.push(c);
                }
                rest = &rest[a + 2 + b + 2..];
            }
            None => {
                rest = "";
            }
        }
    }
    text.push_str(rest);
    (text.trim().to_string(), cmds)
}

impl Controls {
    pub fn is_muted(&self, t: Topic) -> bool {
        self.mute_all || self.muted.contains(&t)
    }

    pub fn is_boosted(&self, t: Topic) -> bool {
        self.boosted.contains(&t)
    }

    /// Applies a command and returns the confirmation to show and speak.
    pub fn apply(&mut self, c: Command) -> String {
        match c {
            Command::Mute(t) => {
                self.muted.insert(t);
                self.boosted.remove(&t);
                format!("Copy. No more {} calls until you say otherwise.", topic_name(t))
            }
            Command::Unmute(t) => {
                self.muted.remove(&t);
                self.mute_all = false;
                format!("Copy. {} calls are back on.", cap(topic_name(t)))
            }
            Command::More(t) => {
                self.muted.remove(&t);
                self.boosted.insert(t);
                format!("Copy. I will call {} more often.", topic_name(t))
            }
            Command::Normal(t) => {
                self.boosted.remove(&t);
                format!("Copy. {} calls are at the normal rate.", cap(topic_name(t)))
            }
            Command::MuteAll => {
                self.mute_all = true;
                "Copy. Radio silence except for urgent calls. Say reset alerts to bring everything back.".to_string()
            }
            Command::ResetAll => {
                *self = Controls::default();
                "Copy. All alert changes cleared.".to_string()
            }
            Command::IgnoreFuelLabel(on) => {
                self.ignore_fuel_label = on;
                if on { "Copy. I will ignore the game's fuel reading and work it out from the tank level.".to_string() } else { "Copy. Using the game's fuel reading again.".to_string() }
            }
            Command::SetPitLoss(v) => {
                self.pit_loss_s = Some(v);
                format!("Copy. Pit stop time loss set to {v:.0} seconds for this session.")
            }
            Command::SetWearLimit(v) => {
                self.wear_limit = Some(v);
                format!("Copy. Tyre wear limit set to {v:.0} percent for this session.")
            }
        }
    }
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_phrases() {
        assert_eq!(parse("stop alerting me on fuel"), Some(Command::Mute(Topic::Fuel)));
        assert_eq!(parse("Stop telling me about fuel"), Some(Command::Mute(Topic::Fuel)));
        assert_eq!(parse("mute drs"), Some(Command::Mute(Topic::Drs)));
        assert_eq!(parse("alert me more about tyres"), Some(Command::More(Topic::Tyres)));
        assert_eq!(parse("warn me earlier about wing damage"), Some(Command::More(Topic::Wing)));
        assert_eq!(parse("turn fuel alerts back on"), Some(Command::Unmute(Topic::Fuel)));
        assert_eq!(parse("the fuel reading is wrong, ignore it"), Some(Command::IgnoreFuelLabel(true)));
        assert_eq!(parse("set the pit loss to 24 seconds"), Some(Command::SetPitLoss(24.0)));
        assert_eq!(parse("set tyre limit to 65"), Some(Command::SetWearLimit(65.0)));
        assert_eq!(parse("reset alerts"), Some(Command::ResetAll));
        assert_eq!(parse("mute everything"), Some(Command::MuteAll));
        assert_eq!(parse("stop brake bias alerts"), Some(Command::Mute(Topic::Bias)));
    }

    #[test]
    fn questions_and_chatter_are_not_commands() {
        for q in ["should I stop for tyres?", "how are my tyres", "what is the gap to the car ahead", "I want to pit this lap", "give me a debrief", "set pit loss to 500"] {
            assert_eq!(parse(q), None, "{q}");
        }
    }

    #[test]
    fn directives_are_strict_and_range_checked() {
        assert_eq!(parse_directive("mute fuel"), Some(Command::Mute(Topic::Fuel)));
        assert_eq!(parse_directive(" MORE tyres "), Some(Command::More(Topic::Tyres)));
        assert_eq!(parse_directive("pit loss 24"), Some(Command::SetPitLoss(24.0)));
        assert_eq!(parse_directive("pit loss 900"), None);
        assert_eq!(parse_directive("set api key abc"), None);
        assert_eq!(parse_directive("mute banana"), None);
        let (text, cmds) = extract_directives("Understood, fuel calls off. [[mute fuel]] Anything else?[[delete everything]]");
        assert_eq!(text, "Understood, fuel calls off.  Anything else?");
        assert_eq!(cmds, vec![Command::Mute(Topic::Fuel)]);
        assert_eq!(extract_directives("broken [[mute fuel").0, "broken");
    }

    #[test]
    fn apply_tracks_state_and_reset_clears_it() {
        let mut c = Controls::default();
        assert!(c.apply(Command::Mute(Topic::Fuel)).contains("No more fuel calls"));
        assert!(c.is_muted(Topic::Fuel) && !c.is_muted(Topic::Tyres));
        c.apply(Command::More(Topic::Fuel));
        assert!(!c.is_muted(Topic::Fuel) && c.is_boosted(Topic::Fuel));
        c.apply(Command::MuteAll);
        assert!(c.is_muted(Topic::Pit));
        c.apply(Command::IgnoreFuelLabel(true));
        c.apply(Command::SetPitLoss(25.0));
        c.apply(Command::ResetAll);
        assert!(!c.is_muted(Topic::Pit) && !c.ignore_fuel_label && c.pit_loss_s.is_none() && !c.is_boosted(Topic::Fuel));
    }
}
