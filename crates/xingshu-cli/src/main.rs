mod paths;
mod scenarios;

use std::env;
use std::process::ExitCode;

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn print_results_json(results: &[scenarios::ScenarioResult]) {
    println!("[");
    for (i, r) in results.iter().enumerate() {
        let comma = if i + 1 < results.len() { "," } else { "" };
        println!(
            "  {{\"scenario\":\"{}\",\"passed\":{},\"event_count\":{},\"digest\":\"{}\",\"detail\":\"{}\"}}{}",
            json_escape(&r.name),
            r.passed,
            r.event_count,
            json_escape(&r.digest),
            json_escape(&r.detail),
            comma
        );
    }
    println!("]");
}

fn usage() {
    eprintln!("xingshu 0.1.0 (M0 headless world core)");
    eprintln!("Usage:");
    eprintln!("  xingshu empty [--world <id>] [--ticks <n>] [--seed <u64>]");
    eprintln!(
        "  xingshu run-m0 [--scenario <all|empty|contention|swap-order|retry-dedup|conservation|rng-isolation|deferred-cancel>]"
    );
    eprintln!("  xingshu replay-check [--scenario <name>]");
    eprintln!("  xingshu m1-demo");
    eprintln!("  xingshu m2-diff");
    eprintln!("  xingshu bench");
    eprintln!("  xingshu ui-snapshot");
    eprintln!("  xingshu check-path --root <dir> --rel <path>");
}

