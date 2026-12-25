//! Deterministic test support.
//!
//! Property tests in Mogambo draw random inputs from [`Rng`], a small
//! generator whose sequence is fixed by its seed and identical on every
//! platform, so a failure seen anywhere can be reproduced everywhere.
//! Used only as a development dependency.

use mogambo_math::{Point3, Vec3};

/// A SplitMix64 pseudo-random generator.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// Creates a generator. The same seed always gives the same sequence.
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A uniformly distributed number in `[lo, hi)`.
    pub fn uniform(&mut self, lo: f64, hi: f64) -> f64 {
        // 53 random bits give every representable value in [0, 1) a step.
        let unit = (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64);
        lo + (hi - lo) * unit
    }

    /// A uniformly distributed index in `0..n`. `n` must be positive.
    pub fn index(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }

    /// A random unit vector, uniformly distributed over directions.
    pub fn unit_vector(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(
                self.uniform(-1.0, 1.0),
                self.uniform(-1.0, 1.0),
                self.uniform(-1.0, 1.0),
            );
            let n = v.norm_squared();
            if n > 1e-4 && n <= 1.0 {
                return v.normalized().expect("non-zero");
            }
        }
    }

    /// A random point in the cube `[-half, half]^3`.
    pub fn point_in_cube(&mut self, half: f64) -> Point3 {
        Point3::new(
            self.uniform(-half, half),
            self.uniform(-half, half),
            self.uniform(-half, half),
        )
    }
}

/// Runs `work` on a thread of its own and gives back what it gives, or
/// fails the test if it has given nothing after `seconds`.
///
/// A modeller must come back, with an answer or a refusal, whatever it
/// is given: an operation that never returns is a fault as one that
/// panics is, and without this a test that met one would only sit there.
/// `what` says what was being done, for the failure to say.
///
/// # Panics
///
/// If `work` gives nothing in time, or panics itself.
pub fn in_time<T: Send + 'static>(
    what: &str,
    seconds: u64,
    work: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // The receiver is gone only once the test has already failed.
        let _ = send.send(work());
    });
    match receive.recv_timeout(std::time::Duration::from_secs(seconds)) {
        Ok(result) => result,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            panic!("nothing came back within {seconds} s: {what}")
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => panic!("it panicked: {what}"),
    }
}

/// Holds a fuzz to refusing no more than it is known to.
///
/// A fuzz that asks for answers that are right, or refused with a
/// reason, is passed by a program that refuses everything. Faults put
/// into the booleans on purpose showed it: each turned right answers
/// into refusals, four times as many in one case, and the fuzz of
/// generated bodies passed every one. So each fuzz gives its count of
/// refusals at the sizes it is run at, here and in continuous
/// integration, and may not exceed it. Fewer is an improvement, and the
/// figure is then brought down to it; at any other size nothing is held.
///
/// # Panics
///
/// If `refused` is more than the figure in `known` for `cases`.
pub fn refused_no_more(what: &str, cases: usize, refused: usize, known: &[(usize, usize)]) {
    if let Some(&(_, most)) = known.iter().find(|&&(size, _)| size == cases) {
        assert!(
            refused <= most,
            "{what}: {refused} refused at {cases} cases, where {most} were: answers that were given are now refused"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sequence is part of the contract: tests that record a failing
    /// seed rely on it.
    #[test]
    fn sequence_is_fixed() {
        let mut rng = Rng::new(0);
        assert_eq!(rng.next_u64(), 0xE220_A839_7B1D_CDAF);
        assert_eq!(rng.next_u64(), 0x6E78_9E6A_A1B9_65F4);
    }

    #[test]
    fn values_stay_in_range() {
        let mut rng = Rng::new(7);
        for _ in 0..10_000 {
            let x = rng.uniform(-2.0, 3.0);
            assert!((-2.0..3.0).contains(&x));
            assert!(rng.index(5) < 5);
            assert!((rng.unit_vector().norm() - 1.0).abs() < 1e-15);
        }
    }
}
