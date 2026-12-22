use std::collections::BTreeSet;

use xingshu_core::{
    ActorId, AuthContext, BranchId, BusinessEvent, ControlToken, CoreError, EntityId, ModHost,
    ModModule, PackManifest, PublicAction, ReceiptStatus, RequestId, RevealTick, VisibilityTarget,
    World, WorldConfig, WorldId, WorldTick, act, observe,
};

struct EventSpyMod {
    seen_custom: bool,
}

impl ModModule for EventSpyMod {
    fn manifest(&self) -> PackManifest {
        PackManifest {
            id: "spy_mod".into(),
            version: "0.1.0".into(),
            depends_on: vec![],
            exports: vec![],
            references: vec![],
            incompatible_with: vec![],
        }
    }

    fn on_tick(&mut self, _tick: WorldTick, _world: &mut World) -> Result<(), CoreError> {
        Ok(())
    }

    fn on_event(&mut self, event: &BusinessEvent, _world: &mut World) -> Result<(), CoreError> {
        if event.kind == "custom" {
            self.seen_custom = true;
        }
        Ok(())
    }
}

#[test]
fn mod_custom_action_event_hook_multicast_visibility_and_entity_transfer() {
    let mut w = World::new_empty(WorldConfig::empty_default("ext-world", 1));
    let (a1, a2, a3) = (ActorId(1), ActorId(2), ActorId(3));
    for a in [a1, a2, a3] {
        w.grant_control(a, ControlToken(1));
    }
    let auth = |actor: ActorId| AuthContext {
        world_id: WorldId("ext-world".into()),
        branch_id: BranchId("main".into()),
        actor_id: actor,
        control_token: ControlToken(1),
    };

    // #1 Custom mod action goes through authoritative receipt & event pipeline.
    let r_custom = act(
        &mut w,
        &auth(a1),
        RequestId("c1".into()),
        WorldTick(1),
        0,
        PublicAction::Custom {
            mod_id: "magic".into(),
            op: "cast_fireball".into(),
            payload: "{\"power\":10}".into(),
        },
    )
    .unwrap();
    assert_eq!(r_custom.status, ReceiptStatus::Applied);
    let custom_ev = w.events().last().unwrap().clone();
    assert_eq!(custom_ev.kind, "custom");

    // #2 ModHost event hook dispatches committed event cleanly.
    let mut host = ModHost::new();
    host.register(Box::new(EventSpyMod { seen_custom: false }))
        .unwrap();
    host.finalize().unwrap();
    host.dispatch_event(&custom_ev, &mut w).unwrap();

    // #3 Group multicast visibility: sect members a1 & a2 see it; outsider a3 does not.
    w.record_scoped_fact(
        a1,
        VisibilityTarget::Group(BTreeSet::from([a1, a2])),
        RevealTick(1),
        "sect_chat",
        "rally at dawn",
    );
    w.record_scoped_fact(
        a1,
        VisibilityTarget::Public,
        RevealTick(1),
        "global_news",
        "festival opened",
    );
    assert!(
        observe(&w, &auth(a2), &[])
            .unwrap()
            .visible_events
            .iter()
            .any(|e| e.kind == "sect_chat")
    );
    assert!(
        !observe(&w, &auth(a3), &[])
            .unwrap()
            .visible_events
            .iter()
            .any(|e| e.kind == "sect_chat")
    );
    assert!(
        observe(&w, &auth(a3), &[])
            .unwrap()
            .visible_events
            .iter()
            .any(|e| e.kind == "global_news")
    );

    // #4 Non-fungible entity transfer enforces ownership atomically.
    let sword = EntityId(900);
    act(
        &mut w,
        &auth(a1),
        RequestId("mk-sword".into()),
        WorldTick(2),
        0,
        PublicAction::SpawnEntity {
            entity_id: sword,
            tag: "enchanted_sword".into(),
        },
    )
    .unwrap();
    w.set_entity_attr(sword, "durability", "73").unwrap();

    // Non-owner cannot steal.
    let steal = act(
        &mut w,
        &auth(a3),
        RequestId("steal".into()),
        WorldTick(3),
        0,
        PublicAction::TransferEntity {
            entity_id: sword,
            to: a3,
        },
    )
    .unwrap();
    assert!(matches!(steal.status, ReceiptStatus::Rejected(_)));
    assert_eq!(w.entities()[&sword].owner, a1);

    // Owner transfers cleanly, preserving custom attributes.
    let xfer = act(
        &mut w,
        &auth(a1),
        RequestId("gift".into()),
        WorldTick(4),
        0,
        PublicAction::TransferEntity {
            entity_id: sword,
            to: a2,
        },
    )
    .unwrap();
    assert_eq!(xfer.status, ReceiptStatus::Applied);
    assert_eq!(w.entities()[&sword].owner, a2);
    assert_eq!(w.entities()[&sword].attributes["durability"], "73");
}
