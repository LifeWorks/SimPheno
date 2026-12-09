//! Port of `Counters_info` (core/siteGraphs/counters_info.ml) without the
//! printers: types, `to_yojson ~filenames` / `of_yojson ~filenames`,
//! `get_counter_sig`, `get_conversion_info`.

use crate::signature::Signatures;
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::json::{of_option, Json};
use kappa_ds::json_read::{annoted_of_yojson, assoc, string_annoted_of_json, to_array, to_int, to_option, type_error, JResult};
use kappa_ds::loc::{string_annoted_to_json, yojson_of_annoted, Annoted, Loc};
use std::rc::Rc;

/// `translate_int`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TranslateInt {
    BasisMinusInput(i64),
}

impl TranslateInt {
    /// `apply_int` (63-bit wrapping subtraction like OCaml `-`).
    pub fn apply(self, i: i64) -> i64 {
        match self {
            TranslateInt::BasisMinusInput(d) => ocaml_wrap(d.wrapping_sub(i)),
        }
    }

    /// `reorder_bounds`: `BASIS_MINUS_INPUT` swaps the bounds.
    pub fn reorder_bounds<A>(self, (i, j): (A, A)) -> (A, A) {
        match self {
            TranslateInt::BasisMinusInput(_) => (j, i),
        }
    }
}

fn ocaml_wrap(x: i64) -> i64 {
    (x << 1) >> 1
}

/// `conversion_info`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ConversionInfo {
    pub from_sig_name: Annoted<String>,
    pub convert_value: TranslateInt,
    pub convert_delta: TranslateInt,
}

/// `origin`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Origin {
    FromOriginalAst,
    FromClteElimination(ConversionInfo),
}

impl Origin {
    /// `apply_origin_to_value`.
    pub fn apply_to_value(&self, i: i64) -> i64 {
        match self {
            Origin::FromOriginalAst => i,
            Origin::FromClteElimination(d) => d.convert_value.apply(i),
        }
    }

    /// `apply_origin_to_delta`.
    pub fn apply_to_delta(&self, i: i64) -> i64 {
        match self {
            Origin::FromOriginalAst => i,
            Origin::FromClteElimination(d) => d.convert_delta.apply(i),
        }
    }
}

/// `Counters_info.counter_sig`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CounterSig {
    pub counter_sig_name: Annoted<String>,
    pub counter_sig_min: Option<Annoted<Option<i64>>>,
    pub counter_sig_max: Option<Annoted<Option<i64>>>,
    pub counter_sig_visible: Origin,
    pub counter_sig_default: i64,
}

/// `Counters_info.t = counter_sig option array array` (agent type, site).
pub type CountersInfo = Vec<Vec<Option<CounterSig>>>;

fn cant_import(s: &str) -> String {
    format!("Not a correct `{s}`: couldn't import from json.")
}

fn int_opt_annoted_opt_to_yojson(files: &[String], x: &Option<Annoted<Option<i64>>>) -> Json {
    of_option(x, |a| yojson_of_annoted(files, a, |o| of_option(o, |i| Json::Int(*i))))
}

fn int_opt_annoted_opt_of_yojson(names: &[Rc<str>], j: &Json) -> JResult<Option<Annoted<Option<i64>>>> {
    to_option(j, |a| annoted_of_yojson(names, a, |o| to_option(o, to_int)))
}

fn conversion_info_to_yojson(files: &[String], c: &ConversionInfo) -> Json {
    let ti = |TranslateInt::BasisMinusInput(i): TranslateInt| Json::Int(i);
    Json::assoc(vec![
        ("from_sig_name", string_annoted_to_json(files, &c.from_sig_name)),
        ("convert_value", ti(c.convert_value)),
        ("convert_delta", ti(c.convert_delta)),
    ])
}

fn conversion_info_of_yojson(names: &[Rc<str>], j: &Json) -> JResult<ConversionInfo> {
    let err = || type_error(&cant_import("conversion_info"), j);
    let Json::Assoc(l) = j else { return Err(err()) };
    let get = |k: &str| assoc(l, k).ok_or_else(err);
    // OCaml: `with _ ->` turns every inner failure into this error
    let inner = || -> JResult<ConversionInfo> {
        Ok(ConversionInfo {
            from_sig_name: string_annoted_of_json(names, get("from_sig_name")?)?,
            convert_value: TranslateInt::BasisMinusInput(to_int(get("convert_value")?)?),
            convert_delta: TranslateInt::BasisMinusInput(to_int(get("convert_delta")?)?),
        })
    };
    inner().map_err(|_| err())
}

fn origin_to_yojson(files: &[String], o: &Origin) -> Json {
    match o {
        Origin::FromOriginalAst => Json::assoc(vec![("from_original_ast", Json::Null)]),
        Origin::FromClteElimination(c) => {
            Json::assoc(vec![("from_clte_elimination", conversion_info_to_yojson(files, c))])
        }
    }
}

fn origin_of_yojson(names: &[Rc<str>], j: &Json) -> JResult<Origin> {
    match j {
        Json::Assoc(l) if l.len() == 1 => match &l[0] {
            (s, Json::Null) if s == "from_original_ast" => Ok(Origin::FromOriginalAst),
            (s, c) if s == "from_clte_elimination" => {
                Ok(Origin::FromClteElimination(conversion_info_of_yojson(names, c)?))
            }
            _ => Err(type_error(&cant_import("origin"), j)),
        },
        _ => Err(type_error(&cant_import("origin"), j)),
    }
}

