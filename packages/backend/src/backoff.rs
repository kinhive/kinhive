//! Jitter for the delays that grow on failure.
//!
//! A delay that grows on failure is a per-node schedule, and peers share it:
//! every joiner of a Space re-dials after an owner restart on the same 5 s → 60 s
//! ladder, every node that failed against one provider unparks it in the same
//! instant, and every Space watched on one device scans in the same phase. The
//! base delay stays a deterministic function of the attempt count — that is what
//! makes the schedule readable and testable — and only the scheduled wait is
//! drawn, so peers that failed together drift apart instead of retrying in
//! lockstep.
//!
//! [`JITTER_RATIO`] matches the web poller's `jitterRatio`
//! (`packages/web/src/client/utils/polling.mts`), so the product keeps one
//! convention rather than a per-language one.
//!
//! Spec: specs/watcher-behavior.md § "OS-Native Watching with Polling Fallback"
//! (WATCH-012), specs/sync-reconciliation.md § "Watcher Restoration on Startup"
//! (SYNC-019)

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Fraction of a base delay added or subtracted by one jitter draw.
///
/// The repo rule (`.github/copilot-instructions.md` § Conventions) asks for
/// ±10–25 %; 10 % is the web poller's ratio, and it is enough to separate the
/// retry ticks of peers that fail together without stretching a schedule the
/// caller already bounded.
pub const JITTER_RATIO: f64 = 0.1;

/// Per-task source of jitter draws.
///
/// One generator per background task, seeded once: a task that draws from its
/// own stream stays independent of every other task, while the base schedule
/// each draw is applied to stays deterministic.
#[derive(Debug, Clone)]
pub struct Jitter {
    state: u64,
}

impl Jitter {
    /// Generator with a fixed seed, for tests and reproducible runs.
    pub fn from_seed(seed: u64) -> Self {
        Self { state: seed.max(1) }
    }

    /// Generator for one background task, seeded from the clock, the process id
    /// and `salt` (the task's own key).
    pub fn for_task(salt: u64) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos() as u64)
            .unwrap_or(0);
        let pid = u64::from(std::process::id());
        Self::from_seed(mix(nanos ^ pid.rotate_left(32) ^ salt))
    }

    /// Uniform draw in `[0, 1)`.
    pub fn sample(&mut self) -> f64 {
        // xorshift64*, then the top 53 bits as a float, which is the widest
        // mantissa that is exactly representable.
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        let scrambled = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
        ((scrambled >> 11) as f64) / ((1u64 << 53) as f64)
    }
}

/// Stable seed for a task key, so two tasks watching different Spaces do not
/// start from the same stream.
pub fn seed_from_key(key: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in key.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    mix(hash)
}

/// `base` with a symmetric draw of `±ratio`, never below `floor`.
///
/// `ratio` is clamped to `0.0..=1.0`, so one helper covers "no jitter" and the
/// production ratio without a second code path. The caller caps the base, not
/// the result: the jittered ceiling is therefore `base · (1 + ratio)`.
pub fn jittered(base: Duration, floor: Duration, ratio: f64, sample: f64) -> Duration {
    let ratio = ratio.clamp(0.0, 1.0);
    let factor = 1.0 + (2.0 * sample.clamp(0.0, 1.0) - 1.0) * ratio;
    let scaled = Duration::from_secs_f64(base.as_secs_f64() * factor.max(0.0));
    scaled.max(floor)
}

/// `base` with a draw of `+ratio`, never shorter than `base`.
///
/// A deadline that is only ever extended keeps the minimum it promises: a park
/// cooldown drawn downwards would hand a peer back to the caller before the
/// cooldown the base schedule names.
pub fn jittered_up(base: Duration, ratio: f64, sample: f64) -> Duration {
    let ratio = ratio.clamp(0.0, 1.0);
    Duration::from_secs_f64(base.as_secs_f64() * (1.0 + ratio * sample.clamp(0.0, 1.0)))
}

/// SplitMix64 finalizer: spreads a seed whose low bits are structured (a
/// nanosecond clock, a pointer-derived salt) across the whole word.
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(value: u64) -> Duration {
        Duration::from_secs(value)
    }

    #[test]
    fn a_jittered_delay_stays_inside_the_ratio_band() {
        let base = seconds(100);
        let floor = seconds(1);
        let ceiling = base.mul_f64(1.0 + JITTER_RATIO);

        let lowest = jittered(base, floor, JITTER_RATIO, 0.0);
        let middle = jittered(base, floor, JITTER_RATIO, 0.5);
        let highest = jittered(base, floor, JITTER_RATIO, 1.0);

        assert_eq!(lowest, seconds(90), "sample 0 draws the band's floor");
        assert_eq!(middle, base, "sample 0.5 leaves the base untouched");
        assert!(
            highest >= ceiling && highest <= ceiling + Duration::from_nanos(1),
            "sample 1 draws the band's ceiling, got {highest:?} against {ceiling:?}"
        );
    }

    #[test]
    fn a_jittered_delay_never_goes_below_its_floor() {
        let base = seconds(10);
        assert_eq!(
            jittered(base, base, JITTER_RATIO, 0.0),
            base,
            "the downward draw is floored at the minimum interval"
        );

        let floored = jittered(seconds(120), seconds(10), JITTER_RATIO, 0.0);
        assert_eq!(
            floored,
            seconds(108),
            "a base above the floor is not clamped to it"
        );
    }

    #[test]
    fn the_cap_applies_to_the_base_so_the_ceiling_is_cap_times_the_ratio() {
        let cap = seconds(120);
        let ceiling = jittered(cap, seconds(10), JITTER_RATIO, 1.0);
        assert!(
            ceiling > cap && ceiling <= cap.mul_f64(1.0 + JITTER_RATIO) + Duration::from_nanos(1),
            "a capped base still draws upwards, got {ceiling:?}"
        );
    }

    #[test]
    fn a_zero_ratio_leaves_every_draw_deterministic() {
        for sample in [0.0, 0.25, 0.5, 1.0] {
            assert_eq!(jittered(seconds(30), seconds(5), 0.0, sample), seconds(30));
            assert_eq!(jittered_up(seconds(30), 0.0, sample), seconds(30));
        }
    }

    #[test]
    fn a_one_sided_draw_never_shortens_the_base() {
        let base = seconds(30);
        assert_eq!(jittered_up(base, JITTER_RATIO, 0.0), base);
        let longest = jittered_up(base, JITTER_RATIO, 1.0);
        assert!(
            longest >= seconds(33) && longest <= seconds(33) + Duration::from_nanos(1),
            "the upward draw reaches the base plus the ratio, got {longest:?}"
        );
    }

    #[test]
    fn the_stream_stays_inside_the_unit_interval_and_moves() {
        let mut jitter = Jitter::from_seed(7);
        let draws: Vec<f64> = (0..64).map(|_| jitter.sample()).collect();
        assert!(draws.iter().all(|draw| (0.0..1.0).contains(draw)));
        assert!(
            draws.windows(2).any(|pair| pair[0] != pair[1]),
            "consecutive draws must not repeat"
        );
    }

    #[test]
    fn tasks_with_different_keys_do_not_share_a_stream() {
        let mut first = Jitter::from_seed(seed_from_key("space-a"));
        let mut second = Jitter::from_seed(seed_from_key("space-b"));
        assert_ne!(first.sample(), second.sample());
    }
}
