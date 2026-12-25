//! Shared driver of the Phase 4a differential tests: a Rust replay of the
//! oracle's `sitegraph` command (dev/oracle/kappa_oracle.ml) and random
//! op-sequence generators.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_ds::error::{KResult, KappaError};
use kappa_ds::json_read::parse;
use kappa_ds::map::Map;
use kappa_ds::nbr::Nbr;
use kappa_ds::renaming::Renaming;
use kappa_ds::set::Set;
use kappa_grammar::configuration::Period;
use kappa_sim::counter::Counter;
use kappa_sim::expr_interpreter::{value_alg, value_bool, Getters};
use kappa_sim::instances::Instances;
use kappa_sim::roots::ModCcsCache;
use kappa_sitegraph::edges::{Edges, Path};
use kappa_sitegraph::navigation::{self, Arrow};
use kappa_sitegraph::signature::Signatures;
use kappa_sitegraph::user_graph::string_of_connected_component;
use kappa_terms::matching::{self, Matching, ObsAcc};
use kappa_terms::model::Model;
use kappa_terms::pattern::depset_to_yojson;
use ocaml_compat::int63;
use ocaml_compat::lockstep::rng_fingerprint;
use ocaml_compat::random::State;
use oracle_client::fbits;
use serde_json::{json, Value};
use std::path::{Path as FPath, PathBuf};

pub fn repo_root() -> PathBuf {
    FPath::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

/// Every `.ka` file of the repository (sorted, absolute).
pub fn corpus() -> Vec<String> {
    fn walk(dir: &FPath, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if !matches!(name.as_str(), "_build" | "node_modules" | "target" | ".git" | ".claude"
                        // the fuzzer's regression models (own test,
                        // kasim/tests/fuzz_regressions.rs): adding one must
                        // not shift the corpus-derived cases of these tests
                        | "fuzz_regressions"
                        // KaDE regression models (dev/oracle/kade_models)
                        | "kade_models") {
                    walk(&p, out);
                }
            } else if name.ends_with(".ka") {
                out.push(p.to_string_lossy().to_string());
            }
        }
    }
    let mut v = Vec::new();
    walk(&repo_root(), &mut v);
    v.sort();
    v
}