/// `counter_sig_option_to_yojson ~filenames`.
pub fn counter_sig_option_to_yojson(files: &[String], c: &Option<CounterSig>) -> Json {
    of_option(c, |c| {
        Json::assoc(vec![
            ("counter_sig_name", string_annoted_to_json(files, &c.counter_sig_name)),
            ("counter_sig_min", int_opt_annoted_opt_to_yojson(files, &c.counter_sig_min)),
            ("counter_sig_max", int_opt_annoted_opt_to_yojson(files, &c.counter_sig_max)),
            ("counter_sig_visible", origin_to_yojson(files, &c.counter_sig_visible)),
            ("counter_sig_default", Json::Int(c.counter_sig_default)),
        ])
    })
}

/// `counter_sig_option_of_yojson ~filenames` (OCaml reports every failure
/// inside an object as a `conversion_info` error, sic).
pub fn counter_sig_option_of_yojson(names: &[Rc<str>], j: &Json) -> JResult<Option<CounterSig>> {
    to_option(j, |x| {
        let err = || type_error(&cant_import("conversion_info"), x);
        let Json::Assoc(l) = x else { return Err(err()) };
        let get = |k: &str| assoc(l, k).ok_or_else(err);
        let inner = || -> JResult<CounterSig> {
            Ok(CounterSig {
                counter_sig_name: string_annoted_of_json(names, get("counter_sig_name")?)?,
                counter_sig_min: int_opt_annoted_opt_of_yojson(names, get("counter_sig_min")?)?,
                counter_sig_max: int_opt_annoted_opt_of_yojson(names, get("counter_sig_max")?)?,
                counter_sig_visible: origin_of_yojson(names, get("counter_sig_visible")?)?,
                counter_sig_default: to_int(get("counter_sig_default")?)?,
            })
        };
        inner().map_err(|_| err())
    })
}

/// `Counters_info.to_yojson ~filenames`.
pub fn to_yojson(files: &[String], t: &CountersInfo) -> Json {
    Json::List(
        t.iter()
            .map(|a| Json::List(a.iter().map(|c| counter_sig_option_to_yojson(files, c)).collect()))
            .collect(),
    )
}

/// `Counters_info.of_yojson ~filenames`.
pub fn of_yojson(names: &[Rc<str>], j: &Json) -> JResult<CountersInfo> {
    to_array(j, |a| to_array(a, |c| counter_sig_option_of_yojson(names, c)))
}

/// `Counters_info.get_counter_sig ?except sigs c agent_id site_id`.
pub fn get_counter_sig<'a>(
    except: Option<KappaError>,
    sigs: &Signatures,
    c: &'a CountersInfo,
    agent_id: usize,
    site_id: usize,
) -> KResult<&'a CounterSig> {
    let row = kappa_ds::error::get(c, agent_id)?;
    match kappa_ds::error::get(row, site_id)? {
        Some(cs) => Ok(cs),
        None => {
            // OCaml evaluates the default error (and its printers, which can
            // raise) before looking at `except`
            let site = sigs.site_of_id(agent_id, site_id)?;
            let agent = sigs.agent_of_num(agent_id)?;
            let default =
                KappaError::internal(format!("Site {site} of agent {agent} is not an counter"), &Loc::dummy());
            Err(except.unwrap_or(default))
        }
    }
}

/// `Counters_info.get_conversion_info ?except c`.
pub fn get_conversion_info(except: Option<KappaError>, c: &CounterSig) -> KResult<&ConversionInfo> {
    match &c.counter_sig_visible {
        Origin::FromClteElimination(ci) => Ok(ci),
        Origin::FromOriginalAst => Err(except.unwrap_or_else(|| {
            KappaError::internal("internal error: conversion applyied to an original counter", &Loc::dummy())
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kappa_ds::loc::Position;

    #[test]
    fn json_roundtrip() {
        let files: Vec<String> = vec!["".into(), "a.ka".into()];
        let names: Vec<Rc<str>> = files.iter().map(|s| Rc::from(s.as_str())).collect();
        let l = Loc { file: names[1].clone(), from: Position { line: 1, chr: 2 }, to: Position { line: 1, chr: 3 } };
        let cs = CounterSig {
            counter_sig_name: ("c".into(), l.clone()),
            counter_sig_min: Some((None, l.clone())),
            counter_sig_max: Some((Some(4), Loc::dummy())),
            counter_sig_visible: Origin::FromClteElimination(ConversionInfo {
                from_sig_name: ("d".into(), l),
                convert_value: TranslateInt::BasisMinusInput(3),
                convert_delta: TranslateInt::BasisMinusInput(0),
            }),
            counter_sig_default: 1,
        };
        let t: CountersInfo = vec![vec![None, Some(cs.clone())], vec![]];
        let j = to_yojson(&files, &t);
        assert_eq!(of_yojson(&names, &j).unwrap(), t);
        assert_eq!(
            to_yojson(&files, &vec![vec![Some(CounterSig { counter_sig_visible: Origin::FromOriginalAst, ..cs.clone() })]])
                .to_compact_string(),
            r#"[[{"counter_sig_name":{"val":"c","loc":{"file":1,"bline":1,"bchr":2,"echr":3}},"counter_sig_min":{"val":null,"loc":{"file":1,"bline":1,"bchr":2,"echr":3}},"counter_sig_max":{"val":4},"counter_sig_visible":{"from_original_ast":null},"counter_sig_default":1}]]"#
        );
        assert_eq!(TranslateInt::BasisMinusInput(3).apply(5), -2);
        assert_eq!(TranslateInt::BasisMinusInput(3).reorder_bounds((1, 2)), (2, 1));
        assert!(get_conversion_info(None, &cs).is_ok());
    }
}
