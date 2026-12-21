use xingshu_agent::{AgentGoal, AgentStepOutcome, AutonomousAgent, UtilityPolicy};
use xingshu_core::{
    ActionPayload, ActorId, AuthContext, BranchId, Command, ControlToken, RequestId, ResourceId,
    World, WorldConfig, WorldId, WorldTick, verify_world_invariants,
};

fn seed_actor(world: &mut World, world_id: &str, actor: u64, res: &ResourceId, amount: u64) {
    world.grant_control(ActorId(actor), ControlToken(1));
    let _ = world.submit_immediate(Command {
        world_id: WorldId(world_id.to_string()),
        branch_id: BranchId("main".to_string()),
        actor_id: ActorId(actor),
        control_token: ControlToken(1),
        request_id: RequestId(format!("seed-{actor}")),
        due_tick: WorldTick(0),
        priority: 0,
        payload: ActionPayload::Mint {
            to: ActorId(actor),
            resource: res.clone(),
            amount,
        },
    });
}

fn make_auth(world_id: &str, actor: u64) -> AuthContext {
    AuthContext {
        world_id: WorldId(world_id.to_string()),
        branch_id: BranchId("main".to_string()),
        actor_id: ActorId(actor),
        control_token: ControlToken(1),
    }
}

/// E06, R04: 1 player + 10 NPCs; disconnect the player and advance across multiple
/// review cycles. Every NPC retains review opportunities and acts autonomously
/// without network, API keys, or LLM services.
#[test]
fn e06_r04_one_player_and_ten_npcs_run_without_player_online() {
    let res = ResourceId("grain".to_string());
    let mut world = World::new_empty(WorldConfig::empty_default("m4-town", 101));
    let player_id = 0u64;
    seed_actor(&mut world, "m4-town", player_id, &res, 50);

    let mut npcs: Vec<AutonomousAgent> = Vec::new();
    for id in 1..=10u64 {
        seed_actor(&mut world, "m4-town", id, &res, 20);
        let goal = if id % 2 == 0 {
            AgentGoal::MaintainBuffer {
                resource: res.clone(),
                min_reserve: 5,
            }
        } else {
            AgentGoal::ShareSurplus {
                resource: res.clone(),
                keep_amount: 10,
                target: ActorId(if id == 1 { 2 } else { id - 1 }),
            }
        };
        npcs.push(AutonomousAgent::new(
            make_auth("m4-town", id),
            goal,
            vec![res.clone()],
            10,
            10,
            UtilityPolicy,
        ));
    }

    // Player never calls step/act after setup; advance world over 3 review cycles.
    for tick in [10u64, 20, 30] {
        world.step_to(WorldTick(tick)).unwrap();
        for npc in &mut npcs {
            let _ = npc.step(&mut world).unwrap();
        }
    }

    verify_world_invariants(&world).unwrap();
    // Every NPC must have been reviewed at tick 30 and acted at least once.
    for npc in &npcs {
        assert_eq!(npc.memory.last_review_tick, Some(30));
        assert!(npc.memory.actions_taken >= 1);
    }
    // Player remains untouched because no forced script ran on behalf of the player.
    assert_eq!(world.ledger().balance(ActorId(player_id), &res).owned, 50);
}

fn run_twelve_actor_port() -> (String, Vec<AutonomousAgent>) {
    let res = ResourceId("cargo".to_string());
    let mut world = World::new_empty(WorldConfig::empty_default("m4-port-12", 2026));
    let mut agents: Vec<AutonomousAgent> = Vec::new();

    for id in 1..=12u64 {
        seed_actor(&mut world, "m4-port-12", id, &res, 30);
        let goal = AgentGoal::MaintainBuffer {
            resource: res.clone(),
            min_reserve: 10,
        };
        agents.push(AutonomousAgent::new(
            make_auth("m4-port-12", id),
            goal,
            vec![res.clone()],
            5,
            5,
            UtilityPolicy,
        ));
    }

    // Cycle 1: all 12 actors act independently.
    world.step_to(WorldTick(5)).unwrap();
    for a in &mut agents {
        let out = a.step(&mut world).unwrap();
        assert!(matches!(out, AgentStepOutcome::Acted(_)));
    }

    // Cycle 2: actors 1..=4 voluntarily refuse orders; actors 5..=12 switch to sharing surplus.
    for (idx, a) in agents.iter_mut().enumerate() {
        if idx < 4 {
            a.set_goal(AgentGoal::RefuseOrders);
        } else {
            let next_target = ActorId(((idx + 1) % 12 + 1) as u64);
            a.set_goal(AgentGoal::ShareSurplus {
                resource: res.clone(),
                keep_amount: 10,
                target: next_target,
            });
        }
    }

    world.step_to(WorldTick(10)).unwrap();
    for (idx, a) in agents.iter_mut().enumerate() {
        let out = a.step(&mut world).unwrap();
        if idx < 4 {
            assert_eq!(out, AgentStepOutcome::Refused);
            assert_eq!(a.memory.refusals, 1);
        } else {
            assert!(matches!(out, AgentStepOutcome::Acted(_)));
        }
    }

    verify_world_invariants(&world).unwrap();
    (world.state_digest(), agents)
}

/// R02, R03, E08: 12 fully autonomous actors can change goals and refuse orders;
/// repeated runs yield bit-for-bit identical digests.
#[test]
fn r02_r03_e08_twelve_autonomous_port_actors_deterministic() {
    let (d1, agents1) = run_twelve_actor_port();
    let (d2, agents2) = run_twelve_actor_port();
    assert_eq!(d1, d2);
    assert_eq!(agents1.len(), 12);
    for (a1, a2) in agents1.iter().zip(agents2.iter()) {
        assert_eq!(a1.memory, a2.memory);
    }
}
