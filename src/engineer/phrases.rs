//! Short radio phrases in the style of a real pit wall. No emojis.

use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

const ACK: [&str; 4] = ["Copy", "Copy that", "Understood", "Roger"];
const CHECKING: [&str; 4] = ["We're checking", "We're having a look", "Checking that for you", "Stand by, we're looking at it"];

fn next(list: &[&str]) -> String {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed) as usize;
    list[n % list.len()].to_string()
}

pub fn ack() -> String {
    next(&ACK)
}

pub fn checking() -> String {
    next(&CHECKING)
}

pub fn box_call(lap: Option<u8>) -> String {
    match lap {
        Some(l) => format!("Box, box. Box this lap, lap {l}."),
        None => "Box, box, box.".to_string(),
    }
}
