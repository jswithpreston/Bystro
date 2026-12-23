// Token-bucket bandwidth limiter shared by every worker of every download.
//
// `acquire(n)` is called before a chunk is written. With a limit of 0 it returns at once.
// The rate can be changed while downloads run (`set_rate`); waiting callers re-check the
// bucket in short slices, so a new limit applies within ~50 ms.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How much unused allowance may be banked: 100 ms worth of the configured rate.
const BURST_DIVISOR: u64 = 10;
const MAX_SLICE: Duration = Duration::from_millis(50);

#[derive(Debug)]
struct Bucket {
    /// Bytes per second; 0 = unlimited.
    rate: u64,
    /// Available bytes. May go negative when a chunk larger than the burst was granted.
    tokens: f64,
    last: Instant,
}

impl Bucket {
    fn burst(&self) -> f64 {
        (self.rate / BURST_DIVISOR).max(1) as f64
    }

    fn refill(&mut self) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last).as_secs_f64();
        self.last = now;
        self.tokens = (self.tokens + elapsed * self.rate as f64).min(self.burst());
    }
}

#[derive(Clone, Debug)]
pub struct RateLimiter {
    inner: Arc<Mutex<Bucket>>,
}

impl RateLimiter {
    pub fn new(bytes_per_sec: u64) -> Self {
        let mut bucket = Bucket {
            rate: bytes_per_sec,
            tokens: 0.0,
            last: Instant::now(),
        };
        bucket.tokens = bucket.burst();
        Self {
            inner: Arc::new(Mutex::new(bucket)),
        }
    }

    pub fn unlimited() -> Self {
        Self::new(0)
    }

    fn bucket(&self) -> std::sync::MutexGuard<'_, Bucket> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Change the limit (bytes per second, 0 = unlimited). Applies to all clones.
    pub fn set_rate(&self, bytes_per_sec: u64) {
        let mut b = self.bucket();
        b.refill();
        b.rate = bytes_per_sec;
        b.tokens = b.tokens.min(b.burst());
    }

    pub fn rate(&self) -> u64 {
        self.bucket().rate
    }

    /// Wait until `n` bytes may be transferred. Chunks larger than the burst are granted
    /// once the bucket is full and leave a debt that later callers must wait out, so the
    /// long-run rate holds for any chunk size.
    pub async fn acquire(&self, n: usize) {
        loop {
            let wait = {
                let mut b = self.bucket();
                if b.rate == 0 {
                    return;
                }
                b.refill();
                let need = (n as f64).min(b.burst());
                if b.tokens >= need {
                    b.tokens -= n as f64;
                    return;
                }
                Duration::from_secs_f64((need - b.tokens) / b.rate as f64)
            };
            tokio::time::sleep(wait.min(MAX_SLICE).max(Duration::from_millis(1))).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn transfer(limiter: &RateLimiter, total: usize, chunk: usize) -> Duration {
        let start = Instant::now();
        let mut sent = 0;
        while sent < total {
            let n = chunk.min(total - sent);
            limiter.acquire(n).await;
            sent += n;
        }
        start.elapsed()
    }

    #[tokio::test]
    async fn rate_is_respected_within_tolerance() {
        // 200 kB/s, burst 20 kB: 100 kB must take about (100-20)/200 = 0.4 s.
        let l = RateLimiter::new(200_000);
        let took = transfer(&l, 100_000, 10_000).await.as_secs_f64();
        assert!(took >= 0.35, "too fast: {took}s");
        assert!(took <= 0.8, "too slow: {took}s");
    }

    #[tokio::test]
    async fn rate_holds_for_chunks_larger_than_the_burst() {
        // 100 kB/s, burst 10 kB, 50 kB chunks: each grant leaves a 40 kB debt that the next
        // caller waits out (0.5 s), and the last chunk's debt is never waited: about 1.5 s.
        let l = RateLimiter::new(100_000);
        let took = transfer(&l, 200_000, 50_000).await.as_secs_f64();
        assert!(took >= 1.3, "too fast: {took}s");
        assert!(took <= 2.2, "too slow: {took}s");
    }

    #[tokio::test]
    async fn shared_limit_applies_across_concurrent_workers() {
        let l = RateLimiter::new(200_000);
        let start = Instant::now();
        let mut set = tokio::task::JoinSet::new();
        for _ in 0..4 {
            let l = l.clone();
            set.spawn(async move { transfer(&l, 50_000, 5_000).await });
        }
        while set.join_next().await.is_some() {}
        let took = start.elapsed().as_secs_f64();
        // 200 kB total at 200 kB/s, minus the 20 kB burst: about 0.9 s, not 0.25 s.
        assert!(took >= 0.75, "workers were not sharing the limit: {took}s");
        assert!(took <= 1.6, "too slow: {took}s");
    }

    #[tokio::test]
    async fn zero_means_unlimited() {
        let l = RateLimiter::unlimited();
        let took = transfer(&l, 1_000_000_000, 16 * 1024).await;
        assert!(took < Duration::from_millis(500), "took {took:?}");
        assert_eq!(l.rate(), 0);
    }

    #[tokio::test]
    async fn runtime_change_applies_to_waiting_and_new_callers() {
        let l = RateLimiter::new(10_000); // 10 kB/s: 100 kB would take ~10 s
        let l2 = l.clone();
        let waiter = tokio::spawn(async move { transfer(&l2, 100_000, 10_000).await });
        tokio::time::sleep(Duration::from_millis(200)).await;
        l.set_rate(0);
        let took = tokio::time::timeout(Duration::from_secs(2), waiter)
            .await
            .expect("waiting caller must notice the new limit")
            .unwrap();
        assert!(took < Duration::from_secs(2));

        // and a new, tighter limit takes effect too
        l.set_rate(100_000);
        assert_eq!(l.rate(), 100_000);
        let took = transfer(&l, 60_000, 10_000).await.as_secs_f64();
        assert!(took >= 0.4, "new limit ignored: {took}s");
    }
}
