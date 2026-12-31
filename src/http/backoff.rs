//! Backoff between retries. Exponential delay with jitter, capped, and
//! never shorter than a server supplied Retry-After delay. The policy is
//! pure arithmetic: the caller supplies a random unit value, so tests are
//! deterministic and no randomness crate is needed.

use super::error::HttpError;
use std::time::Duration;

/// Retry policy shared by the client. Attempts count the first try, so
/// max_attempts = 4 means one try plus up to three retries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackoffPolicy {
    pub max_attempts: u32,
    pub base_delay: Duration,
    pub max_delay: Duration,
}

impl BackoffPolicy {
    pub fn try_new(
        max_attempts: u32,
        base_delay: Duration,
        max_delay: Duration,
    ) -> Result<Self, HttpError> {
        if max_attempts == 0 {
            return Err(HttpError::InvalidRequest(
                "max_attempts must be at least 1".to_string(),
            ));
        }
        if base_delay > max_delay {
            return Err(HttpError::InvalidRequest(
                "base_delay must not exceed max_delay".to_string(),
            ));
        }
        Ok(BackoffPolicy {
            max_attempts,
            base_delay,
            max_delay,
        })
    }

    /// True when another attempt is allowed after `failed_attempt` tries.
    pub fn allows_retry(&self, failed_attempt: u32) -> bool {
        failed_attempt < self.max_attempts
    }

    /// Delay after failed attempt number `failed_attempt` (1 is the first
    /// try). `random_unit` must be in [0, 1); values outside are clamped.
    /// Jitter scales the exponential delay by 0.5 to 1.5. A server
    /// Retry-After delay always wins when it is longer.
    pub fn delay_for(
        &self,
        failed_attempt: u32,
        retry_after: Option<Duration>,
        random_unit: f64,
    ) -> Duration {
        let shift = failed_attempt.saturating_sub(1).min(30);
        let factor = 2u32.checked_pow(shift).unwrap_or(u32::MAX);
        let exponential = self
            .base_delay
            .checked_mul(factor)
            .unwrap_or(self.max_delay)
            .min(self.max_delay);
        let clamped = if random_unit.is_nan() {
            0.0
        } else {
            random_unit.clamp(0.0, 1.0)
        };
        let jittered = exponential.mul_f64(0.5 + clamped);
        match retry_after {
            Some(server_delay) => server_delay.max(jittered),
            None => jittered,
        }
    }
}

impl Default for BackoffPolicy {
    /// Conservative defaults for a rate-limited API: 4 attempts, 1 second
    /// base delay, doubling to a 60 second cap, plus jitter.
    fn default() -> Self {
        BackoffPolicy {
            max_attempts: 4,
            base_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(60),
        }
    }
}

/// Small xorshift generator for jitter. Not cryptographic. Exists so the
/// client needs no randomness dependency for one small helper.
#[derive(Debug, Clone)]
pub struct JitterRng(u64);

impl JitterRng {
    pub fn new(seed: u64) -> Self {
        // Zero is a fixed point for xorshift; map it to a nonzero constant.
        JitterRng(if seed == 0 {
            0x9e37_79b9_7f4a_7c15
        } else {
            seed
        })
    }

    /// Next value in [0, 1).
    pub fn next_unit(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        let value = x.wrapping_mul(0x2545_f491_4f6c_dd1d);
        (value >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::{BackoffPolicy, JitterRng};
    use std::time::Duration;

    #[test]
    fn delays_double_until_the_cap() {
        let policy = BackoffPolicy::default();
        // random_unit 0.5 gives jitter factor 1.0.
        assert_eq!(policy.delay_for(1, None, 0.5), Duration::from_secs(1));
        assert_eq!(policy.delay_for(2, None, 0.5), Duration::from_secs(2));
        assert_eq!(policy.delay_for(3, None, 0.5), Duration::from_secs(4));
        assert_eq!(policy.delay_for(10, None, 0.5), Duration::from_secs(60));
    }

    #[test]
    fn jitter_scales_and_server_delay_wins() {
        let policy = BackoffPolicy::default();
        assert_eq!(policy.delay_for(1, None, 0.0), Duration::from_millis(500));
        assert_eq!(
            policy.delay_for(1, Some(Duration::from_secs(30)), 0.5),
            Duration::from_secs(30)
        );
        assert_eq!(
            policy.delay_for(1, Some(Duration::from_millis(1)), 0.5),
            Duration::from_secs(1)
        );
    }

    #[test]
    fn attempts_are_counted_base_included() {
        let policy = BackoffPolicy::default();
        assert!(policy.allows_retry(1));
        assert!(policy.allows_retry(3));
        assert!(!policy.allows_retry(4));
        assert!(BackoffPolicy::try_new(0, Duration::ZERO, Duration::ZERO).is_err());
        assert!(BackoffPolicy::try_new(2, Duration::from_secs(5), Duration::from_secs(1)).is_err());
    }

    #[test]
    fn rng_units_are_in_range_and_vary() {
        let mut rng = JitterRng::new(1);
        let first = rng.next_unit();
        let second = rng.next_unit();
        assert!((0.0..1.0).contains(&first));
        assert!((0.0..1.0).contains(&second));
        assert!(first != second);
        let mut zero_seeded = JitterRng::new(0);
        assert!((0.0..1.0).contains(&zero_seeded.next_unit()));
    }
}