pub struct SplitMix(pub u64);
impl SplitMix {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
    pub fn chance(&mut self, pct: usize) -> bool {
        self.below(100) < pct
    }
    pub fn float(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

pub fn exn(e: &KappaError) -> Value {
    match e {
        KappaError::InvalidArgument(s) => json!(["Invalid_argument", s]),
        KappaError::Failure(s) => json!(["Failure", s]),
        KappaError::NotFound => json!(["Not_found"]),
        KappaError::InternalError(m, _) => json!(["Internal_Error", kappa_ds::json::esc_bytes(m)]),
        KappaError::MalformedDecl(m, _) => json!(["Malformed_Decl", kappa_ds::json::esc_bytes(m)]),
        KappaError::Exn(s) if s.starts_with("Assert_failure") || s.ends_with(": Assertion failed") => json!(["Assert_failure"]),
        KappaError::Exn(s) if s == "Renaming.Undefined" => json!(["Undefined"]),
        KappaError::Exn(s) if s == "Renaming.Clashing" => json!(["Clashing"]),
        KappaError::Exn(s) if s == "Division_by_zero" => json!(["Division_by_zero"]),
        e => json!(["exn", e.to_string()]),
    }
}

fn kjson(j: &kappa_ds::json::Json) -> Value {
    serde_json::from_str(&j.to_compact_string()).unwrap()
}

fn j_pair((a, b): (usize, usize)) -> Value {
    json!([a, b])
}

fn j_opt(o: Option<usize>) -> Value {
    o.map_or(Value::Null, |x| json!(x))
}

fn j_renaming(r: &Renaming) -> KResult<Value> {
    Ok(Value::Array(r.to_list()?.into_iter().map(j_pair).collect()))
}

fn j_shape(s: &Set<usize>) -> Value {
    Value::Array(s.shape().into_iter().map(|(v, h)| json!([v, h])).collect())
}

fn j_coll(c: &kappa_ds::int_collection::IntCollection) -> Value {
    json!(c.as_slice())
}

fn j_path(p: &Path) -> Value {
    Value::Array(
        p.iter().map(|(((a, ta), s), ((b, tb), t))| json!([[[a, ta], s], [[b, tb], t]])).collect(),
    )
}

pub fn j_nbr(n: Nbr) -> Value {
    match n {
        Nbr::I(i) => json!(["I", i]),
        Nbr::I64(i) => json!(["I64", i.to_string()]),
        Nbr::F(f) => json!(["F", fbits(f)]),
    }
}

fn to_f(v: &Value) -> f64 {
    match v {
        Value::String(s) => f64::from_bits(u64::from_str_radix(s, 16).unwrap()),
        Value::Number(n) => n.as_f64().unwrap(),
        _ => panic!("float expected"),
    }
}

fn nbr_of(v: &Value) -> Nbr {
    let a = v.as_array().unwrap();
    match a[0].as_str().unwrap() {
        "I" => Nbr::I(a[1].as_i64().unwrap()),
        "I64" => Nbr::I64(a[1].as_str().unwrap().parse().unwrap()),
        _ => Nbr::F(to_f(&a[1])),
    }
}

pub fn counter_of(v: &Value) -> Counter {
    let fo = |k: &str| if v[k].is_null() { None } else { Some(to_f(&v[k])) };
    let io = |k: &str| v[k].as_i64();
    let pp = v["plot_period"].as_array().unwrap();
    let period = if pp[0] == "DE" { Period::DE(pp[1].as_i64().unwrap()) } else { Period::DT(to_f(&pp[1])) };
    Counter::create(fo("init_t"), io("init_e"), fo("max_time"), io("max_event"), period, v["nb_rules"].as_u64().unwrap() as usize)
}

fn jinfo(i: kappa_sim::counter::SimulationInfo) -> Value {
    json!([i.story_id, fbits(i.story_time), i.story_event])
}

pub fn counter_op(c: &mut Counter, op: &Value) -> KResult<Value> {
    let a = op.as_array().unwrap();
    let r = |i: usize| a[i].as_u64().unwrap() as usize;
    let jfo = |x: Option<f64>| x.map_or(Value::Null, fbits);
    Ok(match a[0].as_str().unwrap() {
        "advance" => json!(c.one_time_advance(to_f(&a[1]))),
        "constructive" => json!(c.one_constructive_event(r(1))?),
        "clash" => json!(c.one_clashing_instance_event(r(1))?),
        "no_unary" => json!(c.one_no_more_unary_event(r(1))?),
        "no_binary" => json!(c.one_no_more_binary_event(r(1))?),
        "correction" => json!(c.one_time_correction_event(if a[1].is_null() { None } else { Some(nbr_of(&a[1])) })),
        "blocked" => json!(c.one_blocked_event()),
        "inc_stories" => {
            c.inc_stories();
            Value::Null
        }
        "next_story" => jinfo(c.next_story()),
        "fill" => {
            let mut l = Vec::new();
            c.fill(to_f(&a[1]), &mut |c2, t| l.push(json!([fbits(t), fbits(c2.current_time())])))?;
            Value::Array(l)
        }
        "set_max_time" => {
            c.set_max_time(if a[1].is_null() { None } else { Some(to_f(&a[1])) });
            Value::Null
        }
        "set_max_events" => {
            c.set_max_events(a[1].as_i64());
            Value::Null
        }
        "reinit" => {
            c.reinitialize();
            Value::Null
        }
        "state" => {
            let mut f = ocaml_compat::format::Formatter::new();
            c.print_efficiency(&mut f);
            f.print_flush();
            json!([
                fbits(c.current_time()),
                c.current_event(),
                c.current_story(),
                c.nb_null_event(),
                c.consecutive_blocked(),
                jfo(c.time_ratio()),
                jfo(c.event_ratio()),
                c.tracked_events(),
                c.positive_plot_period(),
                jinfo(c.current_simulation_info()),
                jinfo(c.next_step_simulation_info()),
                c.get_efficiency().string_of_t(),
                kappa_ds::json::esc_bytes(&f.take_buffer()),
            ])
        }
        "consecutive" => json!(c.consecutive_null_event(r(1))?),
        o => panic!("unknown counter op {o}"),
    })
}

pub enum Last {
    None,
    Merge(Option<(usize, usize)>),
    Split(Option<(usize, usize)>),
}

/// The Rust side of the oracle's `sitegraph` command.
pub struct Ctx<'m> {
    pub sigs: &'m Signatures,
    pub model: Option<&'m Model>,
    pub g: Edges,
    pub insts: Option<Instances>,
    pub unary: Set<usize>,
    pub mod_conn: ModCcsCache,
    pub last: Last,
    pub counter: Counter,
    pub tokens: Vec<Nbr>,
    pub rs: State,
}

impl<'m> Ctx<'m> {
    pub fn new(sigs: &'m Signatures, model: Option<&'m Model>, ccs: bool, seed: &[i64]) -> Ctx<'m> {
        Ctx {
            sigs,
            model,
            g: Edges::empty(ccs),
            insts: model.map(|m| Instances::empty(m.domain())),
            unary: model.map(|m| m.unary_patterns().unwrap()).unwrap_or_default(),
            mod_conn: ModCcsCache::create(32),
            last: Last::None,
            counter: Counter::create(None, None, None, None, Period::DE(1), 1),
            tokens: Vec::new(),
            rs: State::make(seed),
        }
    }

