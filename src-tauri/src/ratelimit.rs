//! Politeness pacing. This is the single most effective protection for the
//! user's account: enforcement on these sites keys on behaviour — request
//! rate, session fingerprint, volume — far more than on any tool signature.

use std::time::Duration;

const MIN_GAP_MS: u64 = 2_500;
const JITTER_MS: u64 = 2_000;

/// Wait between page loads, with jitter so the interval is not a metronome.
///
/// Derives jitter from the clock rather than pulling in a RNG crate: the
/// values only need to be irregular, not unpredictable.
pub async fn between_pages() {
    tokio::time::sleep(Duration::from_millis(MIN_GAP_MS + jitter())).await;
}

fn jitter() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    nanos % JITTER_MS
}

#[cfg(test)]
mod tests {
    use super::{jitter, JITTER_MS};

    #[test]
    fn jitter_stays_in_range() {
        for _ in 0..200 {
            assert!(jitter() < JITTER_MS);
        }
    }
}
