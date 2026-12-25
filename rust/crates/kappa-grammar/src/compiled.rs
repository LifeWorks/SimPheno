//! `LKappa_compiler.ast_compiled_data` and its JSON as written by the
//! oracle's `compile` command (`ast_compiled_to_json` /
//! `compiled_compil_to_json` in dev/oracle/kappa_oracle.ml): the compil
//! after `LKappa_compiler.compil_of_ast`, with integer ids, `LKappa` rules
//! and `Raw_mixture` initial states.
//!
//! OCaml has no reader for this format; [`AstCompiledData::of_json`] is the
//! exact inverse of [`AstCompiledData::to_json`] (in particular it undoes the
//! array reversal of `Contact_map.to_yojson`; the rules are read with
//! `LKappa.rule_of_json`, whose unary-rate radius takes the file table since
//! the UB-14 fix).

use crate::ast::{
    agent_sig_of_json, agent_sig_to_json, AgentSig, Compil, InitT, ModifExpr, Names, PExpr, Perturbation, RuleDef,
};
use kappa_ds::json::{of_bool, of_list, of_option, of_pair, of_triple, Json};
use kappa_ds::json_read::{
    annoted_of_yojson, assoc_or, of_map, string_annoted_of_json, to_array, to_bool, to_int, to_list, to_map,
    to_option, to_pair, to_string, to_triple, type_error, JResult,
};
use kappa_ds::loc::{string_annoted_to_json, yojson_of_annoted, Annoted, Loc};
use kappa_ds::named_decls::NamedDecls;
use kappa_ds::nbr::Nbr;
use kappa_sitegraph::counters_info::{self, CountersInfo};
use kappa_sitegraph::signature::Signatures;
use kappa_terms::alg_expr::{annoted_bool_of_yojson, annoted_bool_to_yojson, AlgExpr, BoolExpr};
use kappa_terms::contact_map::{self, ContactMap};
use kappa_terms::lkappa::{
    annoted_lalg_expr_of_json, annoted_lalg_expr_to_json, rule_mixture_of_json, rule_mixture_to_json,
    rule_of_json, rule_to_json, string_guard_option_of_json, string_guard_option_to_json, Rule, RuleMixture,
};
use kappa_terms::primitives::{print_expr_of_yojson, print_expr_to_yojson, DinKind};
use kappa_terms::raw_mixture::{self, RawMixture};
use std::collections::BTreeMap;
use std::rc::Rc;

/// The compiled `Ast.compil`:
/// `(agent, agent_sig, LKappa.rule_agent list, Raw_mixture.t, int, LKappa.rule) compil`.
pub type CompiledCompil = Compil<AgentSig, RuleMixture, RawMixture, usize, Rule, Rc<[RuleDef<Rule>]>>;
pub type CompiledModif = ModifExpr<RuleMixture, usize, Rule>;
pub type CompiledPerturbation = Perturbation<RuleMixture, usize, Rule>;

/// `LKappa_compiler.ast_compiled_data`.
#[derive(Debug, Clone, PartialEq)]
pub struct AstCompiledData {
    pub agents_sig: Signatures,
    pub contact_map: ContactMap,
    pub counters_info: CountersInfo,
    pub token_names: NamedDecls<()>,
    /// `int Mods.StringMap.t`
    pub alg_vars_finder: BTreeMap<String, usize>,
    /// alg vars with forbidden constant propagation
    pub updated_alg_vars: Vec<usize>,
    pub result: CompiledCompil,
}

fn id_json(i: &usize) -> Json {
    Json::Int(*i as i64)
}

fn to_id(j: &Json) -> JResult<usize> {
    let i = to_int(j)?;
    usize::try_from(i).map_err(|_| type_error("Not a valid id", j))
}

fn fbits(f: f64) -> Json {
    Json::String(format!("{:016x}", f.to_bits()))
}

fn of_fbits(j: &Json) -> JResult<f64> {
    match j {
        Json::String(s) if s.len() == 16 => {
            u64::from_str_radix(s, 16).map(f64::from_bits).map_err(|_| type_error("Not float bits", j))
        }
        x => Err(type_error("Not float bits", x)),
    }
}

