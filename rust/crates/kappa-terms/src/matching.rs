//! The parts of `Matching` (core/term/matching.ml) needed at compile time:
//! the `Matching.Agent` places. The matching functions themselves need the
//! runtime graph (`Edges`) and come with the simulator.

use kappa_ds::error::KResult;
use kappa_ds::json::Json;
use kappa_ds::json_read::{type_error, JResult};
use kappa_ds::renaming::Renaming;
use kappa_sitegraph::agent::{self, Agent as SAgent};

/// `Matching.Agent.t`: `Existing (agent, cc_id)` or `Fresh (type, id)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Place {
    Existing(SAgent, usize),
    Fresh(usize, usize),
}

impl Place {
    /// `Matching.Agent.rename ~debug_mode id inj`
    pub fn rename(&self, debug_mode: bool, id: usize, inj: &Renaming) -> KResult<Place> {
        match self {
            Place::Existing((n_id, n_ty), id2) if *id2 == id => {
                Ok(Place::Existing((inj.apply(debug_mode, *n_id)?, *n_ty), *id2))
            }
            x => Ok(*x),
        }
    }

    pub fn get_type(&self) -> usize {
        match self {
            Place::Existing(n, _) => n.1,
            Place::Fresh(i, _) => *i,
        }
    }

    pub fn get_id(&self) -> usize {
        match self {
            Place::Existing(n, _) => n.0,
            Place::Fresh(_, i) => *i,
        }
    }

    pub fn is_fresh(&self) -> bool {
        matches!(self, Place::Fresh(..))
    }

    /// `Matching.Agent.to_yojson` (OCaml labels the fields of `Fresh (ty, id)`
    /// `"id"` then `"type"`, and the cc id of `Existing` `"type"`)
    pub fn to_yojson(&self) -> Json {
        match self {
            Place::Existing(n, ty) => Json::assoc(vec![(
                "Existing",
                Json::List(vec![
                    Json::assoc(vec![("agent", agent::to_json(n))]),
                    Json::assoc(vec![("type", Json::Int(*ty as i64))]),
                ]),
            )]),
            Place::Fresh(id, ty) => Json::assoc(vec![(
                "Fresh",
                Json::assoc(vec![("id", Json::Int(*id as i64)), ("type", Json::Int(*ty as i64))]),
            )]),
        }
    }

    /// `Matching.Agent.of_yojson`
    pub fn of_yojson(j: &Json) -> JResult<Place> {
        let nn = |x: &Json| match x {
            Json::Int(i) if *i >= 0 => Ok(*i as usize),
            x => Err(type_error("Invalid agent", x)),
        };
        if let Json::Assoc(l) = j {
            if let [(k, v)] = l.as_slice() {
                match (k.as_str(), v) {
                    ("Existing", Json::List(list)) => {
                        if let [Json::Assoc(a), Json::Assoc(t)] = list.as_slice() {
                            if let ([(ka, a)], [(kt, t)]) = (a.as_slice(), t.as_slice()) {
                                if ka == "agent" && kt == "type" && matches!(t, Json::Int(_)) {
                                    return Ok(Place::Existing(agent::of_json(a)?, nn(t)?));
                                }
                            }
                        }
                        return Err(type_error("Invalid agent", list.first().unwrap_or(&Json::Null)));
                    }
                    ("Fresh", Json::Assoc(a)) => {
                        if let [(ki, i), (kt, t)] = a.as_slice() {
                            if ki == "id" && kt == "type" {
                                return Ok(Place::Fresh(nn(i)?, nn(t)?));
                            }
                        }
                        return Err(type_error("Invalid agent", v));
                    }
                    _ => {}
                }
            }
        }
        Err(type_error("Invalid agent", j))
    }
}
