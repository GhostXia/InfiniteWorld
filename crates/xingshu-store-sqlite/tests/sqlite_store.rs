use std::fs;
use std::path::PathBuf;

use rusqlite::Connection;
use xingshu_core::{
    ActionPayload, ActorId, BranchId, Command, ControlToken, EventSeq, RequestId, ResourceId,
    World, WorldConfig, WorldId, WorldTick,
};
use xingshu_store_sqlite::SqliteWorldStore;

fn temp_db(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("xingshu_sqlite_tests");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join(name);
    let _ = fs::remove_file(&path);
    let _ = fs::remove_file(path.with_extension("db-wal"));
    let _ = fs::remove_file(path.with_extension("db-shm"));
    path
}

#[test]
fn e11_atomic_commit_persists_events_receipts_and_outbox() {
    let db = temp_db("e11_atomic.db");
    let res = ResourceId("water".to_string());
    let mut w = World::new_empty(WorldConfig::empty_default("sqlite-w1", 7));
    w.grant_control(ActorId(1), ControlToken(1));

    let r1 = w.submit_immediate(Command {
        world_id: WorldId("sqlite-w1".to_string()),
        branch_id: BranchId("main".to_string()),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
        request_id: RequestId("req-1".to_string()),
        due_tick: WorldTick(1),
        priority: 0,
        payload: ActionPayload::Mint {
            to: ActorId(1),
            resource: res,
            amount: 10,
        },
    });

    {
        let mut store = SqliteWorldStore::open(&db).unwrap();
        store.commit_atomic(&w, &[r1]).unwrap();
    }

    // Reopen fresh connection to simulate restart.
    let store = SqliteWorldStore::open(&db).unwrap();
    let events = store
        .load_events(&WorldId("sqlite-w1".into()), &BranchId("main".into()))
        .unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, "mint");
    assert_eq!(
        store
            .lookup_receipt_status(
                &WorldId("sqlite-w1".into()),
                &BranchId("main".into()),
                ActorId(1),
                &RequestId("req-1".into()),
            )
            .unwrap()
            .as_deref(),
        Some("applied")
    );
    assert_eq!(
        store
            .pending_outbox_count(&WorldId("sqlite-w1".into()), &BranchId("main".into()))
            .unwrap(),
        1
    );
    store
        .mark_delivered(
            &WorldId("sqlite-w1".into()),
            &BranchId("main".into()),
            EventSeq(1),
        )
        .unwrap();
    assert_eq!(
        store
            .pending_outbox_count(&WorldId("sqlite-w1".into()), &BranchId("main".into()))
            .unwrap(),
        0
    );

    let _ = fs::remove_file(&db);
}

#[test]
fn e14_worlds_and_branches_are_isolated() {
    let db = temp_db("e14_isolation.db");
    let mut store = SqliteWorldStore::open(&db).unwrap();

    let mut w_a = World::new_empty(WorldConfig::empty_default("world-a", 1));
    w_a.grant_control(ActorId(1), ControlToken(1));
    let r_a = w_a.submit_immediate(Command {
        world_id: WorldId("world-a".into()),
        branch_id: BranchId("main".into()),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
        request_id: RequestId("r1".into()),
        due_tick: WorldTick(1),
        priority: 0,
        payload: ActionPayload::Mint {
            to: ActorId(1),
            resource: ResourceId("coin".into()),
            amount: 50,
        },
    });
    store.commit_atomic(&w_a, &[r_a]).unwrap();

    let mut cfg_b = WorldConfig::empty_default("world-b", 2);
    cfg_b.branch_id = BranchId("experiment".into());
    let mut w_b = World::new_empty(cfg_b);
    w_b.grant_control(ActorId(1), ControlToken(1));
    let r_b = w_b.submit_immediate(Command {
        world_id: WorldId("world-b".into()),
        branch_id: BranchId("experiment".into()),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
        request_id: RequestId("r1".into()),
        due_tick: WorldTick(1),
        priority: 0,
        payload: ActionPayload::Mint {
            to: ActorId(1),
            resource: ResourceId("coin".into()),
            amount: 99,
        },
    });
    store.commit_atomic(&w_b, &[r_b]).unwrap();

    let ev_a = store
        .load_events(&WorldId("world-a".into()), &BranchId("main".into()))
        .unwrap();
    let ev_b = store
        .load_events(&WorldId("world-b".into()), &BranchId("experiment".into()))
        .unwrap();
    assert_eq!(ev_a.len(), 1);
    assert_eq!(ev_b.len(), 1);
    assert!(ev_a[0].detail.contains("amt=50"));
    assert!(ev_b[0].detail.contains("amt=99"));

    let _ = fs::remove_file(&db);
}