/// The file index of a compil: `"" :: c.filenames`.
pub fn files_of<AS, P, Mx, Id, R, Rs>(c: &Compil<AS, P, Mx, Id, R, Rs>) -> Vec<String> {
    let mut files = vec![String::new()];
    files.extend(c.filenames.iter().cloned());
    files
}

/// Writers and readers sharing the file tables.
struct W<'a> {
    files: &'a [String],
}

impl W<'_> {
    fn mix(&self, m: &RuleMixture) -> Json {
        rule_mixture_to_json(self.files, m)
    }
    fn alg(&self, e: &Annoted<AlgExpr<RuleMixture, usize>>) -> Json {
        annoted_lalg_expr_to_json(self.files, e)
    }
    fn balg(&self, e: &Annoted<BoolExpr<RuleMixture, usize>>) -> Json {
        annoted_bool_to_yojson(self.files, &|m: &RuleMixture| self.mix(m), &id_json, e)
    }
    fn pe(&self, p: &PExpr<RuleMixture, usize>) -> Json {
        print_expr_to_yojson(self.files, &|m: &RuleMixture| self.mix(m), &id_json, p)
    }
    fn pes(&self, l: &[PExpr<RuleMixture, usize>]) -> Vec<Json> {
        l.iter().map(|p| self.pe(p)).collect()
    }
    fn sa(&self, s: &Annoted<String>) -> Json {
        string_annoted_to_json(self.files, s)
    }
    fn ia(&self, i: &Annoted<usize>) -> Json {
        yojson_of_annoted(self.files, i, id_json)
    }
    fn unit_at(&self, pos: &Loc) -> Json {
        yojson_of_annoted(self.files, &((), pos.clone()), |()| Json::Null)
    }
    fn amix(&self, m: &Annoted<RuleMixture>) -> Json {
        yojson_of_annoted(self.files, m, |m| self.mix(m))
    }

    fn modif(&self, m: &CompiledModif) -> Json {
        let tagged = |tag: &str, l: &[PExpr<RuleMixture, usize>]| {
            let mut v = vec![Json::str(tag)];
            v.extend(self.pes(l));
            Json::List(v)
        };
        match m {
            ModifExpr::Apply(a, (r, pos)) => Json::List(vec![
                Json::str("APPLY"),
                self.alg(a),
                rule_to_json(self.files, &None, r),
                self.unit_at(pos),
            ]),
            ModifExpr::Update(id, a) => Json::List(vec![Json::str("UPDATE"), self.ia(id), self.alg(a)]),
            ModifExpr::Stop(l) => tagged("STOP", l),
            ModifExpr::Snapshot(raw, l) => tagged(if *raw { "RAW_SNAPSHOT" } else { "SNAPSHOT" }, l),
            ModifExpr::Print(file, e) => {
                Json::List(vec![Json::str("PRINT"), Json::List(self.pes(file)), Json::List(self.pes(e))])
            }
            ModifExpr::PlotEntry => Json::str("PLOTENTRY"),
            ModifExpr::CflowLabel(b, id) => Json::List(vec![Json::str("CFLOWLABEL"), Json::Bool(*b), self.sa(id)]),
            ModifExpr::CflowMix(b, m) => Json::List(vec![Json::str("CFLOW"), Json::Bool(*b), self.amix(m)]),
            ModifExpr::Din(k, file) => Json::List(vec![Json::str("DIN"), k.to_yojson(), Json::List(self.pes(file))]),
            ModifExpr::DinOff(file) => tagged("DINOFF", file),
            ModifExpr::SpeciesOf(b, l, m) => {
                Json::List(vec![Json::str("SPECIES_OF"), Json::Bool(*b), Json::List(self.pes(l)), self.amix(m)])
            }
        }
    }

    fn compil(&self, c: &CompiledCompil) -> Json {
        let files = self.files;
        let triple = |(a, b, c): &(Annoted<usize>, Annoted<usize>, Annoted<usize>)| {
            of_triple(self.ia(a), self.ia(b), self.ia(c))
        };
        Json::assoc(vec![
            ("filenames", of_list(files, |s| Json::str(s.as_str()))),
            ("signatures", of_list(&c.signatures, |a| agent_sig_to_json(files, a))),
            ("tokens", of_list(&c.tokens, |t| self.sa(t))),
            ("variables", of_list(&c.variables, |(n, e)| of_pair(self.sa(n), self.alg(e)))),
            (
                "rules",
                of_list(&c.rules, |(lab, guard, (r, pos))| {
                    Json::List(vec![of_option(lab, |l| self.sa(l)), rule_to_json(files, guard, r), self.unit_at(pos)])
                }),
            ),
            ("observables", of_list(&c.observables, |e| self.alg(e))),
            (
                "init",
                of_list(&c.init, |(guard, a, i)| {
                    let it = match i {
                        InitT::InitMix(m) => Json::List(vec![
                            Json::str("mixture"),
                            yojson_of_annoted(files, m, |m| raw_mixture::to_json(m)),
                        ]),
                        InitT::InitTok(t) => Json::List(vec![Json::str("token"), of_list(t, |x| self.ia(x))]),
                    };
                    Json::List(vec![string_guard_option_to_json(files, guard), self.alg(a), it])
                }),
            ),
            (
                "perturbations",
                of_list(&c.perturbations, |p| {
                    yojson_of_annoted(files, p, |(alarm, pre, ms, post)| {
                        Json::List(vec![
                            of_option(alarm, |n| n.to_yojson()),
                            of_option(pre, |b| self.balg(b)),
                            of_list(ms, |m| self.modif(m)),
                            of_option(post, |b| self.balg(b)),
                        ])
                    })
                }),
            ),
            (
                "configurations",
                of_list(&c.configurations, |(n, l)| of_pair(self.sa(n), of_list(l, |x| self.sa(x)))),
            ),
            (
                "volumes",
                of_list(&c.volumes, |(a, f, b)| Json::List(vec![Json::str(a.as_str()), fbits(*f), Json::str(b.as_str())])),
            ),
            ("guard_param_values", of_map(&c.guard_param_values, |s| Json::str(s.as_str()), |b| of_bool(*b))),
            ("conflicts", of_list(&c.conflicts, triple)),
            ("sequential_bonds", of_list(&c.sequential_bonds, triple)),
        ])
    }
}

