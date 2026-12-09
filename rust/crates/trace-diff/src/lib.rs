//! Compare two lockstep traces (docs/rust-rewrite/LOCKSTEP.md) and explain the
//! first divergence.

use serde_json::Value;

/// Fields in the order they are produced within one iteration: the first
/// differing one in this order is the most informative.
pub const FIELD_ORDER: &[&str] = &[
    "start",
    "ev0",
    "t0",
    "activity",
    "rd",
    "dt",
    "pick",
    "outcome",
    "ev",
    "t",
    "null_events",
    "rng",
    "graph",
    "activities",
];

/// Fields that may be sampled ("-") with KAPPA_LOCKSTEP_EVERY.
const SAMPLED: &[&str] = &["graph", "activities"];

#[derive(Debug, Clone, PartialEq)]
pub struct FieldDiff {
    pub field: String,
    pub left: Value,
    pub right: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Identical { lines: usize },
    /// One trace is a strict prefix of the other.
    LengthMismatch { common: usize, left: usize, right: usize },
    Diverged {
        /// 0-based line index (= loop iteration)
        line: usize,
        diffs: Vec<FieldDiff>,
        /// last line index < `line` where graph/activities were compared and equal
        last_full_check: Option<usize>,
    },
    Malformed { side: &'static str, line: usize, msg: String },
}

fn is_sampled_out(v: &Value) -> bool {
    v.as_str() == Some("-")
}

/// Compare two iterations; sampled fields are compared only when both present.
pub fn diff_lines(a: &Value, b: &Value) -> Vec<FieldDiff> {
    let mut out = Vec::new();
    for &f in FIELD_ORDER {
        let (x, y) = (a.get(f).unwrap_or(&Value::Null), b.get(f).unwrap_or(&Value::Null));
        if SAMPLED.contains(&f) && (is_sampled_out(x) || is_sampled_out(y)) {
            continue;
        }
        // floats are ["hex","decimal"]: compare only the exact hex part
        let (xc, yc) = (exact(x), exact(y));
        if xc != yc {
            out.push(FieldDiff { field: f.to_string(), left: x.clone(), right: y.clone() });
        }
    }
    out
}

fn exact(v: &Value) -> &Value {
    match v.as_array() {
        Some(a) if a.len() == 2 && a.iter().all(Value::is_string) => &a[0],
        _ => v,
    }
}

pub fn compare(left: &str, right: &str) -> Outcome {
    let parse = |side: &'static str, text: &str| -> Result<Vec<Value>, Outcome> {
        text.lines()
            .filter(|l| !l.trim().is_empty())
            .enumerate()
            .map(|(i, l)| {
                serde_json::from_str(l).map_err(|e| Outcome::Malformed {
                    side,
                    line: i,
                    msg: e.to_string(),
                })
            })
            .collect()
    };
    let a = match parse("left", left) {
        Ok(v) => v,
        Err(o) => return o,
    };
    let b = match parse("right", right) {
        Ok(v) => v,
        Err(o) => return o,
    };
    let mut last_full_check = None;
    for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
        let diffs = diff_lines(x, y);
        if !diffs.is_empty() {
            return Outcome::Diverged { line: i, diffs, last_full_check };
        }
        let full = |v: &Value| SAMPLED.iter().all(|f| !v.get(*f).map(is_sampled_out).unwrap_or(true));
        if full(x) && full(y) {
            last_full_check = Some(i);
        }
    }
    if a.len() != b.len() {
        Outcome::LengthMismatch { common: a.len().min(b.len()), left: a.len(), right: b.len() }
    } else {
        Outcome::Identical { lines: a.len() }
    }
}

