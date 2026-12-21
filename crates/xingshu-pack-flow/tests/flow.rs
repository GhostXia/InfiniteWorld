use xingshu_core::NodeId;
use xingshu_pack_flow::FlowField;

#[test]
fn flow_conserves_mass_and_respects_closed_valves() {
    let (a, b, c) = (NodeId(1), NodeId(2), NodeId(3));
    let mut field = FlowField::new();
    field.set_level(a, 100);
    field.set_level(b, 0);
    field.set_level(c, 0);
    field.add_pipe(a, b, 30, true);
    field.add_pipe(b, c, 20, false); // closed valve

    field.step();
    assert_eq!(field.total_mass(), 100);
    assert_eq!(field.level(a), 70);
    assert_eq!(field.level(b), 30);
    assert_eq!(field.level(c), 0); // valve blocked

    // Open b -> c valve and run again.
    field.set_pipe_open(b, c, true);
    field.step();
    assert_eq!(field.total_mass(), 100);
    assert!(field.level(c) > 0);
}
