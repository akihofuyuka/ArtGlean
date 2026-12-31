pub mod bilibili;
pub mod x;

use std::time::Duration;

use async_trait::async_trait;
use rand::Rng;

/// Injectable async sleep abstraction so throttling loops can be tested deterministically.
#[async_trait]
pub trait Sleeper: Send + Sync {
    async fn sleep(&self, duration: Duration);
}

#[derive(Debug, Default)]
pub struct TokioSleeper;

#[async_trait]
impl Sleeper for TokioSleeper {
    async fn sleep(&self, duration: Duration) {
        if !duration.is_zero() {
            tokio::time::sleep(duration).await;
        }
    }
}

/// Samples a randomized duration in `[min_ms, max_ms]` inclusive.
pub fn random_jitter_duration(min_ms: u64, max_ms: u64) -> Duration {
    if max_ms <= min_ms {
        return Duration::from_millis(min_ms);
    }
    let mut rng = rand::thread_rng();
    Duration::from_millis(rng.gen_range(min_ms..=max_ms))
}
