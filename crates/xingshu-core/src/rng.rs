/// Deterministic seeded PRNG (SplitMix64) for authoritative world draws.
///
/// Separate streams can be derived by event/key so observation, preview, or
/// unrelated mechanics never consume official random opportunities (E24).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeterministicRng {
    state: u64,
}

impl DeterministicRng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn state(&self) -> u64 {
        self.state
    }

    /// Advance the authoritative stream and return a deterministic u64.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }

    /// Stateless derived draw bound to a business event/key.
    /// Does not mutate `self.state`, guaranteeing isolation from other draws (E24).
    pub fn peek_derived(&self, domain_tag: u64, key: u64) -> u64 {
        let mut z = self
            .state
            .wrapping_add(domain_tag.wrapping_mul(0x9e3779b97f4a7c15))
            ^ key.wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
}