    fn model(&self) -> KResult<&'m Model> {
        self.model.ok_or_else(|| KappaError::Failure("no model".into()))
    }

    fn insts(&mut self) -> KResult<&mut Instances> {
        self.insts.as_mut().ok_or_else(|| KappaError::Failure("no model".into()))
    }

    /// Run one op: `[result or exn, lockstep hash]` like the oracle.
    pub fn run(&mut self, op: &Value) -> Value {
        let r = match self.op(op) {
            Ok(v) => json!([v]),
            Err(e) => exn(&e),
        };
        json!([r, self.g.lockstep_hash()])
    }

    pub fn op(&mut self, op: &Value) -> KResult<Value> {
        let a = op.as_array().unwrap();
        let u = |i: usize| a[i].as_u64().unwrap() as usize;
        let agents = |v: &Value| -> Vec<(usize, usize)> {
            v.as_array().unwrap().iter().map(|x| (x[0].as_u64().unwrap() as usize, x[1].as_u64().unwrap() as usize)).collect()
        };
        let pats = |v: &Value| -> Vec<usize> { v.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect() };
        let sigs = self.sigs;
        Ok(match a[0].as_str().unwrap() {
            "add_agent" => {
                let id = if a.len() > 2 { Some(u(2)) } else { None };
                json!(self.g.add_agent(id, sigs, u(1))?)
            }
            "add_free" => {
                self.g.add_free(u(1), u(2))?;
                Value::Null
            }
            "add_internal" => {
                self.g.add_internal(u(1), u(2), u(3))?;
                Value::Null
            }
            "add_link" => {
                let o = self.g.add_link((u(1), u(2)), u(3), (u(4), u(5)), u(6))?;
                self.last = Last::Merge(o);
                o.map_or(Value::Null, j_pair)
            }
            "remove_agent" => {
                self.g.remove_agent(u(1))?;
                Value::Null
            }
            "remove_free" => {
                self.g.remove_free(u(1), u(2))?;
                Value::Null
            }
            "remove_internal" => json!(self.g.remove_internal(u(1), u(2))?),
            "remove_link" => {
                let o = self.g.remove_link(u(1), u(2), u(3), u(4))?;
                self.last = Last::Split(o);
                o.map_or(Value::Null, j_pair)
            }
            "is_agent" => json!(self.g.is_agent((u(1), u(2)))?),
            "is_agent_id" => json!(self.g.is_agent_id(u(1))?),
            "is_free" => json!(self.g.is_free(u(1), u(2))?),
            "is_internal" => json!(self.g.is_internal(u(1), u(2), u(3))?),
            "link_exists" => json!(self.g.link_exists(u(1), u(2), u(3), u(4))?),
            "exists_fresh" => j_opt(self.g.exists_fresh(u(1), u(2), u(3), u(4))?),
            "link_destination" => match self.g.link_destination(u(1), u(2))? {
                None => Value::Null,
                Some((ag, s)) => json!([[ag.0, ag.1], s]),
            },
            "get_internal" => json!(self.g.get_internal(u(1), u(2))?),
            "get_sites" => json!(self.g.get_sites(u(1))?),
            "get_sort" => json!(self.g.get_sort(u(1))?),
            "get_cc" => j_opt(self.g.get_connected_component(u(1))?),
            "same_cc" => json!(self.g.in_same_connected_component(u(1), u(2))?),
            "neighbors" => {
                let mut l = Vec::new();
                self.g.iter_neighbors(u(1), |x| l.push(j_pair(x)))?;
                Value::Array(l)
            }
            "all_agents" => {
                let t = a[1].as_i64().unwrap();
                j_coll(&self.g.all_agents_where(|(_, ty)| Ok(t < 0 || ty as i64 == t))?)
            }
            "stats" => json!(self.g.stats().nb_agents),
            "species" => json!(string_of_connected_component(&self.g.species(false, sigs, u(1))?)),
            "snapshot" => {
                let raw = a[1].as_bool().unwrap();
                Value::Array(
                    self.g
                        .build_user_snapshot(false, raw, sigs)?
                        .into_iter()
                        .map(|(n, cc)| json!([n, string_of_connected_component(&cc)]))
                        .collect(),
                )
            }
            "are_connected" => {
                let d = a[1].as_i64();
                match self.g.are_connected(d, &agents(&a[2]), &agents(&a[3]))? {
                    None => Value::Null,
                    Some(p) => j_path(&p),
                }
            }
            "is_valid_path" => {
                let p: Path = a[1]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|st| {
                        let x = |v: &Value| ((v[0][0].as_u64().unwrap() as usize, v[0][1].as_u64().unwrap() as usize), v[1].as_u64().unwrap() as usize);
                        (x(&st[0]), x(&st[1]))
                    })
                    .collect();
                json!(self.g.is_valid_path(&p)?)
            }
            "roots_of" => j_coll(&matching::roots_of(false, self.model()?.domain(), &self.g, u(1))?),
            "reconstruct_renaming" => j_renaming(&matching::reconstruct_renaming(false, self.model()?.domain(), &self.g, u(1), u(2))?)?,
            "is_root_of" => json!(matching::is_root_of(false, self.model()?.domain(), &self.g, (u(1), u(2)), u(3))?),
            "concretize" => {
                let nav = self.model()?.domain().to_navigation(u(3))?;
                match navigation::concretize(false, (u(1), u(2)), &self.g, &nav)? {
                    None => Value::Null,
                    Some(l) => Value::Array(
                        l.into_iter()
                            .map(|((x, s), ar)| {
                                let ar = match ar {
                                    Arrow::ToNothing => Value::Null,
                                    Arrow::ToInternal(i) => json!(i),
                                    Arrow::ToNode((y, t)) => json!([y, t]),
                                };
                                json!([[x, s], ar])
                            })
                            .collect(),
                    ),
                }
            }
            "check_edges" => {
                let nav = self.model()?.domain().to_navigation(u(1))?;
                let inj = Renaming::empty();
                let mut root = Some((u(2), u(3)));
                let mut out = Vec::new();
                for st in &nav {
                    let ok = navigation::imperative_edge_is_valid(false, root, &inj, &self.g, st)?;
                    root = None;
                    out.push(json!([ok, j_renaming(&inj)?]));
                }
                Value::Array(out)
            }
            "obs_sweep" => {
                let dom = self.model()?.domain();
                let mut acc = ObsAcc::empty();
                let ags: Vec<i64> = self.g.all_agents_where(|_| Ok(true))?.as_slice().to_vec();
                let mut err = Value::Null;
                let g = &self.g;
                let step = |acc: &mut ObsAcc, f: &mut dyn FnMut(&mut ObsAcc) -> KResult<()>| -> KResult<()> {
                    let mut a2 = acc.clone();
                    f(&mut a2)?;
                    *acc = a2;
                    Ok(())
                };
                let r = (|| -> KResult<()> {
                    for &ag in &ags {
                        let ag = ag as usize;
                        let node = (ag, g.get_sort(ag)?);
                        step(&mut acc, &mut |a| matching::observables_from_agent(dom, g, a, node))?;
                        for s in 0..g.get_sites(ag)? {
                            match g.link_destination(ag, s)? {
                                Some((n2, s2)) => step(&mut acc, &mut |a| {
                                    matching::observables_from_link(false, dom, g, a, node, s, n2, s2)
                                })?,
                                None => step(&mut acc, &mut |a| matching::observables_from_free(false, dom, g, a, node, s))?,
                            }
                            match g.get_internal(ag, s) {
                                Ok(v) => step(&mut acc, &mut |a| {
                                    matching::observables_from_internal(false, dom, g, a, node, s, v)
                                })?,
                                Err(KappaError::Failure(_)) => {}
                                Err(e) => return Err(e),
                            }
                        }
                    }
                    Ok(())
                })();
                if let Err(e) = r {
                    err = exn(&e);
                }
                json!([
                    acc.obs_in_list_order().map(|(p, (r, t))| json!([p, r, t])).collect::<Vec<_>>(),
                    kjson(&depset_to_yojson(&acc.deps)),
                    err
                ])
            }
            "rule_instances" => {
                let m = self.model()?;
                let dom = m.domain();
                let ccs = m.rules.get(u(1)).ok_or_else(KappaError::index_out_of_bounds)?.connected_components.clone();
                let mut roots = Vec::new();
                for &cc in &ccs {
                    roots.push(matching::roots_of(false, dom, &self.g, cc)?.as_slice().to_vec());
                }
                let lim = u(2);
                let mut out = Vec::new();
                #[allow(clippy::too_many_arguments)]
                fn go(
                    k: usize,
                    m: Option<Matching>,
                    acc: &mut Vec<i64>,
                    ccs: &[usize],
                    roots: &[Vec<i64>],
                    dom: &kappa_terms::pattern::Env,
                    g: &Edges,
                    lim: usize,
                    out: &mut Vec<Value>,
                ) -> KResult<()> {
                    if out.len() >= lim {
                        return Ok(());
                    }
                    if k == ccs.len() {
                        let mj = match &m {
                            None => Value::Null,
                            Some(m) => j_matching(dom, ccs, m)?,
                        };
                        out.push(json!([acc.clone(), mj]));
                        return Ok(());
                    }
                    for &root in &roots[k] {
                        let m2 = match &m {
                            None => None,
                            Some(m) => matching::reconstruct(false, dom, g, m, k, ccs[k], root as usize)?,
                        };
                        acc.push(root);
                        go(k + 1, m2, acc, ccs, roots, dom, g, lim, out)?;
                        acc.pop();
                    }
                    Ok(())
                }
                go(0, Some(Matching::empty()), &mut Vec::new(), &ccs, &roots, dom, &self.g, lim, &mut out)?;
                Value::Array(out)
            }
            "incorporate" => {
                let c = matching::roots_of(false, self.model()?.domain(), &self.g, u(1))?;
                self.insts()?.incorporate_extra_pattern(u(1), c);
                Value::Null
            }
            "update_roots" => {
                let add = a[1].as_bool().unwrap();
                let insts = self.insts.as_mut().unwrap();
                insts.update_roots(add, &self.unary, &self.g, &mut self.mod_conn, u(2), u(3))?;
                Value::Null
            }
            "apply_last" => {
                let insts = self.insts.as_mut().unwrap();
                match self.last {
                    Last::None => {}
                    Last::Merge(o) => insts.merge_cc(Some(&mut self.mod_conn), o),
                    Last::Split(o) => insts.break_apart_cc(&self.g, Some(&mut self.mod_conn), o)?,
                }
                Value::Null
            }
            "merge_cc" => {
                let insts = self.insts.as_mut().unwrap();
                insts.merge_cc(Some(&mut self.mod_conn), Some((u(1), u(2))));
                Value::Null
            }
            "break_apart" => {
                let insts = self.insts.as_mut().unwrap();
                insts.break_apart_cc(&self.g, Some(&mut self.mod_conn), Some((u(1), u(2))))?;
                Value::Null
            }
            "is_valid" => json!(self.insts()?.is_valid(u(1), u(2))),
            "number" => json!(self.insts()?.number_of_instances(&pats(&a[1]))),
            "unary_count" => json!(self.insts()?.number_of_unary_instances_in_cc((u(1), u(2)), u(3))),
            "pick_unary" => {
                let insts = self.insts.as_ref().unwrap();
                let (x, y) = insts.pick_unary_instance_in_cc(&mut self.rs, (u(1), u(2)), u(3));
                json!([x, y])
            }
            "fold_picked" => {
                let insts = self.insts.as_ref().unwrap();
                let r = insts.fold_picked_instance(&mut self.rs, &pats(&a[1]), Vec::new(), |k, p, r, mut acc| {
                    acc.push(json!([k, p, r]));
                    Ok(Some(acc))
                })?;
                r.map_or(Value::Null, Value::Array)
            }
            "fold_instances" => {
                let excp = a[2].as_array().map(|x| (x[0].as_u64().unwrap() as usize, x[1].as_u64().unwrap() as usize));
                let l = self.insts()?.fold_instances(excp, &pats(&a[1]), Vec::new(), &mut |tab, mut acc| {
                    acc.push(json!(tab));
                    Ok(acc)
                })?;
                Value::Array(l)
            }
            "fold_unary" => {
                let l = self.insts()?.fold_unary_instances((u(1), u(2)), Vec::new(), &mut |(x, y), mut acc| {
                    acc.push(json!([x, y]));
                    Ok(acc)
                })?;
                Value::Array(l)
            }
            "of_pattern" => j_coll(self.insts()?.roots.of_pattern(u(1))),
            "of_unary" => Value::Array(
                self.insts()?.roots.of_unary_pattern(u(1)).bindings().iter().map(|(cc, s)| json!([cc, j_shape(s)])).collect(),
            ),
            "mod_conn" => json!(self.mod_conn.fold(Vec::new(), |k, _, mut acc| {
                acc.push(k);
                acc
            })),
            "rng" => json!(rng_fingerprint(&self.rs)),
            "set_counter" => {
                self.counter = counter_of(&a[1]);
                Value::Null
            }
            "counter_op" => counter_op(&mut self.counter, &a[1])?,
            "set_tokens" => {
                self.tokens = a[1].as_array().unwrap().iter().map(nbr_of).collect();
                Value::Null
            }
            "eval_all" => {
                let m = self.model()?;
                let time = if a[1].is_null() { None } else { Some(to_f(&a[1])) };
                let insts = self.insts.as_ref().unwrap();
                let tokens = &self.tokens;
                let get_alg = |i: usize| m.get_alg(i).cloned();
                let get_mix = |l: &[Vec<usize>]| -> KResult<Nbr> {
                    Ok(Nbr::I(l.iter().fold(0, |ac, x| int63::add(ac, insts.number_of_instances(x)))))
                };
                let get_tok = |k: usize| tokens.get(k).copied().ok_or_else(KappaError::index_out_of_bounds);
                let g = Getters { get_alg: &get_alg, get_mix: &get_mix, get_tok: &get_tok };
                let c = &self.counter;
                let ev = |x| match value_alg(c, time, &g, x) {
                    Ok(n) => j_nbr(n),
                    Err(e) => exn(&e),
                };
                let evb = |x| match value_bool(c, time, &g, x) {
                    Ok(b) => json!(b),
                    Err(e) => exn(&e),
                };
                json!([
                    (0..m.algs.size()).map(|k| ev(m.get_alg(k).unwrap())).collect::<Vec<_>>(),
                    m.observables.iter().map(|x| ev(&x.0)).collect::<Vec<_>>(),
                    m.rules.iter().map(|r| ev(&r.rate.0)).collect::<Vec<_>>(),
                    m.interventions.iter().map(|p| json!([evb(&p.precondition.0), evb(&p.repeat.0)])).collect::<Vec<_>>(),
                ])
            }
            o => panic!("unknown op {o}"),
        })
    }
}

