//! Notices: a line or two the game shows over the picture for a few seconds (an achievement
//! earned), drawn by the overlay with the game's own lettering whether or not the frame-rate
//! counter is on. Any thread can ask for one; the renderer takes them as it draws.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a notice stays, the last part of it fading.
pub const SHOWN: Duration = Duration::from_secs(6);
const FADE: Duration = Duration::from_millis(600);
/// Most notices on screen at once; more wait their turn.
pub const MOST: usize = 3;

static WAITING: Mutex<Vec<Notice>> = Mutex::new(Vec::new());

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    /// In the game's star yellow: "Achievement unlocked".
    pub heading: String,
    pub body: String,
}

/// Asks for `heading` and `body` to be shown over the game.
pub fn show(heading: impl Into<String>, body: impl Into<String>) {
    WAITING.lock().unwrap().push(Notice { heading: heading.into(), body: body.into() });
}

/// The notices on screen, oldest first, and those waiting for room.
#[derive(Default)]
pub struct Shown {
    now: Vec<(Notice, Instant)>,
}

impl Shown {
    /// Takes what was asked for since, drops what has had its time, and returns what to draw:
    /// each notice with how opaque it is, 0 to 1.
    pub fn update(&mut self, now: Instant) -> Vec<(&Notice, f32)> {
        self.now.retain(|(_, since)| now.duration_since(*since) < SHOWN);
        let mut waiting = WAITING.lock().unwrap();
        let room = MOST.saturating_sub(self.now.len()).min(waiting.len());
        self.now.extend(waiting.drain(..room).map(|notice| (notice, now)));
        self.now.iter().map(|(notice, since)| (notice, opacity(now.duration_since(*since)))).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.now.is_empty() && WAITING.lock().unwrap().is_empty()
    }
}

fn opacity(age: Duration) -> f32 {
    let left = SHOWN.saturating_sub(age);
    (left.as_secs_f32() / FADE.as_secs_f32()).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fades_at_the_end_only() {
        assert_eq!(opacity(Duration::ZERO), 1.0);
        assert_eq!(opacity(SHOWN - FADE), 1.0);
        assert!((opacity(SHOWN - FADE / 2) - 0.5).abs() < 1e-3);
        assert_eq!(opacity(SHOWN), 0.0);
    }

    #[test]
    fn at_most_three_then_the_rest_in_turn() {
        // The queue is the program's own: this test is the only one that uses it.
        let start = Instant::now();
        let mut shown = Shown::default();
        for n in 0..5 {
            show("Achievement unlocked", format!("{n}"));
        }
        let bodies = |list: Vec<(&Notice, f32)>| list.into_iter().map(|(n, _)| n.body.clone()).collect::<Vec<_>>();
        assert_eq!(bodies(shown.update(start)), ["0", "1", "2"]);
        assert_eq!(bodies(shown.update(start + SHOWN)), ["3", "4"]);
        assert!(!shown.is_empty());
        assert!(bodies(shown.update(start + SHOWN * 2)).is_empty());
        assert!(shown.is_empty());
    }
}