fn get_arg<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].as_str())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        usage();
        return ExitCode::from(2);
    };

    match cmd {
        "empty" => {
            let world_id = get_arg(&args, "--world").unwrap_or("empty-world");
            let ticks: u64 = match get_arg(&args, "--ticks") {
                Some(v) => match v.parse() {
                    Ok(n) => n,
                    Err(_) => {
                        eprintln!("invalid --ticks value: {}", v);
                        return ExitCode::from(2);
                    }
                },
                None => 10,
            };
            let seed: u64 = match get_arg(&args, "--seed") {
                Some(v) => match v.parse() {
                    Ok(n) => n,
                    Err(_) => {
                        eprintln!("invalid --seed value: {}", v);
                        return ExitCode::from(2);
                    }
                },
                None => 1,
            };
            let res = scenarios::run_empty(world_id, ticks, seed);
            let ok = res.passed;
            print_results_json(&[res]);
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "run-m0" => {
            let name = get_arg(&args, "--scenario").unwrap_or("all");
            match scenarios::run_named(name) {
                Ok(results) => {
                    let all_ok = results.iter().all(|r| r.passed);
                    print_results_json(&results);
                    if all_ok {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::FAILURE
                    }
                }
                Err(e) => {
                    eprintln!("{}", e);
                    ExitCode::from(2)
                }
            }
        }
        "replay-check" => {
            let name = get_arg(&args, "--scenario").unwrap_or("all");
            let run1 = match scenarios::run_named(name) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("{}", e);
                    return ExitCode::from(2);
                }
            };
            let run2 = scenarios::run_named(name).expect("second replay run");
            let mut matched = true;
            for (a, b) in run1.iter().zip(run2.iter()) {
                if !a.passed || !b.passed || a.digest != b.digest || a.event_count != b.event_count
                {
                    matched = false;
                    eprintln!(
                        "D1 replay mismatch on {}: digest1={} digest2={}",
                        a.name, a.digest, b.digest
                    );
                }
            }
            print_results_json(&run1);
            if matched {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "m1-demo" => {
            use xingshu_core::{
                ActorId, AuthContext, BranchId, ControlToken, PublicAction, RequestId, ResourceId,
                RevealTick, World, WorldConfig, WorldId, WorldTick, act, describe, observe,
                subscribe,
            };
            let res = ResourceId("water".to_string());
            let mut w = World::new_empty(WorldConfig::empty_default("m1-demo", 2026));
            w.grant_control(ActorId(1), ControlToken(1));
            w.grant_control(ActorId(2), ControlToken(1));
            let a1 = AuthContext {
                world_id: WorldId("m1-demo".to_string()),
                branch_id: BranchId("main".to_string()),
                actor_id: ActorId(1),
                control_token: ControlToken(1),
            };
            let desc = describe(&w, &a1).expect("describe");
            let snap = observe(&w, &a1, std::slice::from_ref(&res)).expect("observe");
            w.record_delayed_fact(ActorId(1), RevealTick(10), "wilt", "delayed notice");
            let r = act(
                &mut w,
                &a1,
                RequestId("demo-1".to_string()),
                WorldTick(1),
                0,
                PublicAction::CancelTask { task_id: 999 },
            )
            .expect("act");
            let before = subscribe(&w, &a1, &snap.cursor, 10).expect("before");
            w.step_to(WorldTick(10)).expect("step_to");
            let after = subscribe(&w, &a1, &before.next_cursor, 10).expect("after");
            println!(
                "{{\"protocol\":\"{}\",\"actions\":{},\"act_status\":\"{:?}\",\"before_reveal\":{},\"after_reveal\":{},\"digest\":\"{}\"}}",
                desc.protocol_version,
                desc.public_actions.len(),
                r.status,
                before.events.len(),
                after.events.len(),
                w.state_digest()
            );
            ExitCode::SUCCESS
        }
        "m2-diff" => {
            use xingshu_core::{diff_traces, extract_trace, verify_world_invariants};
            let (_, w_fwd) = scenarios::run_contention(false);
            let (_, w_rev) = scenarios::run_contention(true);
            verify_world_invariants(&w_fwd).expect("invariants fwd");
            verify_world_invariants(&w_rev).expect("invariants rev");
            let base = extract_trace(&w_fwd);
            let rev = extract_trace(&w_rev);
            let clean_ok = diff_traces(&base, &rev).is_none();
            let mut dup = base.clone();
            dup.insert(1, base[0].clone());
            let dup_diff = diff_traces(&base, &dup);
            println!(
                "{{\"clean_match\":{},\"fault_detected\":{},\"first_diff_index\":{}}}",
                clean_ok,
                dup_diff.is_some(),
                dup_diff.as_ref().map_or(0, |d| d.index)
            );
            if clean_ok && dup_diff.is_some() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        "bench" => {
            use std::time::Instant;
            use xingshu_core::{
                ActionPayload, ActorId, BranchId, Command, ControlToken, RequestId, ResourceId,
                World, WorldConfig, WorldId, WorldTick, verify_world_invariants,
            };
            let res = ResourceId("unit".to_string());
            let tiers = [10usize, 100, 1_000, 10_000];
            println!("[");
            for (i, &n) in tiers.iter().enumerate() {
                let start = Instant::now();
                let mut w = World::new_empty(WorldConfig::empty_default("bench-001", 2026));
                for id in 0..n as u64 {
                    w.grant_control(ActorId(id), ControlToken(1));
                    let _ = w.enqueue(Command {
                        world_id: WorldId("bench-001".to_string()),
                        branch_id: BranchId("main".to_string()),
                        actor_id: ActorId(id),
                        control_token: ControlToken(1),
                        request_id: RequestId(format!("m-{id}")),
                        due_tick: WorldTick(1),
                        priority: 0,
                        payload: ActionPayload::Mint {
                            to: ActorId(id),
                            resource: res.clone(),
                            amount: 10,
                        },
                    });
                }
                let exec = w.step_to(WorldTick(2)).expect("step_to");
                let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
                verify_world_invariants(&w).expect("invariants");
                let comma = if i + 1 < tiers.len() { "," } else { "" };
                println!(
                    "  {{\"actors\":{n},\"events\":{exec},\"elapsed_ms\":{elapsed_ms:.3},\"digest\":\"{}\"}}{comma}",
                    w.state_digest()
                );
            }
            println!("]");
            ExitCode::SUCCESS
        }
        "ui-snapshot" => {
            use xingshu_api::{ApiExposurePolicy, ApiGateway};
            use xingshu_core::{
                ActionPayload, ActorId, AuthContext, BranchId, Command, ControlToken, EntityId,
                PublicAction, RequestId, ResourceId, RevealTick, World, WorldConfig, WorldId,
                WorldTick,
            };
            let gold = ResourceId("gold".to_string());
            let water = ResourceId("water".to_string());
            let mut w = World::new_empty(WorldConfig::empty_default("ui-demo", 2026));
            w.grant_control(ActorId(1), ControlToken(1));
            for (req, res, amt) in [("m1", &gold, 100), ("m2", &water, 40)] {
                let _ = w.submit_immediate(Command {
                    world_id: WorldId("ui-demo".to_string()),
                    branch_id: BranchId("main".to_string()),
                    actor_id: ActorId(1),
                    control_token: ControlToken(1),
                    request_id: RequestId(req.to_string()),
                    due_tick: WorldTick(0),
                    priority: 0,
                    payload: ActionPayload::Mint {
                        to: ActorId(1),
                        resource: res.clone(),
                        amount: amt,
                    },
                });
            }
            let auth = AuthContext {
                world_id: WorldId("ui-demo".to_string()),
                branch_id: BranchId("main".to_string()),
                actor_id: ActorId(1),
                control_token: ControlToken(1),
            };
            let gw = ApiGateway::new(ApiExposurePolicy::player_default());
            let _ = gw.act(
                &mut w,
                &auth,
                RequestId("spawn-1".to_string()),
                WorldTick(2),
                0,
                PublicAction::SpawnEntity {
                    entity_id: EntityId(1),
                    tag: "farm_plot_north".to_string(),
                },
            );
            let _ = gw.act(
                &mut w,
                &auth,
                RequestId("spawn-2".to_string()),
                WorldTick(4),
                0,
                PublicAction::SpawnEntity {
                    entity_id: EntityId(2),
                    tag: "water_gate".to_string(),
                },
            );
            w.record_delayed_fact(ActorId(1), RevealTick(10), "wilt", "canal alert");
            w.step_to(WorldTick(10)).expect("step_to");
            let view = gw
                .observe_ui(&w, &auth, &[gold, water])
                .expect("observe_ui");
            println!("{}", view.to_json());
            ExitCode::SUCCESS
        }
        "check-path" => {
            let Some(root) = get_arg(&args, "--root") else {
                usage();
                return ExitCode::from(2);
            };
            let Some(rel) = get_arg(&args, "--rel") else {
                usage();
                return ExitCode::from(2);
            };
            match paths::resolve_under_root(std::path::Path::new(root), std::path::Path::new(rel)) {
                Ok(_) => {
                    println!("{{\"ok\":true,\"rel\":\"{}\"}}", json_escape(rel));
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    println!(
                        "{{\"ok\":false,\"code\":\"{}\",\"message\":\"{}\"}}",
                        e.code,
                        json_escape(&e.message)
                    );
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            usage();
            ExitCode::from(2)
        }
    }
}