fn j_matching(dom: &kappa_terms::pattern::Env, ccs: &[usize], m: &Matching) -> KResult<Value> {
    let mut l = Vec::new();
    for (i, r) in m.map.bindings() {
        l.push(json!([i, j_renaming(&r)?]));
    }
    let ewt = matching::elements_with_types(dom, ccs, m)?;
    Ok(json!([
        l,
        j_shape(&m.co),
        ewt.iter().map(|v| v.iter().map(|x| j_pair(*x)).collect::<Vec<_>>()).collect::<Vec<_>>()
    ]))
}

// ---------------------------------------------------------------------------
// Generators
// ---------------------------------------------------------------------------

/// Records ops and applies them to the Rust side at once (generation reads
/// the Rust state, which must equal the OCaml one).
/// `species`/`snapshot` ops kept out of oracle sequences (UB-19, see `Rec::emit`).
pub static UB19_SKIPPED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub struct Rec<'a, 'm> {
    pub ctx: &'a mut Ctx<'m>,
    pub ops: Vec<Value>,
    pub res: Vec<Value>,
    /// only operations that keep the graph valid
    pub safe: bool,
}

impl Rec<'_, '_> {
    pub fn emit(&mut self, op: Value) -> Value {
        let r = self.ctx.run(&op);
        // UB-19 (fixed in Rust): on a cyclic counter chain the unpatched
        // OCaml `species`/`snapshot` recurse until the stack overflows, and
        // the native oracle does not reliably turn that into
        // `Stack_overflow` (it can die with SIGSEGV, losing the whole
        // sequence); Rust raises `Internal_Error "Cyclic chain of counter
        // agents"`, as the patched OCaml (dev/oracle/known_diffs/UB-19.patch)
        // does. Keep such ops out of the oracle sequence.
        if matches!(op[0].as_str(), Some("species" | "snapshot"))
            && r[0][0] == "Internal_Error"
            && r[0][1].as_str().is_some_and(|m| m.contains("Cyclic chain of counter agents"))
        {
            UB19_SKIPPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return r;
        }
        self.ops.push(op);
        self.res.push(r.clone());
        r
    }