#[test]
fn e12_e13_backup_verification_and_incompatible_version_rejection() {
    let db = temp_db("e12_src.db");
    let bak = temp_db("e12_bak.db");
    {
        let _store = SqliteWorldStore::open(&db).unwrap();
    }
    SqliteWorldStore::create_verified_backup(&db, &bak).unwrap();
    assert!(bak.exists());

    // Bump schema_version to simulate incompatible future database.
    {
        let conn = Connection::open(&bak).unwrap();
        conn.execute(
            "UPDATE schema_meta SET schema_version = 99 WHERE id = 1;",
            [],
        )
        .unwrap();
    }
    assert!(SqliteWorldStore::open(&bak).is_err());

    // Corrupted non-sqlite file must fail cleanly without overwriting bytes.
    let bad = temp_db("e13_corrupt.db");
    fs::write(&bad, b"not a sqlite database").unwrap();
    assert!(SqliteWorldStore::open(&bad).is_err());
    assert_eq!(fs::read(&bad).unwrap(), b"not a sqlite database");

    let _ = fs::remove_file(&db);
    let _ = fs::remove_file(&bak);
    let _ = fs::remove_file(&bad);
}

#[test]
fn e22_d2_restart_replay_matches_sqlite_digest_and_trace() {
    let db = temp_db("e22_d2_recovery.db");
    let cfg = WorldConfig::empty_default("d2-world", 20261221);
    let grants = [(ActorId(1), ControlToken(1)), (ActorId(2), ControlToken(1))];
    let res = ResourceId("ether".to_string());
    let commands = [
        Command {
            world_id: cfg.world_id.clone(),
            branch_id: cfg.branch_id.clone(),
            actor_id: ActorId(1),
            control_token: ControlToken(1),
            request_id: RequestId("m1".into()),
            due_tick: WorldTick(1),
            priority: 0,
            payload: ActionPayload::Mint {
                to: ActorId(1),
                resource: res.clone(),
                amount: 100,
            },
        },
        Command {
            world_id: cfg.world_id.clone(),
            branch_id: cfg.branch_id.clone(),
            actor_id: ActorId(1),
            control_token: ControlToken(1),
            request_id: RequestId("t1".into()),
            due_tick: WorldTick(5),
            priority: 0,
            payload: ActionPayload::Transfer {
                to: ActorId(2),
                resource: res.clone(),
                amount: 35,
            },
        },
    ];

    {
        let w = World::replay(cfg.clone(), &grants, &commands, WorldTick(10)).unwrap();
        let mut store = SqliteWorldStore::open(&db).unwrap();
        store.commit_atomic(&w, &[]).unwrap();
    }

    // Reopen fresh SQLite connection and independently replay.
    let store = SqliteWorldStore::open(&db).unwrap();
    let replayed = World::replay(cfg, &grants, &commands, WorldTick(10)).unwrap();
    store.verify_recovery(&replayed).unwrap();

    // Wrong tick must be caught by verify_recovery.
    let wrong_tick = World::replay(
        WorldConfig::empty_default("d2-world", 20261221),
        &grants,
        &commands,
        WorldTick(11),
    )
    .unwrap();
    assert!(store.verify_recovery(&wrong_tick).is_err());

    let _ = fs::remove_file(&db);
}

