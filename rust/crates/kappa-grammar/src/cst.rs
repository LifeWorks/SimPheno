//! Port of `Cst` (core/grammar/cst.ml): folding parsed instructions into a
//! `compil`.

use crate::ast::{Compil, Instruction};
use kappa_ds::loc::Loc;
use kappa_ds::logical_formulae::Formula;
use kappa_terms::alg_expr::AlgExpr;
use kappa_terms::lkappa::Guard;

/// `Cst.add_working_set_guard`: `@rule-k`, conjoined in front of an existing
/// guard.
pub fn add_working_set_guard(guard: Option<Guard<String>>, k: i64, loc: &Loc) -> (Option<Guard<String>>, String) {
    let guard_name = format!("@rule-{k}");
    let guard_param = Formula::P((guard_name.clone(), loc.clone()));
    match guard {
        None => (Some(guard_param), guard_name),
        Some(g) => (Some(Formula::And(Box::new(guard_param), Box::new(g))), guard_name),
    }
}

/// An instruction as handed to `append_to_ast_compil`: inline, or boxed as
/// the syntax-4 parser keeps them (`internal_memory`), so the parse driver
/// does not unbox the whole model into a second `Vec` first.
pub trait InstrItem<AS, P, Mx, R> {
    fn instr(&self) -> &Instruction<AS, P, Mx, String, R>;
    fn into_instr(self) -> Instruction<AS, P, Mx, String, R>;
}

impl<AS, P, Mx, R> InstrItem<AS, P, Mx, R> for Instruction<AS, P, Mx, String, R> {
    fn instr(&self) -> &Instruction<AS, P, Mx, String, R> {
        self
    }
    fn into_instr(self) -> Instruction<AS, P, Mx, String, R> {
        self
    }
}

impl<AS, P, Mx, R> InstrItem<AS, P, Mx, R> for Box<Instruction<AS, P, Mx, String, R>> {
    fn instr(&self) -> &Instruction<AS, P, Mx, String, R> {
        self
    }
    fn into_instr(self) -> Instruction<AS, P, Mx, String, R> {
        *self
    }
}

/// OCaml prepends each new item (`x :: r.field`) while folding in source
/// order; `new_in_order` holds the new items in that processing order.
fn prepend_all<T>(old: Vec<T>, new_in_order: Vec<T>) -> Vec<T> {
    if new_in_order.is_empty() {
        return old;
    }
    let mut out = new_in_order;
    out.reverse();
    out.extend(old);
    out
}

