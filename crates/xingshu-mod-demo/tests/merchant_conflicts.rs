use xingshu_core::{CoreError, ModHost, ModModule, PackManifest, World, WorldTick};
use xingshu_mod_demo::{ModifierKind, PriceModifier, apply_price_modifiers};

struct IncompatibleDummy {
    id: &'static str,
    incompatible_with: Vec<&'static str>,
}

impl ModModule for IncompatibleDummy {
    fn manifest(&self) -> PackManifest {
        PackManifest {
            id: self.id.into(),
            version: "0.1.0".into(),
            incompatible_with: self.incompatible_with.iter().map(|s| (*s).into()).collect(),
            ..Default::default()
        }
    }

    fn on_tick(&mut self, _tick: WorldTick, _world: &mut World) -> Result<(), CoreError> {
        Ok(())
    }
}

#[test]
fn dual_merchant_discounts_stay_deterministic_and_respect_floor() {
    let base = 100u64;
    let mods = vec![
        PriceModifier {
            mod_id: "festival_sale".into(),
            kind: ModifierKind::MulBps(5_000), // 50% off
        },
        PriceModifier {
            mod_id: "member_card".into(),
            kind: ModifierKind::MulBps(5_000), // 50% off
        },
        PriceModifier {
            mod_id: "coupon".into(),
            kind: ModifierKind::AddFlat(-20),
        },
    ];
    // (100 - 20) * 0.5 * 0.5 = 20
    assert_eq!(apply_price_modifiers(base, &mods, 10, 1_000), 20);

    // Extreme negative flat discount cannot go below floor (10) -> no free-item exploit.
    let mut extreme = mods.clone();
    extreme.push(PriceModifier {
        mod_id: "huge_coupon".into(),
        kind: ModifierKind::AddFlat(-500),
    });
    assert_eq!(apply_price_modifiers(base, &extreme, 10, 1_000), 10);

    // Reversing modifier slice produces identical price.
    let mut reversed = mods;
    reversed.reverse();
    assert_eq!(apply_price_modifiers(base, &reversed, 10, 1_000), 20);
}

#[test]
fn curfew_and_night_market_incompatible_packs_rejected_symmetrically() {
    let mut host = ModHost::new();
    // Only `curfew` declares incompatibility with `night_market` — still rejected!
    host.register(Box::new(IncompatibleDummy {
        id: "curfew",
        incompatible_with: vec!["night_market"],
    }))
    .unwrap();
    host.register(Box::new(IncompatibleDummy {
        id: "night_market",
        incompatible_with: vec![],
    }))
    .unwrap();
    assert!(host.finalize().is_err());
}