#[test]
fn e30_writer_lease_fences_out_stale_instance() {
    let db = temp_db("e30_lease.db");
    let wid = WorldId("lease-world".into());
    let mut store = SqliteWorldStore::open(&db).unwrap();

    let tok1 = store.acquire_writer_lease(&wid, "instance-a").unwrap();
    store.check_writer_lease(&wid, "instance-a", tok1).unwrap();

    // New instance takes over -> old instance token is immediately rejected.
    let tok2 = store.acquire_writer_lease(&wid, "instance-b").unwrap();
    assert!(tok2 > tok1);
    assert!(store.check_writer_lease(&wid, "instance-a", tok1).is_err());
    store.check_writer_lease(&wid, "instance-b", tok2).unwrap();

    let _ = fs::remove_file(&db);
}

#[test]
fn p0_3_multi_world_verify_recovery_and_lossless_event_fields() {
    use std::collections::BTreeSet;
    use xingshu_core::{RevealTick, VisibilityTarget};

    let db = temp_db("p0_3_multi_world.db");
    let mut store = SqliteWorldStore::open(&db).unwrap();

    // World A records a custom action (populates `meta`) and a group fact with `caused_by`.
    let mut w_a = World::new_empty(WorldConfig::empty_default("multi-a", 1));
    w_a.grant_control(ActorId(1), ControlToken(1));
    let r_a = w_a.submit_immediate(Command {
        world_id: WorldId("multi-a".into()),
        branch_id: BranchId("main".into()),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
        request_id: RequestId("a1".into()),
        due_tick: WorldTick(1),
        priority: 0,
        payload: ActionPayload::Custom {
            mod_id: "mod:test".into(),
            op: "say:hi".into(),
            payload: "k=1,v:2".into(),
        },
    });
    let seq1 = r_a.event_seq;
    let group_vis = VisibilityTarget::Group(BTreeSet::from([ActorId(1), ActorId(2)]));
    w_a.record_scoped_fact_caused(
        ActorId(1),
        group_vis.clone(),
        RevealTick(5),
        "rumor",
        "group_secret",
        Some(seq1),
    );
    store.commit_atomic(&w_a, &[r_a]).unwrap();

    // World B commits to the SAME database; must NOT clobber World A's digest/tick.
    let mut cfg_b = WorldConfig::empty_default("multi-b", 2);
    cfg_b.branch_id = BranchId("beta".into());
    let mut w_b = World::new_empty(cfg_b);
    w_b.grant_control(ActorId(1), ControlToken(1));
    let r_b = w_b.submit_immediate(Command {
        world_id: WorldId("multi-b".into()),
        branch_id: BranchId("beta".into()),
        actor_id: ActorId(1),
        control_token: ControlToken(1),
        request_id: RequestId("b1".into()),
        due_tick: WorldTick(3),
        priority: 0,
        payload: ActionPayload::Mint {
            to: ActorId(1),
            resource: ResourceId("gold".into()),
            amount: 42,
        },
    });
    store.commit_atomic(&w_b, &[r_b]).unwrap();

    // Incremental second commit on World A appends only new events cleanly.
    w_a.record_scoped_fact(
        ActorId(1),
        VisibilityTarget::Public,
        RevealTick(6),
        "announce",
        "hello",
    );
    store.commit_atomic(&w_a, &[]).unwrap();

    // Both worlds independently pass `verify_recovery` in the shared DB!
    store.verify_recovery(&w_a).unwrap();
    store.verify_recovery(&w_b).unwrap();

    // Lossless round-trip of `meta`, `visibility`, and `caused_by`.
    let loaded_a = store
        .load_events(&WorldId("multi-a".into()), &BranchId("main".into()))
        .unwrap();
    assert_eq!(loaded_a.len(), 3);
    assert_eq!(
        loaded_a[0].meta.get("mod_id").map(String::as_str),
        Some("mod:test")
    );
    assert_eq!(
        loaded_a[0].meta.get("payload").map(String::as_str),
        Some("k=1,v:2")
    );
    assert_eq!(loaded_a[1].visibility, group_vis);
    assert_eq!(loaded_a[1].caused_by, Some(seq1));
    assert_eq!(loaded_a[2].visibility, VisibilityTarget::Public);

    let _ = fs::remove_file(&db);
}