struct R<'a> {
    names: &'a Names,
}

impl R<'_> {
    fn mix(&self, j: &Json) -> JResult<RuleMixture> {
        rule_mixture_of_json(self.names, j)
    }
    fn alg(&self, j: &Json) -> JResult<Annoted<AlgExpr<RuleMixture, usize>>> {
        annoted_lalg_expr_of_json(self.names, j)
    }
    fn balg(&self, j: &Json) -> JResult<Annoted<BoolExpr<RuleMixture, usize>>> {
        annoted_bool_of_yojson(self.names, &|m| self.mix(m), &to_id, j)
    }
    fn pe(&self, j: &Json) -> JResult<PExpr<RuleMixture, usize>> {
        print_expr_of_yojson(self.names, &|m| self.mix(m), &to_id, j)
    }
    fn pes(&self, l: &[Json]) -> JResult<Vec<PExpr<RuleMixture, usize>>> {
        l.iter().map(|p| self.pe(p)).collect()
    }
    fn pel(&self, j: &Json) -> JResult<Vec<PExpr<RuleMixture, usize>>> {
        to_list(j, |p| self.pe(p))
    }
    fn sa(&self, j: &Json) -> JResult<Annoted<String>> {
        string_annoted_of_json(self.names, j)
    }
    fn ia(&self, j: &Json) -> JResult<Annoted<usize>> {
        annoted_of_yojson(self.names, j, to_id)
    }
    fn pos(&self, j: &Json) -> JResult<Loc> {
        annoted_of_yojson(self.names, j, |x| match x {
            Json::Null => Ok(()),
            x => Err(type_error("Expected null", x)),
        })
        .map(|((), l)| l)
    }
    fn amix(&self, j: &Json) -> JResult<Annoted<RuleMixture>> {
        annoted_of_yojson(self.names, j, |m| self.mix(m))
    }
    /// A rule written with guard `None` (APPLY).
    fn rule(&self, j: &Json) -> JResult<Rule> {
        match rule_of_json(self.names, j)? {
            (None, r) => Ok(r),
            (Some(_), _) => Err(type_error("Unexpected guard", j)),
        }
    }

    fn modif(&self, j: &Json) -> JResult<CompiledModif> {
        let bad = || type_error("Invalid compiled modification", j);
        match j {
            Json::String(s) if s == "PLOTENTRY" => Ok(ModifExpr::PlotEntry),
            Json::List(l) => {
                let Some(Json::String(tag)) = l.first() else { return Err(bad()) };
                match (tag.as_str(), &l[1..]) {
                    ("APPLY", [a, r, pos]) => Ok(ModifExpr::Apply(self.alg(a)?, (self.rule(r)?, self.pos(pos)?))),
                    ("UPDATE", [id, a]) => Ok(ModifExpr::Update(self.ia(id)?, self.alg(a)?)),
                    ("STOP", rest) => Ok(ModifExpr::Stop(self.pes(rest)?)),
                    ("SNAPSHOT", rest) => Ok(ModifExpr::Snapshot(false, self.pes(rest)?)),
                    ("RAW_SNAPSHOT", rest) => Ok(ModifExpr::Snapshot(true, self.pes(rest)?)),
                    ("PRINT", [file, e]) => Ok(ModifExpr::Print(self.pel(file)?, self.pel(e)?)),
                    ("CFLOWLABEL", [Json::Bool(b), id]) => Ok(ModifExpr::CflowLabel(*b, self.sa(id)?)),
                    ("CFLOW", [Json::Bool(b), m]) => Ok(ModifExpr::CflowMix(*b, self.amix(m)?)),
                    ("DIN", [k, file]) => Ok(ModifExpr::Din(DinKind::of_yojson(k)?, self.pel(file)?)),
                    ("DINOFF", rest) => Ok(ModifExpr::DinOff(self.pes(rest)?)),
                    ("SPECIES_OF", [Json::Bool(b), l, m]) => {
                        Ok(ModifExpr::SpeciesOf(*b, self.pel(l)?, self.amix(m)?))
                    }
                    _ => Err(bad()),
                }
            }
            _ => Err(bad()),
        }
    }

    fn perturbation(&self, j: &Json) -> JResult<CompiledPerturbation> {
        annoted_of_yojson(self.names, j, |x| match x {
            Json::List(l) if l.len() == 4 => Ok((
                to_option(&l[0], Nbr::of_yojson)?,
                to_option(&l[1], |b| self.balg(b))?,
                to_list(&l[2], |m| self.modif(m))?,
                to_option(&l[3], |b| self.balg(b))?,
            )),
            x => Err(type_error("Not a perturbation", x)),
        })
    }

    fn init(&self, j: &Json) -> JResult<InitT<RawMixture, usize>> {
        match j {
            Json::List(l) if l.len() == 2 => match &l[0] {
                Json::String(s) if s == "mixture" => {
                    Ok(InitT::InitMix(annoted_of_yojson(self.names, &l[1], raw_mixture::of_json)?))
                }
                Json::String(s) if s == "token" => Ok(InitT::InitTok(to_list(&l[1], |x| self.ia(x))?)),
                _ => Err(type_error("Invalid init", j)),
            },
            x => Err(type_error("Invalid init", x)),
        }
    }

    fn triple(&self, j: &Json) -> JResult<(Annoted<usize>, Annoted<usize>, Annoted<usize>)> {
        to_triple(j, |a| self.ia(a), |b| self.ia(b), |c| self.ia(c))
    }
}

