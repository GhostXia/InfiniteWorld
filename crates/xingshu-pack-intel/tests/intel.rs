use xingshu_core::{ActorId, RevealTick, WorldTick};
use xingshu_pack_intel::IntelChannel;

#[test]
fn r40_intercept_delay_and_forwarded_rumor_attribution() {
    let mut ch = IntelChannel::new();
    let alice = ActorId(1);
    let bob = ActorId(2);
    let carol = ActorId(3);

    let m1 = ch.send(alice, bob, RevealTick(20), "storm at dawn", true);
    let m2 = ch.send(alice, bob, RevealTick(30), "secret route", true);

    // Intercept m2 before reveal_tick (30).
    ch.intercept(m2, WorldTick(10)).unwrap();

    // At tick 19, nothing visible to bob.
    assert!(ch.inbox(bob, WorldTick(19)).is_empty());

    // At tick 30, bob receives m1 only; m2 was intercepted.
    let inbox = ch.inbox(bob, WorldTick(30));
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0].id, m1);
    assert_eq!(inbox[0].hops, 0);

    // Cannot intercept after reveal.
    assert!(ch.intercept(m1, WorldTick(20)).is_err());

    // Bob forwards altered rumor to Carol -> hop increments, audit marks false.
    let rumor = ch
        .forward(
            m1,
            bob,
            carol,
            RevealTick(35),
            Some("no storm tomorrow".into()),
        )
        .unwrap();
    assert_eq!(ch.audit_is_truth(m1), Some(true));
    assert_eq!(ch.audit_is_truth(rumor), Some(false));

    let carol_inbox = ch.inbox(carol, WorldTick(35));
    assert_eq!(carol_inbox.len(), 1);
    assert_eq!(carol_inbox[0].sender, bob);
    assert_eq!(carol_inbox[0].hops, 1);
    assert_eq!(carol_inbox[0].content, "no storm tomorrow");
}
