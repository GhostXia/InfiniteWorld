use std::collections::BTreeMap;

use xingshu_core::ResourceId;
use xingshu_pack_recipe::{EnvCondition, Recipe};

#[test]
fn recipe_conserves_mass_checks_env_and_is_atomic() {
    let ore = ResourceId("iron_ore".into());
    let coal = ResourceId("coal".into());
    let ingot = ResourceId("iron_ingot".into());
    let slag = ResourceId("slag".into());

    let smelt = Recipe {
        id: "smelt_iron".into(),
        inputs: BTreeMap::from([(ore.clone(), 2), (coal.clone(), 1)]),
        outputs: BTreeMap::from([(ingot.clone(), 2)]),
        byproducts: BTreeMap::from([(slag.clone(), 1)]),
        duration_ticks: 10,
        env: EnvCondition {
            temp_min: 800,
            temp_max: 1200,
        },
        require_mass_conservation: true,
    };
    smelt.validate().unwrap();

    // Missing coal -> fails atomically without consuming ore.
    let mut inv = BTreeMap::from([(ore.clone(), 2)]);
    assert!(smelt.execute(&mut inv, 900).is_err());
    assert_eq!(inv.get(&ore).copied(), Some(2));
    assert_eq!(inv.get(&ingot).copied().unwrap_or(0), 0);

    // Temp too low -> fails atomically.
    inv.insert(coal.clone(), 1);
    assert!(smelt.execute(&mut inv, 500).is_err());
    assert_eq!(inv.get(&ore).copied(), Some(2));
    assert_eq!(inv.get(&coal).copied(), Some(1));

    // Valid execution -> exact mass conserved (2+1 = 2+1).
    smelt.execute(&mut inv, 1000).unwrap();
    assert_eq!(inv.get(&ore).copied(), Some(0));
    assert_eq!(inv.get(&coal).copied(), Some(0));
    assert_eq!(inv.get(&ingot).copied(), Some(2));
    assert_eq!(inv.get(&slag).copied(), Some(1));

    // Non-conserving recipe fails validation when conservation is required.
    let mut bad = smelt;
    bad.byproducts.insert(slag, 5);
    assert!(bad.validate().is_err());
}
