use xingshu_core::{
    ActionPayload, ActorId, ErrorCode, ModHost, ResourceId, World, WorldConfig, WorldTick,
};
use xingshu_mod_bridge::{LegacyActionV0, LegacyModifierV0, LegacyTimeConfigV0, VersionBridgeMod};

#[test]
fn bridge_translates_legacy_actions_and_blocks_privileged_ops() {
    let mut bridge = VersionBridgeMod::new();
    bridge
        .resource_remap
        .insert("coin".to_string(), "gold".to_string());
    bridge
        .op_remap
        .insert("old_trade".to_string(), "market:trade".to_string());

    let pay = bridge
        .translate_action_v0(LegacyActionV0::Pay {
            target_actor: ActorId(2),
            currency: "coin".to_string(),
            qty: 50,
        })
        .unwrap();
    assert_eq!(
        pay.value,
        ActionPayload::Transfer {
            to: ActorId(2),
            resource: ResourceId("gold".to_string()),
            amount: 50,
        }
    );
    assert_eq!(pay.warnings.len(), 2);

    let script = bridge
        .translate_action_v0(LegacyActionV0::ScriptOp {
            mod_id: "merchant".to_string(),
            legacy_op: "old_trade".to_string(),
            body: "buy:1".to_string(),
        })
        .unwrap();
    assert_eq!(
        script.value,
        ActionPayload::Custom {
            mod_id: "merchant".to_string(),
            op: "market:trade".to_string(),
            payload: "buy:1".to_string(),
        }
    );

    // E28 red line: privileged legacy ops are ALWAYS rejected.
    let err = bridge
        .translate_action_v0(LegacyActionV0::PrivilegedLegacy {
            op_name: "mint".to_string(),
        })
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Unauthorized);
}

#[test]
fn bridge_translates_modifiers_and_requires_opt_in_for_zero_time_clamp() {
    let mut bridge = VersionBridgeMod::new();

    let mods = bridge.translate_modifiers_v0(&[
        LegacyModifierV0 {
            mod_id: "old_buff".to_string(),
            key: "yield".to_string(),
            flat_delta: Some(20),
            percent_delta: Some(25),
        },
        LegacyModifierV0 {
            mod_id: "old_debuff".to_string(),
            key: "yield".to_string(),
            flat_delta: None,
            percent_delta: Some(-5),
        },
    ]);
    // (100 + 20) * (1 + 25% - 5%) = 120 * 1.2 = 144
    assert_eq!(
        mods.value.evaluate(100, WorldTick(0), None).final_value,
        144
    );
    assert_eq!(mods.warnings.len(), 2);

    let bad_cfg = LegacyTimeConfigV0 {
        tick_duration_ms: 0,
        max_catchup_ticks: 0,
        start_wall_ms: 0,
    };
    assert!(bridge.translate_time_config_v0(bad_cfg).is_err());

    bridge.allow_legacy_zero_clamp = true;
    let rep = bridge.translate_time_config_v0(bad_cfg).unwrap();
    assert_eq!(rep.value.tick_duration_ms, 1);
    assert_eq!(rep.value.max_catchup_ticks, 1);
    assert_eq!(rep.warnings.len(), 2);
}

#[test]
fn bridge_mounts_cleanly_in_mod_host_without_core_changes() {
    let mut world = World::new_empty(WorldConfig::empty_default("w-bridge", 7));
    let mut host = ModHost::new();
    host.register(Box::new(VersionBridgeMod::new())).unwrap();
    host.finalize().unwrap();
    host.tick_all(WorldTick(1), &mut world).unwrap();
    assert_eq!(host.load_order(), &["xingshu-mod-bridge".to_string()]);
}
