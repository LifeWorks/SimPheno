//! Port of `Agent` (core/siteGraphs/agent.ml): `t = agent_id * agent_type`,
//! JSON and the printers (`print`, `print_site`, `print_internal`).
//! Integers that OCaml may hold negative (read from a malformed trace) are
//! stored wrapped in `usize` and printed back as `i64`.

use kappa_ds::json::Json;
use kappa_ds::json_read::{type_error, JResult};
use std::cmp::Ordering;

/// `Agent.t`: `(id, sort)`.
pub type Agent = (usize, usize);

/// `Agent.make ~id ~sort`.
pub fn make(id: usize, sort: usize) -> Agent {
    (id, sort)
}

/// `Agent.sort`.
pub fn sort(a: &Agent) -> usize {
    a.1
}

/// `Agent.id`.
pub fn id(a: &Agent) -> usize {
    a.0
}

/// `Agent.compare`: by id only.
pub fn compare(a: &Agent, b: &Agent) -> Ordering {
    a.0.cmp(&b.0)
}

/// `Agent.json_dictionnary`.
pub const JSON_DICTIONNARY: &str = "\"agent\":{\"id\":0,\"type\":1}";

/// `Agent.to_json`: `[id, type]`.
pub fn to_json(a: &Agent) -> Json {
    Json::List(vec![Json::Int(a.0 as i64), Json::Int(a.1 as i64)])
}

/// `Agent.of_json`.
pub fn of_json(j: &Json) -> JResult<Agent> {
    match j {
        Json::List(l) => match l.as_slice() {
            [Json::Int(id), Json::Int(ty)] if *id >= 0 && *ty >= 0 => Ok((*id as usize, *ty as usize)),
            _ => Err(type_error("Invalid agent", j)),
        },
        x => Err(type_error("Invalid agent", x)),
    }
}

/// `Agent.print ?sigs ~with_id f (i, ty)`
pub fn print(
    f: &mut ocaml_compat::format::Formatter,
    sigs: Option<&crate::signature::Signatures>,
    with_id: bool,
    (i, ty): &Agent,
) -> kappa_ds::error::KResult<()> {
    match sigs {
        Some(sigs) => {
            sigs.print_agent(f, *ty)?;
            if with_id {
                f.print_string(format!("/*{}*/", *i as i64));
            }
        }
        None => f.print_string(format!("n{}", *i as i64)),
    }
    Ok(())
}

/// `Agent.print_site ?sigs (i, agent) f id`
pub fn print_site(
    f: &mut ocaml_compat::format::Formatter,
    sigs: Option<&crate::signature::Signatures>,
    (i, agent): &Agent,
    id: usize,
) -> kappa_ds::error::KResult<()> {
    match sigs {
        Some(sigs) => sigs.print_site(f, *agent, id),
        None => {
            f.print_string(format!("n{}s{}", *i as i64, id as i64));
            Ok(())
        }
    }
}

/// `Agent.print_internal ?sigs (i, agent) site f id`
pub fn print_internal(
    f: &mut ocaml_compat::format::Formatter,
    sigs: Option<&crate::signature::Signatures>,
    (i, agent): &Agent,
    site: usize,
    id: usize,
) -> kappa_ds::error::KResult<()> {
    match sigs {
        Some(sigs) => sigs.print_site_internal_state(f, *agent, site, Some(id)),
        None => {
            f.print_string(format!("n{}s{}~{}", *i as i64, site as i64, id as i64));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json() {
        let a = make(3, 1);
        assert_eq!(to_json(&a).to_compact_string(), "[3,1]");
        assert_eq!(of_json(&to_json(&a)).unwrap(), a);
        assert!(of_json(&Json::List(vec![Json::Int(1)])).is_err());
        assert_eq!(compare(&(1, 9), &(1, 0)), Ordering::Equal);
    }
}