/// `compiled_compil_to_json` of the oracle.
pub fn compiled_compil_to_json(c: &CompiledCompil) -> Json {
    let files = files_of(c);
    W { files: &files }.compil(c)
}

/// Reader of [`compiled_compil_to_json`].
pub fn compiled_compil_of_json(j: &Json) -> JResult<CompiledCompil> {
    const NF: &str = "Incorrect compiled compil";
    let Json::Assoc(l) = j else { return Err(type_error(NF, j)) };
    let get = |k: &str| assoc_or(l, k, NF, j);
    let names: Vec<Rc<str>> = to_array(get("filenames")?, |x| to_string(x).map(|s| Rc::from(s.as_str())))?;
    let Some((_, rest)) = names.split_first() else { return Err(type_error(NF, j)) };
    let r = R { names: &names };
    let names = names.as_slice();
    Ok(Compil {
        filenames: rest.iter().map(|s| s.to_string()).collect(),
        signatures: to_list(get("signatures")?, |a| agent_sig_of_json(names, a))?,
        tokens: to_list(get("tokens")?, |t| r.sa(t))?,
        variables: to_list(get("variables")?, |x| to_pair(x, |n| r.sa(n), |e| r.alg(e)))?,
        rules: to_list(get("rules")?, |x| match x {
            Json::List(t) if t.len() == 3 => {
                let lab = to_option(&t[0], |s| r.sa(s))?;
                let (guard, rule) = rule_of_json(names, &t[1])?;
                Ok((lab, guard, (rule, r.pos(&t[2])?)))
            }
            x => Err(type_error("Invalid compiled rule", x)),
        })?
        .into(),
        observables: to_list(get("observables")?, |e| r.alg(e))?,
        init: to_list(get("init")?, |x| match x {
            Json::List(t) if t.len() == 3 => {
                Ok((string_guard_option_of_json(names, &t[0])?, r.alg(&t[1])?, r.init(&t[2])?))
            }
            x => Err(type_error("Invalid compiled init", x)),
        })?,
        perturbations: to_list(get("perturbations")?, |p| r.perturbation(p))?,
        configurations: to_list(get("configurations")?, |x| to_pair(x, |n| r.sa(n), |v| to_list(v, |s| r.sa(s))))?,
        volumes: to_list(get("volumes")?, |x| match x {
            Json::List(v) => match v.as_slice() {
                [Json::String(a), f, Json::String(b)] => Ok((a.clone(), of_fbits(f)?, b.clone())),
                _ => Err(type_error("Invalid volume", x)),
            },
            x => Err(type_error("Invalid volume", x)),
        })?,
        guard_param_values: to_map(get("guard_param_values")?, to_string, to_bool)?,
        conflicts: to_list(get("conflicts")?, |t| r.triple(t))?,
        sequential_bonds: to_list(get("sequential_bonds")?, |t| r.triple(t))?,
    })
}