/// Human explanation of where to look, following LOCKSTEP.md.
pub fn hint(diffs: &[FieldDiff]) -> &'static str {
    let first = diffs.first().map(|d| d.field.as_str()).unwrap_or("");
    let only = |f: &str| diffs.len() == 1 && diffs[0].field == f;
    match first {
        "start" => "a run header differs: different command line, or one simulator performed a different number of iterations in the previous run",
        "ev0" | "t0" => "state before this iteration already differs: Counter / previous iteration bookkeeping",
        "activity" => "total activity differs although the previous line matched: \
                       Random_tree layout/weights (D2) or rate evaluation; rerun with KAPPA_LOCKSTEP_EVERY=1",
        "rd" => "different uniform draw: RNG state diverged before this iteration (draw count) or float(); check `rng` of previous line",
        "dt" => "dt = |log rd / activity| differs with equal inputs: float evaluation order / libm",
        "pick" => {
            if diffs.iter().any(|d| d.field == "pick" && d.left.get("rule") != d.right.get("rule")) {
                "different rule picked from equal activity: Random_tree.random (D2) or tree slot layout"
            } else {
                "same rule, different instance: instance selection (Instances/Roots, IntCollection D4, ValMap D5, unary candidates, List_util.random D6)"
            }
        }
        "outcome" => "same pick, different outcome: clash detection / blocked / corrected logic in apply_given_instance",
        "ev" | "t" | "null_events" => "Counter update after the event",
        "rng" if only("rng") => "same visible result but a different number of random draws: \
                                 clash/null-event retry paths, unary path, rejection loops",
        "rng" => "random draws differ (and more)",
        "graph" => "rule application (actions, side effects, agent creation, free ids) or token update; \
                    if sampled, bisect with KAPPA_LOCKSTEP_EVERY=1 since the last full check",
        "activities" => "graph equal but rule activities differ: incremental instance update \
                         (update_outdated_activities) or rate evaluation",
        _ => "unknown field",
    }
}

pub fn render(o: &Outcome) -> String {
    match o {
        Outcome::Identical { lines } => format!("identical ({lines} iterations)\n"),
        Outcome::LengthMismatch { common, left, right } => format!(
            "identical for {common} iterations, then lengths differ (left {left}, right {right}): \
             stopping condition / end of simulation differs\n"
        ),
        Outcome::Malformed { side, line, msg } => format!("malformed {side} trace at line {}: {msg}", line + 1),
        Outcome::Diverged { line, diffs, last_full_check } => {
            let mut s = format!("first divergence at iteration {} (line {})\n", line, line + 1);
            for d in diffs {
                s.push_str(&format!("  {:<12} left={}  right={}\n", d.field, d.left, d.right));
            }
            match last_full_check {
                Some(k) => s.push_str(&format!(
                    "  last iteration with matching graph+activities hashes: {k}\n"
                )),
                None => s.push_str("  no earlier full-state check matched (or none was sampled)\n"),
            }
            s.push_str(&format!("  hint: {}\n", hint(diffs)));
            s
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn line(rule: i64, rng: &str, graph: &str) -> String {
        format!(
            r#"{{"ev0":0,"t0":["0000000000000000","0"],"activity":["3ff0000000000000","1"],"rd":["3fe0000000000000","0.5"],"dt":["3fe62e42fefa39ef","0.69"],"pick":{{"rule":{rule},"unary":false,"roots":[1]}},"outcome":"success","ev":1,"t":["3fe62e42fefa39ef","0.69"],"null_events":0,"rng":"{rng}","graph":"{graph}","activities":"a"}}"#
        )
    }

    #[test]
    fn identical() {
        let t = format!("{}\n{}\n", line(1, "r", "g"), line(2, "r2", "g2"));
        assert_eq!(compare(&t, &t), Outcome::Identical { lines: 2 });
    }

    #[test]
    fn rule_divergence_reported_first() {
        let a = format!("{}\n{}\n", line(1, "r", "g"), line(2, "r2", "g2"));
        let b = format!("{}\n{}\n", line(1, "r", "g"), line(3, "r2", "gX"));
        match compare(&a, &b) {
            Outcome::Diverged { line, diffs, last_full_check } => {
                assert_eq!(line, 1);
                assert_eq!(diffs[0].field, "pick");
                assert_eq!(last_full_check, Some(0));
                assert!(hint(&diffs).contains("Random_tree"));
            }
            o => panic!("{o:?}"),
        }
    }

    #[test]
    fn sampled_fields_skipped() {
        let a = line(1, "r", "-");
        let b = line(1, "r", "g");
        assert_eq!(compare(&a, &b), Outcome::Identical { lines: 1 });
    }

    #[test]
    fn decimal_part_of_float_ignored() {
        let a = line(1, "r", "g");
        let b = a.replace("\"0.69\"", "\"0.6900\"");
        assert_eq!(compare(&a, &b), Outcome::Identical { lines: 1 });
    }

    #[test]
    fn rng_only_hint() {
        let a = line(1, "r", "g");
        let b = line(1, "q", "g");
        match compare(&a, &b) {
            Outcome::Diverged { diffs, .. } => assert!(hint(&diffs).contains("number of random draws")),
            o => panic!("{o:?}"),
        }
    }

    #[test]
    fn prefix_is_length_mismatch() {
        let a = format!("{}\n{}\n", line(1, "r", "g"), line(2, "r2", "g2"));
        let b = line(1, "r", "g");
        assert!(matches!(compare(&a, &b), Outcome::LengthMismatch { common: 1, .. }));
    }
}