    fn live(&self) -> Vec<usize> {
        self.ctx.g.all_agents_where(|_| Ok(true)).map(|c| c.as_slice().iter().map(|x| *x as usize).collect()).unwrap_or_default()
    }

    fn sort(&self, a: usize) -> usize {
        self.ctx.g.get_sort(a).unwrap_or(0)
    }

    fn sites(&self, a: usize) -> usize {
        self.ctx.g.get_sites(a).unwrap_or(0)
    }

    fn top(&self) -> usize {
        self.live().into_iter().max().map_or(0, |x| x + 1)
    }

    fn free_sites(&self, a: usize) -> Vec<usize> {
        (0..self.sites(a)).filter(|&s| matches!(self.ctx.g.link_destination(a, s), Ok(None))).collect()
    }

    fn bound_sites(&self, a: usize) -> Vec<(usize, (usize, usize), usize)> {
        (0..self.sites(a))
            .filter_map(|s| match self.ctx.g.link_destination(a, s) {
                Ok(Some(((b, _), t))) => Some((s, (b, self.sort(b)), t)),
                _ => None,
            })
            .collect()
    }

    pub fn make_agent(&mut self, g: &mut SplitMix) {
        let n = self.ctx.sigs.size();
        if n == 0 {
            return;
        }
        let ty = g.below(n);
        let op = if !self.safe && g.chance(8) {
            let id = if g.chance(70) { self.top() + g.below(3) } else { g.below(self.top() + 3) };
            json!(["add_agent", ty, id])
        } else {
            json!(["add_agent", ty])
        };
        let r = self.emit(op);
        if let Some(id) = r[0][0].as_u64() {
            let id = id as usize;
            let ar = self.ctx.sigs.arity(ty).unwrap_or(0);
            for s in 0..ar {
                self.emit(json!(["add_free", id, s]));
                let k = self.ctx.sigs.internal_states_number(ty, s).unwrap_or(0);
                if k > 0 {
                    self.emit(json!(["add_internal", id, s, g.below(k)]));
                }
            }
        }
    }

