use xingshu_api::{
    DefenseError, DefenseGuard, KeyRecord, SignedEnvelope, UserRole, envelope_digest,
    sign_envelope_digest, solve_pow,
};
use xingshu_core::{ActorId, BranchId, WorldId, WorldTick};

fn signed(
    key_id: &str,
    verifier: &str,
    nonce: u64,
    payload_hash: &str,
    pow_bits: u32,
) -> SignedEnvelope {
    let world_id = WorldId("def-world".into());
    let branch_id = BranchId("main".into());
    let digest = envelope_digest(&world_id, &branch_id, key_id, nonce, payload_hash);
    let pow_nonce = solve_pow(&digest, pow_bits);
    let signature = sign_envelope_digest(verifier, &digest);
    SignedEnvelope {
        world_id,
        branch_id,
        key_id: key_id.into(),
        nonce,
        pow_nonce,
        payload_hash: payload_hash.into(),
        signature,
    }
}

#[test]
fn defense_enforces_rbac_signature_nonce_pow_and_rate_limit() {
    let mut guard = DefenseGuard::new(6, 2);
    guard.register_key(KeyRecord {
        key_id: "pk-player".into(),
        role: UserRole::Player,
        actor_id: ActorId(1),
        verifier: "secret-p1".into(),
        revoked: false,
    });
    guard.register_key(KeyRecord {
        key_id: "pk-admin".into(),
        role: UserRole::Admin,
        actor_id: ActorId(2),
        verifier: "secret-a1".into(),
        revoked: false,
    });

    // Player key cannot access Admin-only endpoint.
    let e_role = signed("pk-player", "secret-p1", 1, "hash-a", 6);
    assert_eq!(
        guard.verify_and_admit(&e_role, WorldTick(10), UserRole::Admin),
        Err(DefenseError::RoleDenied)
    );

    // Valid Player request admitted.
    guard
        .verify_and_admit(&e_role, WorldTick(10), UserRole::Player)
        .unwrap();

    // Replay of same nonce rejected.
    assert_eq!(
        guard.verify_and_admit(&e_role, WorldTick(10), UserRole::Player),
        Err(DefenseError::ReplayDetected)
    );

    // Tampered payload invalidates signature.
    let mut tampered = signed("pk-player", "secret-p1", 2, "hash-b", 6);
    tampered.payload_hash = "hash-evil".into();
    assert_eq!(
        guard.verify_and_admit(&tampered, WorldTick(10), UserRole::Player),
        Err(DefenseError::InvalidSignature)
    );

    // Second valid request on same tick admitted (limit = 2).
    let e2 = signed("pk-player", "secret-p1", 2, "hash-b", 6);
    guard
        .verify_and_admit(&e2, WorldTick(10), UserRole::Player)
        .unwrap();

    // Third request on same tick rate-limited.
    let e3 = signed("pk-player", "secret-p1", 3, "hash-c", 6);
    assert_eq!(
        guard.verify_and_admit(&e3, WorldTick(10), UserRole::Player),
        Err(DefenseError::RateLimited)
    );

    // Admin key passes Admin gate on next tick; revoking immediately blocks it.
    let ea = signed("pk-admin", "secret-a1", 1, "admin-op", 6);
    guard
        .verify_and_admit(&ea, WorldTick(11), UserRole::Admin)
        .unwrap();
    guard.revoke_key("pk-admin");
    let ea2 = signed("pk-admin", "secret-a1", 2, "admin-op-2", 6);
    assert_eq!(
        guard.verify_and_admit(&ea2, WorldTick(11), UserRole::Admin),
        Err(DefenseError::RevokedKey)
    );

    // Pruning entries before tick 11 frees tick-10 rate windows and nonces cleanly.
    let (pruned_windows, pruned_nonces) = guard.prune_before(WorldTick(11));
    assert_eq!(pruned_windows, 1);
    assert_eq!(pruned_nonces, 2);
}
