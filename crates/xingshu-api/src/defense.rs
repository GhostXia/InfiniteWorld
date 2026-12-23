//! Cryptographic boundary defense & key-based RBAC guard for `xingshu-api`.
//!
//! Covers:
//! - Public-key -> `(UserRole, ActorId)` identity binding and revocation.
//! - One-time nonce replay protection (`ReplayDetected`).
//! - Canonical request envelope hashing (world, branch, key, nonce, payload_hash).
//! - Optional Hashcash-style Proof-of-Work (`leading_zero_bits`) anti-flood check.
//! - Deterministic per-key tick-window rate limiting (R90).
//!
//! ponytail: Uses our pure-Rust SHA-256 `CanonicalHasher` for keyed digest verification
//! so `xingshu-api` stays zero-dependency and offline-reproducible. Upgrade path: swap
//! `verify_signature` to Ed25519 (`ed25519-dalek`) when exposing real network sockets.

use std::collections::BTreeMap;

use xingshu_core::{ActorId, BranchId, CanonicalHasher, WorldId, WorldTick};

use crate::access::UserRole;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefenseError {
    UnknownKey,
    RevokedKey,
    InvalidSignature,
    ReplayDetected,
    InsufficientPow,
    RateLimited,
    RoleDenied,
}

/// Server-side public key record mapping a key identity to a role and actor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRecord {
    pub key_id: String,
    pub role: UserRole,
    pub actor_id: ActorId,
    /// Public verification material (keyed verifier secret for offline stub; Ed25519 pubkey in prod).
    pub verifier: String,
    pub revoked: bool,
}

/// Signed request envelope submitted to the defended boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedEnvelope {
    pub world_id: WorldId,
    pub branch_id: BranchId,
    pub key_id: String,
    pub nonce: u64,
    pub pow_nonce: u64,
    pub payload_hash: String,
    pub signature: String,
}

/// Compute canonical SHA-256 digest of a request envelope.
pub fn envelope_digest(
    world_id: &WorldId,
    branch_id: &BranchId,
    key_id: &str,
    nonce: u64,
    payload_hash: &str,
) -> String {
    let mut h = CanonicalHasher::new();
    h.update_str(&world_id.0);
    h.update_str(&branch_id.0);
    h.update_str(key_id);
    h.update_u64(nonce);
    h.update_str(payload_hash);
    h.finalize_hex()
}

/// Produce a deterministic signature tag over an envelope digest (paired with `verify_signature`).
pub fn sign_envelope_digest(verifier: &str, digest_hex: &str) -> String {
    let mut h = CanonicalHasher::new();
    h.update_str("xingshu-sig-v1");
    h.update_str(verifier);
    h.update_str(digest_hex);
    h.finalize_hex()
}

fn leading_zero_bits(bytes: &[u8; 32]) -> u32 {
    let mut zeros = 0u32;
    for &b in bytes {
        if b == 0 {
            zeros += 8;
        } else {
            zeros += b.leading_zeros();
            break;
        }
    }
    zeros
}

/// Verify Hashcash-style PoW: `SHA-256(digest_hex || ":" || pow_nonce)` must have at least
/// `required_bits` leading zero bits.
pub fn verify_pow(digest_hex: &str, pow_nonce: u64, required_bits: u32) -> bool {
    if required_bits == 0 {
        return true;
    }
    let mut h = CanonicalHasher::new();
    h.update_str(digest_hex);
    h.update_str(":");
    h.update_u64(pow_nonce);
    leading_zero_bits(&h.finalize_bytes()) >= required_bits
}

/// Find a valid `pow_nonce` satisfying `required_bits` (helper for clients & tests).
pub fn solve_pow(digest_hex: &str, required_bits: u32) -> u64 {
    let mut n = 0u64;
    while !verify_pow(digest_hex, n, required_bits) {
        n += 1;
    }
    n
}

/// Boundary defense guard combining key RBAC, nonce replay cache, PoW, and rate limits.
#[derive(Debug, Clone)]
pub struct DefenseGuard {
    pub required_pow_bits: u32,
    pub max_requests_per_tick: u32,
    keys: BTreeMap<String, KeyRecord>,
    /// Maps `(key_id, nonce) -> seen_tick` so expired entries can be pruned deterministically.
    seen_nonces: BTreeMap<(String, u64), u64>,
    window_counts: BTreeMap<(String, u64), u32>,
}

impl DefenseGuard {
    /// Create a defense guard. Passing `max_requests_per_tick == 0` cleanly blocks all
    /// requests (lockdown) rather than silently clamping to `1`.
    pub fn new(required_pow_bits: u32, max_requests_per_tick: u32) -> Self {
        Self {
            required_pow_bits,
            max_requests_per_tick,
            keys: BTreeMap::new(),
            seen_nonces: BTreeMap::new(),
            window_counts: BTreeMap::new(),
        }
    }

    /// Prune rate-limit windows and nonce records strictly older than `cutoff_tick` to
    /// prevent unbounded memory growth on long-running servers.
    /// Returns `(pruned_windows, pruned_nonces)`.
    pub fn prune_before(&mut self, cutoff_tick: WorldTick) -> (usize, usize) {
        let win_before = self.window_counts.len();
        self.window_counts
            .retain(|(_, tick), _| *tick >= cutoff_tick.0);
        let nonce_before = self.seen_nonces.len();
        self.seen_nonces.retain(|_, tick| *tick >= cutoff_tick.0);
        (
            win_before - self.window_counts.len(),
            nonce_before - self.seen_nonces.len(),
        )
    }

    pub fn register_key(&mut self, record: KeyRecord) {
        self.keys.insert(record.key_id.clone(), record);
    }

    pub fn revoke_key(&mut self, key_id: &str) {
        if let Some(k) = self.keys.get_mut(key_id) {
            k.revoked = true;
        }
    }

    /// Authenticate and defend a signed request envelope, requiring at least `min_role`.
    /// On success, records the nonce and rate-limit count and returns the verified `KeyRecord`.
    pub fn verify_and_admit(
        &mut self,
        env: &SignedEnvelope,
        now: WorldTick,
        min_role: UserRole,
    ) -> Result<KeyRecord, DefenseError> {
        let rec = self.keys.get(&env.key_id).ok_or(DefenseError::UnknownKey)?;
        if rec.revoked {
            return Err(DefenseError::RevokedKey);
        }
        if rec.role < min_role {
            return Err(DefenseError::RoleDenied);
        }

        let digest = envelope_digest(
            &env.world_id,
            &env.branch_id,
            &env.key_id,
            env.nonce,
            &env.payload_hash,
        );
        if sign_envelope_digest(&rec.verifier, &digest) != env.signature {
            return Err(DefenseError::InvalidSignature);
        }

        let rate_key = (env.key_id.clone(), now.0);
        let used = self.window_counts.get(&rate_key).copied().unwrap_or(0);
        if used >= self.max_requests_per_tick {
            return Err(DefenseError::RateLimited);
        }

        if !verify_pow(&digest, env.pow_nonce, self.required_pow_bits) {
            return Err(DefenseError::InsufficientPow);
        }

        let nonce_key = (env.key_id.clone(), env.nonce);
        if self.seen_nonces.contains_key(&nonce_key) {
            return Err(DefenseError::ReplayDetected);
        }
        self.seen_nonces.insert(nonce_key, now.0);

        self.window_counts.insert(rate_key, used + 1);
        Ok(rec.clone())
    }
}