    pub fn mutate(&mut self, g: &mut SplitMix) {
        let live = self.live();
        if live.is_empty() || g.chance(15) {
            self.make_agent(g);
            return;
        }
        let pick = |g: &mut SplitMix| live[g.below(live.len())];
        match g.below(10) {
            0..=3 => {
                // link two free sites
                for _ in 0..6 {
                    let (a, b) = (pick(g), pick(g));
                    let (fa, fb) = (self.free_sites(a), self.free_sites(b));
                    if fa.is_empty() || fb.is_empty() {
                        continue;
                    }
                    let (s, t) = (fa[g.below(fa.len())], fb[g.below(fb.len())]);
                    if a == b && s == t {
                        continue;
                    }
                    let (ta, tb) = if !self.safe && g.chance(3) {
                        (g.below(self.ctx.sigs.size() + 1), self.sort(b))
                    } else {
                        (self.sort(a), self.sort(b))
                    };
                    if g.chance(50) {
                        self.emit(json!(["remove_free", a, s]));
                        self.emit(json!(["remove_free", b, t]));
                    }
                    self.emit(json!(["add_link", a, ta, s, b, tb, t]));
                    break;
                }
            }
            4 | 5 => {
                let a = pick(g);
                let bs = self.bound_sites(a);
                if let Some(&(s, (b, _), t)) = bs.get(g.below(bs.len().max(1))) {
                    self.emit(json!(["remove_link", a, s, b, t]));
                    self.emit(json!(["add_free", a, s]));
                    self.emit(json!(["add_free", b, t]));
                }
            }
            6 => {
                let a = pick(g);
                if self.safe || g.chance(75) {
                    for (s, (b, _), t) in self.bound_sites(a) {
                        if b != a {
                            self.emit(json!(["remove_link", a, s, b, t]));
                            self.emit(json!(["add_free", b, t]));
                        }
                    }
                }
                self.emit(json!(["remove_agent", a]));
            }
            7 | 8 => {
                let a = pick(g);
                let ty = self.sort(a);
                let n = self.sites(a);
                if n > 0 {
                    let s = g.below(n);
                    let k = self.ctx.sigs.internal_states_number(ty, s).unwrap_or(0);
                    if k > 0 {
                        self.emit(json!(["remove_internal", a, s]));
                        self.emit(json!(["add_internal", a, s, g.below(k)]));
                    }
                }
            }
            _ => self.make_agent(g),
        }
    }

