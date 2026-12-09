use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: trace-diff <left.jsonl> <right.jsonl>");
        return ExitCode::from(2);
    }
    let read = |p: &str| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"));
    let (a, b) = match (read(&args[1]), read(&args[2])) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let o = trace_diff::compare(&a, &b);
    print!("{}", trace_diff::render(&o));
    if matches!(o, trace_diff::Outcome::Identical { .. }) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
