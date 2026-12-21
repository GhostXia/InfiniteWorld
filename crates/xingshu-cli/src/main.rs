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