    pub fn invalid(&mut self, g: &mut SplitMix) {
        let m = self.top() + 3;
        let mut r = || g.below(m);
        let names = [
            "add_free", "add_internal", "add_link", "remove_agent", "remove_free", "remove_internal", "remove_link",
            "is_free", "is_internal", "link_exists", "exists_fresh", "link_destination", "get_internal", "get_sort",
            "get_sites", "is_agent_id", "get_cc",
        ];
        let n = names[r() % names.len()];
        let op = match n {
            "add_free" | "remove_free" | "remove_internal" | "is_free" | "link_destination" | "get_internal" => {
                json!([n, r(), r() % 6])
            }
            "add_internal" => json!([n, r(), r() % 6, r() % 4]),
            "add_link" => json!([n, r(), r() % 4, r() % 6, r(), r() % 4, r() % 6]),
            "remove_link" | "link_exists" | "exists_fresh" => json!([n, r(), r() % 6, r(), r() % 6]),
            "is_internal" => json!([n, r() % 4, r(), r() % 6]),
            _ => json!([n, r()]),
        };
        self.emit(op);
    }

    /// A query with arbitrary (often invalid) arguments: no mutation.
    pub fn invalid_query(&mut self, g: &mut SplitMix) {
        let m = self.top() + 3;
        let mut r = || g.below(m);
        let names = ["is_free", "is_internal", "link_exists", "exists_fresh", "link_destination", "get_internal", "get_sort", "get_sites", "is_agent_id", "get_cc", "species"];
        let n = names[r() % names.len()];
        let op = match n {
            "is_free" | "link_destination" | "get_internal" => json!([n, r(), r() % 6]),
            "link_exists" | "exists_fresh" => json!([n, r(), r() % 6, r(), r() % 6]),
            "is_internal" => json!([n, r() % 4, r(), r() % 6]),
            _ => json!([n, r()]),
        };
        self.emit(op);
    }

