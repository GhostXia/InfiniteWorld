use std::path::Path;
use xingshu_core::*;
use xingshu_store_sqlite::SqliteWorldStore as Store;

fn setup() -> (World, AuthContext) {
    let mut w = World::new_empty(WorldConfig::empty_default("audit", 1));
    let a = AuthContext {
        world_id: w.config().world_id.clone(),
        branch_id: w.config().branch_id.clone(),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
    };
    w.grant_control(a.actor_id, a.control_token);
    (w, a)
}

fn mint(a: &AuthContext, tick: u64, amount: u64) -> Command {
    Command {
        world_id: a.world_id.clone(),
        branch_id: a.branch_id.clone(),
        actor_id: a.actor_id,
        control_token: a.control_token,
        request_id: RequestId("same".into()),
        due_tick: WorldTick(tick),
        priority: 0,
        payload: ActionPayload::Mint {
            to: a.actor_id,
            resource: ResourceId("unit".into()),
            amount,
        },
    }
}

#[test]
fn stale_writer_cannot_commit() {
    let (mut w, a) = setup();
    let file = Path::new("lease.db");
    let mut old = Store::open(file).unwrap();
    let token = old.acquire_writer_lease(&a.world_id, "old").unwrap();
    let mut new = Store::open(file).unwrap();
    new.acquire_writer_lease(&a.world_id, "new").unwrap();
    assert!(old.check_writer_lease(&a.world_id, "old", token).is_err());
    let r = w.submit_immediate(mint(&a, 1, 1));
    let result = old.commit_atomic(&w, &[r]);
    let count = new.load_events(&a.world_id, &a.branch_id).unwrap().len();
    assert!(
        result.is_err() && count == 0,
        "{result:?}, persisted events={count}"
    );
}

#[test]
fn live_backup_preserves_commit() {
    let (mut w, a) = setup();
    let (src, dst) = (Path::new("live.db"), Path::new("copy.db"));
    let mut db = Store::open(src).unwrap();
    let r = w.submit_immediate(mint(&a, 1, 1));
    db.commit_atomic(&w, &[r]).unwrap();
    db.verify_recovery(&w).unwrap();
    Store::create_verified_backup(src, dst).unwrap();
    let copy = Store::open(dst).unwrap();
    assert_eq!(
        copy.load_events(&a.world_id, &a.branch_id).unwrap(),
        w.events()
    );
}

#[test]
fn incompatible_file_is_unchanged() {
    let file = Path::new("incompatible.db");
    rusqlite::Connection::open(file)
        .unwrap()
        .execute_batch(
            "CREATE TABLE schema_meta (id INTEGER PRIMARY KEY, schema_version INTEGER);
         INSERT INTO schema_meta VALUES(1, 99);",
        )
        .unwrap();
    let original = std::fs::read(file).unwrap();
    assert!(Store::open(file).is_err());
    assert!(std::fs::read(file).unwrap() == original);
}

#[test]
fn recovery_checks_visibility() {
    let (mut w, a) = setup();
    w.record_delayed_fact(a.actor_id, RevealTick(10), "private", "test");
    let file = Path::new("scope.db");
    let mut db = Store::open(file).unwrap();
    db.commit_atomic(&w, &[]).unwrap();
    db.verify_recovery(&w).unwrap();
    rusqlite::Connection::open(file)
        .unwrap()
        .execute("UPDATE world_events SET visibility = 'public'", [])
        .unwrap();
    assert_ne!(
        db.load_events(&a.world_id, &a.branch_id).unwrap(),
        w.events()
    );
    assert!(db.verify_recovery(&w).is_err());
}

#[test]
fn public_action_cannot_advance_clock() {
    let (mut w, a) = setup();
    w.enqueue(mint(&a, 5, 1)).unwrap();
    let _ = act(
        &mut w,
        &a,
        RequestId("later".into()),
        WorldTick(100),
        0,
        PublicAction::SpawnEntity {
            entity_id: EntityId(9),
            tag: "x".into(),
        },
    );
    assert_eq!((w.now().0, w.ledger().entries().len()), (0, 0));
}

#[test]
fn pending_request_cannot_change_amount() {
    let (mut w, a) = setup();
    w.enqueue(mint(&a, 10, 1)).unwrap();
    let second = w.enqueue(mint(&a, 5, 2));
    w.step_to(WorldTick(10)).unwrap();
    let amount = w.ledger().entries()[0].amount;
    assert!(
        matches!(&second, Err(r) if r.status == ReceiptStatus::Conflict) && amount == 1,
        "{second:?}, amount={amount}"
    );
}

#[test]
fn snapshot_then_backdated_fact() {
    let (mut w, a) = setup();
    w.step_to(WorldTick(10)).unwrap();
    w.record_delayed_fact(a.actor_id, RevealTick(10), "one", "first");
    let cursor = observe(&w, &a, &[]).unwrap().cursor;
    w.record_delayed_fact(a.actor_id, RevealTick(9), "two", "second");
    assert_eq!(observe(&w, &a, &[]).unwrap().visible_events.len(), 2);
    assert_eq!(subscribe(&w, &a, &cursor, 8).unwrap().events.len(), 1);
}

#[test]
fn private_activity_does_not_change_public_projection() {
    let run = |extra| {
        let (mut w, a) = setup();
        if extra {
            w.record_delayed_fact(ActorId(2), RevealTick(50), "secret", "hidden");
        }
        w.record_delayed_fact(a.actor_id, RevealTick(0), "visible", "same");
        let s = observe(&w, &a, &[]).unwrap();
        (s.visible_events[0].event_seq.0, s.cursor.after_seq())
    };
    assert_eq!(run(false), run(true));
}

#[test]
fn past_due_must_not_backdate_ledger() {
    let (mut w, a) = setup();
    w.step_to(WorldTick(10)).unwrap();
    let _ = w.enqueue(mint(&a, 1, 1));
    w.step_to(WorldTick(11)).unwrap();
    assert!(w.ledger().entries().iter().all(|e| e.tick.0 >= 10));
}

#[test]
fn same_tick_public_claims_have_one_canonical_winner() {
    let run = |ids: [u64; 2]| {
        let (mut w, mut a) = setup();
        w.register_public_pool(ActorId(1));
        w.submit_immediate(mint(&a, 0, 1));
        let resource = ResourceId("unit".into());
        for id in ids {
            a.actor_id = ActorId(id);
            w.grant_control(a.actor_id, a.control_token);
            act(
                &mut w,
                &a,
                RequestId("claim".into()),
                WorldTick(0),
                1,
                PublicAction::ClaimLastUnit {
                    pool_holder: ActorId(1),
                    resource: resource.clone(),
                    amount: 1,
                },
            )
            .unwrap();
        }
        [2, 3].map(|id| w.ledger().balance(ActorId(id), &resource).owned)
    };
    assert_eq!(run([2, 3]), run([3, 2]));
}
