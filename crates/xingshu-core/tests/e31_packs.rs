use xingshu_core::{PackManifest, validate_and_order_packs};

fn pack(id: &str, deps: &[&str], exports: &[&str], refs: &[&str]) -> PackManifest {
    PackManifest {
        id: id.into(),
        version: "0.1.0".into(),
        depends_on: deps.iter().map(|s| (*s).into()).collect(),
        exports: exports.iter().map(|s| (*s).into()).collect(),
        references: refs.iter().map(|s| (*s).into()).collect(),
        incompatible_with: vec![],
    }
}

#[test]
fn e31_valid_order_and_error_detection() {
    let valid = vec![
        pack("farm", &["base"], &["crop"], &["tick"]),
        pack("base", &[], &["tick"], &[]),
        pack("kitchen", &["farm"], &["meal"], &["crop"]),
    ];
    let order = validate_and_order_packs(&valid).unwrap();
    assert_eq!(order, vec!["base", "farm", "kitchen"]);

    // Duplicate pack id.
    let dup = vec![pack("a", &[], &[], &[]), pack("a", &[], &[], &[])];
    assert!(validate_and_order_packs(&dup).is_err());

    // Missing dependency.
    let missing_dep = vec![pack("a", &["ghost"], &[], &[])];
    assert!(validate_and_order_packs(&missing_dep).is_err());

    // Dangling symbol reference.
    let bad_ref = vec![pack("a", &[], &[], &["nonexistent_sym"])];
    assert!(validate_and_order_packs(&bad_ref).is_err());

    // Dependency cycle.
    let cycle = vec![pack("a", &["b"], &[], &[]), pack("b", &["a"], &[], &[])];
    assert!(validate_and_order_packs(&cycle).is_err());
}