    pub fn query(&mut self, g: &mut SplitMix) {
        let live = self.live();
        let top = self.top() + 2;
        let a = if live.is_empty() || g.chance(10) { g.below(top) } else { live[g.below(live.len())] };
        let b = if live.is_empty() || g.chance(10) { g.below(top) } else { live[g.below(live.len())] };
        let n = self.sites(a).max(1);
        let s = g.below(n);
        let ta = self.sort(a);
        let op = match g.below(20) {
            0 => json!(["is_agent", a, ta]),
            1 => json!(["is_agent_id", a]),
            2 => json!(["is_free", a, s]),
            3 => json!(["is_internal", g.below(3), a, s]),
            4 => json!(["link_exists", a, s, b, g.below(self.sites(b).max(1))]),
            5 => json!(["exists_fresh", a, s, self.sort(b), g.below(self.sites(b).max(1))]),
            6 => json!(["link_destination", a, s]),
            7 => json!(["get_internal", a, s]),
            8 => json!(["get_sites", a]),
            9 => json!(["get_sort", a]),
            10 => json!(["get_cc", a]),
            11 => json!(["same_cc", a, b]),
            12 => json!(["neighbors", a]),
            13 => json!(["all_agents", g.below(self.ctx.sigs.size() + 1) as i64 - 1]),
            14 => json!(["stats"]),
            15 => json!(["species", a]),
            16 => json!(["snapshot", g.chance(50)]),
            17 | 18 => {
                let xs: Vec<Value> = (0..1 + g.below(2))
                    .map(|_| {
                        let x = if live.is_empty() { 0 } else { live[g.below(live.len())] };
                        json!([x, self.sort(x)])
                    })
                    .collect();
                let ys: Vec<Value> = (0..1 + g.below(2))
                    .map(|_| {
                        let x = if live.is_empty() { 0 } else { live[g.below(live.len())] };
                        json!([x, self.sort(x)])
                    })
                    .collect();
                let d = if g.chance(50) { Value::Null } else { json!(g.below(4)) };
                let r = self.emit(json!(["are_connected", d, xs, ys]));
                if let Some(p) = r[0][0].as_array() {
                    if !p.is_empty() {
                        self.emit(json!(["is_valid_path", p]));
                    }
                }
                return;
            }
            _ => json!(["is_valid_path", [[[[a, ta], s], [[b, self.sort(b)], 0]]]]),
        };
        self.emit(op);
    }
}

/// Compare the Rust results with the oracle's; panics with the first
/// difference.
pub fn compare(tag: &str, ops: &[Value], rust: &[Value], ocaml: &Value) {
    let o = ocaml["results"].as_array().unwrap_or_else(|| panic!("{tag}: oracle answered {ocaml}"));
    assert_eq!(o.len(), rust.len(), "{tag}: lengths");
    for (k, (r, x)) in rust.iter().zip(o.iter()).enumerate() {
        if r != x {
            let from = k.saturating_sub(12);
            panic!(
                "{tag}: op #{k} {}\n rust  {r}\n ocaml {x}\n previous ops: {}",
                ops[k],
                serde_json::to_string(&ops[from..k]).unwrap()
            );
        }
    }
}

/// Signature JSON text (as `Signature.to_json`), read back by the oracle.
pub fn sig_text(sigs: &Signatures) -> String {
    sigs.to_json().to_compact_string()
}

pub fn parse_kjson(s: &str) -> kappa_ds::json::Json {
    parse(s).unwrap()
}

pub fn unused(_: Map<usize, usize>) {}