/// `Cst.append_to_ast_compil (nr_working_set_rules, rev_instr) compil`.
///
/// `rev_instr` is in OCaml list order, i.e. *last instruction first* (as
/// returned by `Kparser4.model`); it is processed in source order. Each item
/// is prepended to its `compil` list, so the result lists are in reverse
/// source order, like OCaml. Working-set rules get the guard `@rule-k` with
/// `k` counting down from `nr_working_set_rules - 1`, and `k` is set to
/// `true` in `guard_param_values`.
///
/// `rules` is allocated at its final size (no doubling while the whole
/// instruction list is still alive).
pub fn append_to_ast_compil<AS, P, Mx, R, I: InstrItem<AS, P, Mx, R>>(
    nr_working_set_rules: i64,
    rev_instr: Vec<I>,
    compil: Compil<AS, P, Mx, String, R>,
) -> Compil<AS, P, Mx, String, R> {
    let mut r = compil;
    let mut k = nr_working_set_rules - 1;
    let mut rules = Vec::with_capacity(rev_instr.iter().filter(|i| matches!(i.instr(), Instruction::Rule(..))).count());
    let mut signatures = Vec::new();
    let mut tokens = Vec::new();
    let mut volumes = Vec::new();
    let mut init = Vec::new();
    let mut variables = Vec::new();
    let mut observables = Vec::new();
    let mut perturbations = Vec::new();
    let mut configurations = Vec::new();
    let mut conflicts = Vec::new();
    let mut sequential_bonds = Vec::new();
    for instr in rev_instr.into_iter().rev() {
        match instr.into_instr() {
            Instruction::Rule(label, guard, (rule, loc), is_in_working_set) => {
                if is_in_working_set {
                    let (updated_guard, name) = add_working_set_guard(guard, k, &loc);
                    rules.push((label, updated_guard, (rule, loc)));
                    r.guard_param_values.insert(name, true);
                    k -= 1;
                } else {
                    rules.push((label, guard, (rule, loc)));
                }
            }
            Instruction::Sig(ag) => signatures.push(ag),
            Instruction::TokenSig(t) => tokens.push(t),
            Instruction::VolSig(t, v, p) => volumes.push((t, v, p)),
            Instruction::Init(i) => init.push(i),
            Instruction::Declare(var) => variables.push(var),
            Instruction::Obs(var) => {
                let ((lbl, pos), _) = &var;
                observables.push((AlgExpr::AlgVar(lbl.clone()), pos.clone()));
                variables.push(var);
            }
            Instruction::Plot(e) => observables.push(e),
            Instruction::Pert(p) => perturbations.push(p),
            Instruction::Config(c) => configurations.push(c),
            Instruction::GuardParam((name, _), b) => {
                r.guard_param_values.insert(name, b);
            }
            Instruction::Conflict(a, s1, s2) => conflicts.push((a, s1, s2)),
            Instruction::SequentialBond(a, s1, s2) => sequential_bonds.push((a, s1, s2)),
        }
    }
    r.rules = prepend_all(std::mem::take(&mut r.rules), rules);
    r.signatures = prepend_all(std::mem::take(&mut r.signatures), signatures);
    r.tokens = prepend_all(std::mem::take(&mut r.tokens), tokens);
    r.volumes = prepend_all(std::mem::take(&mut r.volumes), volumes);
    r.init = prepend_all(std::mem::take(&mut r.init), init);
    r.variables = prepend_all(std::mem::take(&mut r.variables), variables);
    r.observables = prepend_all(std::mem::take(&mut r.observables), observables);
    r.perturbations = prepend_all(std::mem::take(&mut r.perturbations), perturbations);
    r.configurations = prepend_all(std::mem::take(&mut r.configurations), configurations);
    r.conflicts = prepend_all(std::mem::take(&mut r.conflicts), conflicts);
    r.sequential_bonds = prepend_all(std::mem::take(&mut r.sequential_bonds), sequential_bonds);
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{
        compil_to_json, empty_compil, ArrowNotation, ParsingCompil, ParsingInstruction, Rule, RuleContent,
    };
    use kappa_ds::loc::Position;
    use kappa_terms::alg_expr::int;
    use std::rc::Rc;

    fn loc(line: i64) -> Loc {
        Loc { file: Rc::from("t.ka"), from: Position { line, chr: 0 }, to: Position { line, chr: 5 } }
    }

    fn rule(rate: i64) -> Rule {
        Rule {
            rewrite: RuleContent::Arrow(ArrowNotation { lhs: vec![], rm_token: vec![], rhs: vec![], add_token: vec![] }),
            bidirectional: false,
            k_def: int(rate),
            k_un: None,
            k_op: None,
            k_op_un: None,
        }
    }

    fn rule_instr(name: &str, line: i64, guard: Option<Guard<String>>, ws: bool) -> ParsingInstruction {
        Instruction::Rule(Some((name.into(), loc(line))), guard, (rule(line), loc(line)), ws)
    }

    #[test]
    fn order_and_working_set_guards() {
        let user_guard = Formula::P(("g".to_string(), loc(9)));
        // source order: r1 (ws), tok, r2, r3 (ws, guarded), obs x, r4 (ws), guard param
        let src: Vec<ParsingInstruction> = vec![
            rule_instr("r1", 1, None, true),
            Instruction::TokenSig(("t".into(), loc(2))),
            rule_instr("r2", 3, None, false),
            rule_instr("r3", 4, Some(user_guard.clone()), true),
            Instruction::Obs((("x".into(), loc(5)), int(3))),
            rule_instr("r4", 6, None, true),
            Instruction::GuardParam(("g".into(), loc(7)), false),
            Instruction::VolSig("v".into(), 1.5, "p".into()),
        ];
        let rev: Vec<_> = src.into_iter().rev().collect();
        let c: ParsingCompil = append_to_ast_compil(3, rev, empty_compil());
        let names: Vec<&str> = c.rules.iter().map(|(l, _, _)| l.as_ref().map(|x| x.0.as_str()).unwrap_or("")).collect();
        assert_eq!(names, ["r4", "r3", "r2", "r1"]);
        let g = |i: usize| c.rules[i].1.clone();
        assert_eq!(g(3), Some(Formula::P(("@rule-2".to_string(), loc(1)))));
        assert_eq!(g(2), None);
        assert_eq!(g(1), Some(Formula::And(Box::new(Formula::P(("@rule-1".to_string(), loc(4)))), Box::new(user_guard))));
        assert_eq!(g(0), Some(Formula::P(("@rule-0".to_string(), loc(6)))));
        let gp: Vec<(&str, bool)> = c.guard_param_values.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        assert_eq!(gp, [("@rule-0", true), ("@rule-1", true), ("@rule-2", true), ("g", false)]);
        assert_eq!(c.tokens, vec![("t".to_string(), loc(2))]);
        assert_eq!(c.variables.len(), 1);
        assert_eq!(c.observables, vec![(AlgExpr::AlgVar("x".to_string()), loc(5))]);
        assert_eq!(c.volumes, vec![("v".to_string(), 1.5, "p".to_string())]);
        // the JSON names guard params in StringMap (byte) order
        let j = compil_to_json(&c).to_compact_string();
        assert!(j.contains(r#""guard_param_values":[{"key":"@rule-0","value":"true"},{"key":"@rule-1","value":"true"},{"key":"@rule-2","value":"true"},{"key":"g","value":"false"}]"#), "{j}");
    }

    #[test]
    fn appends_in_front_of_existing_compil() {
        let first = append_to_ast_compil(0, vec![rule_instr("b", 2, None, false), rule_instr("a", 1, None, false)], empty_compil());
        let second = append_to_ast_compil(1, vec![rule_instr("c", 3, None, true)], first);
        let names: Vec<&str> = second.rules.iter().map(|(l, _, _)| l.as_ref().map(|x| x.0.as_str()).unwrap_or("")).collect();
        assert_eq!(names, ["c", "b", "a"]);
        assert_eq!(second.rules[0].1, Some(Formula::P(("@rule-0".to_string(), loc(3)))));
        // later GUARD_PARAM overrides an earlier value
        let c = append_to_ast_compil(
            0,
            vec![
                Instruction::GuardParam(("g".into(), loc(2)), false),
                Instruction::GuardParam(("g".into(), loc(1)), true),
            ],
            second,
        );
        assert_eq!(c.guard_param_values.get("g"), Some(&false));
    }
}
