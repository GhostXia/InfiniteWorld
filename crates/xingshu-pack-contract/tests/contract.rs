use xingshu_core::{ActorId, WorldTick};
use xingshu_pack_contract::{Contract, ContractStatus, Delegation};

#[test]
fn r32_delegation_enforces_cap_expiry_and_revocation() {
    let owner = ActorId(1);
    let worker = ActorId(2);
    let stranger = ActorId(3);

    let mut d = Delegation::new(owner, worker, 50, WorldTick(100));
    assert!(d.spend(stranger, WorldTick(10), 1).is_err());
    d.spend(worker, WorldTick(10), 30).unwrap();
    assert_eq!(d.remaining(), 20);
    assert!(d.spend(worker, WorldTick(20), 21).is_err());
    assert!(d.spend(worker, WorldTick(100), 1).is_err()); // expired

    d.revoke();
    assert!(d.spend(worker, WorldTick(50), 1).is_err()); // revoked
}

#[test]
fn r37_contract_fulfill_and_breach_settlement() {
    let creator = ActorId(1);
    let worker = ActorId(2);

    let mut c1 = Contract::new("c1", creator, worker, 100, WorldTick(50));
    assert!(c1.fulfill(creator, WorldTick(10)).is_err());
    assert_eq!(c1.fulfill(worker, WorldTick(50)).unwrap(), (worker, 100));
    assert_eq!(c1.status, ContractStatus::Fulfilled);
    assert!(c1.settle_breach(WorldTick(60)).is_err());

    let mut c2 = Contract::new("c2", creator, worker, 80, WorldTick(50));
    assert!(c2.settle_breach(WorldTick(50)).is_err());
    assert!(c2.fulfill(worker, WorldTick(51)).is_err());
    assert_eq!(c2.settle_breach(WorldTick(51)).unwrap(), (creator, 80));
    assert_eq!(c2.status, ContractStatus::Breached);
}