impl AstCompiledData {
    /// `ast_compiled_to_json` of the oracle.
    pub fn to_json(&self) -> Json {
        let files = files_of(&self.result);
        Json::assoc(vec![
            ("agents_sig", self.agents_sig.to_json()),
            ("contact_map", contact_map::to_yojson(&self.contact_map)),
            ("counters_info", counters_info::to_yojson(&files, &self.counters_info)),
            ("token_names", self.token_names.to_json(|()| Json::Null)),
            ("alg_vars_finder", of_map(&self.alg_vars_finder, |s| Json::str(s.as_str()), id_json)),
            ("updated_alg_vars", of_list(&self.updated_alg_vars, id_json)),
            ("result", compiled_compil_to_json(&self.result)),
        ])
    }

    /// Reader of [`AstCompiledData::to_json`].
    pub fn of_json(j: &Json) -> JResult<AstCompiledData> {
        const NF: &str = "Incorrect ast_compiled_data";
        let Json::Assoc(l) = j else { return Err(type_error(NF, j)) };
        let get = |k: &str| assoc_or(l, k, NF, j);
        let result = compiled_compil_of_json(get("result")?)?;
        let names: Vec<Rc<str>> = files_of(&result).iter().map(|s| Rc::from(s.as_str())).collect();
        Ok(AstCompiledData {
            agents_sig: Signatures::of_json(get("agents_sig")?)?,
            contact_map: contact_map::of_yojson_fixed(get("contact_map")?)?,
            counters_info: counters_info::of_yojson(&names, get("counters_info")?)?,
            token_names: NamedDecls::of_json(get("token_names")?, |x| match x {
                Json::Null => Ok(()),
                x => Err(type_error("Expected null", x)),
            })?,
            alg_vars_finder: to_map(get("alg_vars_finder")?, to_string, to_id)?,
            updated_alg_vars: to_list(get("updated_alg_vars")?, to_id)?,
            result,
        })
    }
}
