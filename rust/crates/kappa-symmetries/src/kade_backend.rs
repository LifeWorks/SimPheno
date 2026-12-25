//! Port of core/symmetries/kade_backend.ml: the printers of patterns,
//! raw mixtures, LKappa rules, compiled rules and algebraic expressions
//! parameterised by a `Symbol_table` (the KaDE output backends; the
//! printers of `Symmetry_interface`).

use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::Loc;
use kappa_params::symbol_table::{BreakHint, SymbolTable, SYMBOL_TABLE_V4};
use kappa_sitegraph::agent;
use kappa_sitegraph::counters_info;
use kappa_sitegraph::signature::Signatures;
use kappa_terms::alg_expr;
use kappa_terms::lkappa::{self, Link, RaPort, Rule, RuleAgent, RuleInternal, Switching};
use kappa_terms::model::{self, Model};
use kappa_terms::pattern::{self, Cc, Env, Id};
use kappa_terms::primitives::{ElementaryRule, PAlgExpr};
use kappa_terms::raw_mixture::{self, Agent as RawAgent, IncrT};
use ocaml_compat::format::{BoxType, Formatter};
use std::collections::BTreeMap;

type Pr<'a> = &'a dyn Fn(&mut Formatter) -> KResult<()>;

fn hbox(f: &mut Formatter, body: impl FnOnce(&mut Formatter) -> KResult<()>) -> KResult<()> {
    f.open_box_gen(0, BoxType::HBox);
    body(f)?;
    f.close_box();
    Ok(())
}

/// `Pp.list pr_sep pr_el`
fn pp_list<T>(
    f: &mut Formatter,
    sep: &dyn Fn(&mut Formatter),
    el: &dyn Fn(&mut Formatter, &T) -> KResult<()>,
    l: &[T],
) -> KResult<()> {
    for (i, x) in l.iter().enumerate() {
        el(f, x)?;
        if i + 1 < l.len() {
            sep(f);
        }
    }
    Ok(())
}

/// `Pp.array pr_sep pr_el`
fn pp_array<T>(
    f: &mut Formatter,
    sep: &dyn Fn(&mut Formatter),
    el: &dyn Fn(usize, &mut Formatter, &T) -> KResult<()>,
    a: &[T],
) -> KResult<()> {
    for (i, x) in a.iter().enumerate() {
        el(i, f, x)?;
        if i + 1 < a.len() {
            sep(f);
        }
    }
    Ok(())
}

/// `Pp.comma`
fn pp_comma(f: &mut Formatter) {
    f.print_string(",");
    f.print_space();
}

/// `Pp.option pr` (`with_space`: a breakable space first)
fn pp_option<T>(f: &mut Formatter, pr: &dyn Fn(&mut Formatter, &T) -> KResult<()>, o: &Option<T>) -> KResult<()> {
    if let Some(x) = o {
        f.print_space();
        pr(f, x)?;
    }
    Ok(())
}

/// `Utils`
pub mod utils {
    use super::*;

    pub fn print_link_to_any_symbol(f: &mut Formatter, st: &SymbolTable) {
        f.print_string(st.link_to_any);
    }

    pub fn print_free_symbol(f: &mut Formatter, st: &SymbolTable) {
        f.print_string(st.free);
    }

    pub fn print_bound_to_unknown_symbol(f: &mut Formatter, st: &SymbolTable) {
        f.print_string(st.link_to_some);
    }

    pub fn print_bound_symbol(st: &SymbolTable, pr_bound: Pr<'_>, f: &mut Formatter) -> KResult<()> {
        f.print_string(st.bound);
        pr_bound(f)
    }

    /// `print_binding_type_symbol symbol_table pr_port pr_type p f a`: the
    /// port `p` of an agent of type `a`, then the type `a`. UB-137 (fixed):
    /// OCaml printed the type with `pr_type p` (the port id), a wrong agent
    /// name, or `Invalid_argument "index out of bounds"` when `p` is not an
    /// agent type id
    pub fn print_binding_type_symbol(
        st: &SymbolTable,
        pr_port: &dyn Fn(&mut Formatter, usize, usize) -> KResult<()>,
        pr_type: &dyn Fn(&mut Formatter, usize) -> KResult<()>,
        p: usize,
        f: &mut Formatter,
        a: usize,
    ) -> KResult<()> {
        print_bound_symbol(
            st,
            &|f| {
                pr_port(f, a, p)?;
                f.print_string(st.btype_sep);
                pr_type(f, a)
            },
            f,
        )
    }

    pub fn print_binding_state(st: &SymbolTable, pr: Pr<'_>, f: &mut Formatter) -> KResult<()> {
        f.print_string(st.open_binding_state);
        pr(f)?;
        f.print_string(st.close_binding_state);
        Ok(())
    }

    pub fn print_bound(st: &SymbolTable, pr_bound: Pr<'_>, f: &mut Formatter) -> KResult<()> {
        print_binding_state(st, &|f| print_bound_symbol(st, pr_bound, f), f)
    }

    pub fn print_binding_state_and_switch(st: &SymbolTable, pr_bs: Pr<'_>, pr_switch: Pr<'_>, f: &mut Formatter) -> KResult<()> {
        print_binding_state(
            st,
            &|f| {
                pr_bs(f)?;
                pr_switch(f)
            },
            f,
        )
    }

    pub fn print_binding_type(
        st: &SymbolTable,
        pr_port: &dyn Fn(&mut Formatter, usize, usize) -> KResult<()>,
        pr_type: &dyn Fn(&mut Formatter, usize) -> KResult<()>,
        p: usize,
        f: &mut Formatter,
        a: usize,
    ) -> KResult<()> {
        print_binding_state(st, &|f| print_binding_type_symbol(st, pr_port, pr_type, p, f, a), f)
    }

    pub fn print_free_site(f: &mut Formatter, st: &SymbolTable) -> KResult<()> {
        print_binding_state(
            st,
            &|f| {
                print_free_symbol(f, st);
                Ok(())
            },
            f,
        )
    }

    pub fn print_internal_state(st: &SymbolTable, pr_st: Pr<'_>, f: &mut Formatter) -> KResult<()> {
        f.print_string(st.open_internal_state);
        f.print_string(st.internal_state_symbol);
        pr_st(f)?;
        f.print_string(st.close_internal_state);
        Ok(())
    }

    pub fn print_internal_state_any(f: &mut Formatter, st: &SymbolTable) {
        f.print_string(st.open_internal_state);
        f.print_string(st.internal_state_any);
        f.print_string(st.close_internal_state);
    }

    pub fn print_space(st: &SymbolTable, f: &mut Formatter, space: BreakHint) {
        match (space, st.breakable) {
            (BreakHint::Space, true) => f.print_space(),
            (BreakHint::Space, false) => f.print_string(" "),
            (BreakHint::NoSpace, true) => f.print_cut(),
            (BreakHint::NoSpace, false) => {}
        }
    }

    pub fn print_separator(st: &SymbolTable, f: &mut Formatter, (s, space): (&str, BreakHint)) {
        f.print_string(s);
        print_space(st, f, space);
    }

    pub fn print_agent_sep_comma(st: &SymbolTable, f: &mut Formatter) {
        print_separator(st, f, st.agent_sep_comma)
    }

    pub fn print_agent_sep_dot(st: &SymbolTable, f: &mut Formatter) {
        print_separator(st, f, st.agent_sep_dot)
    }

    pub fn print_agent_sep_plus(st: &SymbolTable, f: &mut Formatter) {
        print_separator(st, f, st.agent_sep_plus)
    }

    pub fn print_site_sep(st: &SymbolTable, f: &mut Formatter) {
        print_separator(st, f, st.site_sep)
    }
}

/// `Pattern`
pub mod pattern_pr {
    use super::*;

    /// `print_internal ?sigs (_, agent) site f id`
    fn print_internal(f: &mut Formatter, sigs: Option<&Signatures>, agent: usize, site: usize, id: usize) -> KResult<()> {
        match sigs {
            Some(sigs) => sigs.print_internal_state(f, agent, site, id),
            None => {
                f.print_int(id as i64);
                Ok(())
            }
        }
    }

    /// `print_internal_state symbol_table ?sigs ag p fmt st`
    pub fn print_internal_state(
        st: &SymbolTable,
        sigs: Option<&Signatures>,
        agent: usize,
        p: usize,
        f: &mut Formatter,
        v: usize,
    ) -> KResult<()> {
        utils::print_internal_state(st, &|f| print_internal(f, sigs, agent, p, v), f)
    }

    /// `print_cc ?full_species ?domain ?cc_id ~noCounters ~with_id
    /// ?symbol_table f cc`
    pub fn print_cc(
        f: &mut Formatter,
        full_species: bool,
        domain: Option<&Env>,
        cc_id: Option<Id>,
        no_counters: bool,
        with_id: bool,
        st: &SymbolTable,
        cc: &Cc,
    ) -> KResult<()> {
        let sigs = domain.map(|d| d.signatures());
        let counters_info = domain.map(|d| d.counters_info());
        if let Some(id) = cc_id {
            f.print_string(format!("/*cc{id}*/"));
            f.print_space();
        }
        let mut not_empty = false;
        let mut free = 1i64;
        let mut link_ids: BTreeMap<(usize, usize), i64> = BTreeMap::new();
        for (x, el) in cc.nodes.bindings() {
            let ag = (x, pattern::find_ty(cc, x)?);
            let show = match sigs {
                None => true,
                Some(s) => !s.is_counter_agent(ag.1) || no_counters,
            };
            if !show {
                continue;
            }
            if not_empty {
                utils::print_agent_sep_dot(st, f);
            }
            f.open_box_gen(0, BoxType::HBox);
            agent::print(f, sigs, with_id, &ag)?;
            f.print_string(st.agent_open);
            // print_intf
            let mut ne = false;
            for (p, &(l, s)) in el.iter().enumerate() {
                if s >= 0 {
                    if ne {
                        utils::print_site_sep(st, f);
                    }
                    agent::print_site(f, sigs, &ag, p)?;
                    print_internal_state(st, sigs, ag.1, p, f, s as usize)?;
                } else if l != pattern::Link::UnSpec {
                    if ne {
                        utils::print_site_sep(st, f);
                    }
                    agent::print_site(f, sigs, &ag, p)?;
                }
                match l {
                    pattern::Link::UnSpec => {
                        if s >= 0 {
                            if full_species {
                                utils::print_free_site(f, st)?;
                            }
                            ne = true;
                        }
                    }
                    pattern::Link::Free => {
                        utils::print_free_site(f, st)?;
                        ne = true;
                    }
                    pattern::Link::Link(dst_a, dst_p) => {
                        let dst_ty = pattern::find_ty(cc, dst_a)?;
                        let is_counter = match sigs {
                            None => false,
                            Some(s) => s.is_counter_agent(dst_ty) && !no_counters,
                        };
                        if is_counter {
                            let (Some(sigs), Some(ci)) = (sigs, counters_info) else {
                                return Err(kappa_ds::error::ocaml_assert_failure("core/symmetries/kade_backend.ml", 151, 42, 48));
                            };
                            let counter_sig = counters_info::get_counter_sig(None, sigs, ci, ag.1, p)?;
                            let counter = pattern::counter_value_cc(counter_sig, cc, (dst_a, dst_p))?;
                            f.print_string(format!("{{={counter}}}"));
                        } else {
                            let i = match link_ids.get(&(dst_a, dst_p)) {
                                Some(x) => *x,
                                None => {
                                    link_ids.insert((ag.0, p), free);
                                    free += 1;
                                    free - 1
                                }
                            };
                            utils::print_bound(st, &|f| {
                                f.print_int(i);
                                Ok(())
                            }, f)?;
                        }
                        ne = true;
                    }
                }
            }
            f.print_string(st.agent_close);
            f.close_box();
            not_empty = true;
        }
        Ok(())
    }

    /// `print ?domain ~noCounters ~with_id ?symbol_table f id`
    pub fn print(f: &mut Formatter, domain: Option<&Env>, no_counters: bool, with_id: bool, st: &SymbolTable, id: Id) -> KResult<()> {
        match domain {
            None => {
                f.print_int(id as i64);
                Ok(())
            }
            Some(env) => {
                let cc_id = if with_id { Some(id) } else { None };
                let cc = env.get(id)?.content.clone();
                print_cc(f, false, Some(env), cc_id, no_counters, with_id, st, &cc)
            }
        }
    }
}

/// `Ast.print_link pr_port pr_type pr_annot symbol_table f link`
fn ast_print_link<An>(
    pr_port: &dyn Fn(&mut Formatter, usize, usize) -> KResult<()>,
    pr_type: &dyn Fn(&mut Formatter, usize) -> KResult<()>,
    pr_annot: &dyn Fn(&mut Formatter, &An) -> KResult<()>,
    st: &SymbolTable,
    f: &mut Formatter,
    l: &Link<usize, An>,
) -> KResult<()> {
    match l {
        Link::AnyFree | Link::LnkAny => {
            utils::print_link_to_any_symbol(f, st);
            Ok(())
        }
        Link::LnkType(p, a) => utils::print_binding_type_symbol(st, pr_port, pr_type, *p, f, *a),
        Link::LnkFree => {
            utils::print_free_symbol(f, st);
            Ok(())
        }
        Link::LnkSome => {
            utils::print_bound_to_unknown_symbol(f, st);
            Ok(())
        }
        Link::LnkValue(i, a) => utils::print_bound_symbol(
            st,
            &|f| {
                f.print_int(*i);
                pr_annot(f, a)
            },
            f,
        ),
    }
}

/// `Raw_mixture`
pub mod raw_mixture_pr {
    use super::*;

    /// `print_link ~noCounters symbol_table counter_agents f link`
    fn print_link(no_counters: bool, st: &SymbolTable, counter_agents: &mut IncrT, f: &mut Formatter, l: &raw_mixture::Link) -> KResult<()> {
        match l {
            raw_mixture::Link::Free => utils::print_free_site(f, st),
            raw_mixture::Link::Val(i) => {
                let root = raw_mixture::find(counter_agents, *i);
                let (counter, (_, is_counter)) = counter_agents.rank.get(root);
                if is_counter && !no_counters {
                    f.print_string(format!("{{={counter}}}"));
                    Ok(())
                } else {
                    let i = *i;
                    utils::print_bound(st, &|f| {
                        f.print_int(i);
                        Ok(())
                    }, f)
                }
            }
        }
    }

    /// `aux_pp_si sigs symbol_table a s f i`
    fn aux_pp_si(sigs: Option<&Signatures>, st: &SymbolTable, a: usize, s: usize, f: &mut Formatter, i: Option<usize>) -> KResult<()> {
        match sigs {
            Some(sigs) => {
                sigs.print_site(f, a, s)?;
                if let Some(i) = i {
                    utils::print_internal_state(st, &|f| sigs.print_internal_state(f, a, s, i), f)?;
                }
                Ok(())
            }
            None => {
                match i {
                    Some(i) => {
                        f.print_int(s as i64);
                        utils::print_internal_state(st, &|f| {
                            f.print_int(i as i64);
                            Ok(())
                        }, f)?;
                    }
                    None => f.print_int(s as i64),
                }
                Ok(())
            }
        }
    }

    /// `print_intf ~noCounters with_link ?sigs ?symbol_table counter_agents
    /// ag_ty f (ports, ints)`
    fn print_intf(
        no_counters: bool,
        with_link: bool,
        sigs: Option<&Signatures>,
        st: &SymbolTable,
        counter_agents: &mut IncrT,
        ag_ty: usize,
        f: &mut Formatter,
        ag: &RawAgent,
    ) -> KResult<()> {
        for i in 0..ag.a_ports.len() {
            if i > 0 {
                utils::print_site_sep(st, f);
            }
            let int = *ag.a_ints.get(i).ok_or_else(KappaError::index_out_of_bounds)?;
            aux_pp_si(sigs, st, ag_ty, i, f, int)?;
            if with_link {
                print_link(no_counters, st, counter_agents, f, &ag.a_ports[i])?;
            }
        }
        Ok(())
    }

    /// `print_agent ~noCounters created link ?sigs ?symbol_table
    /// counter_agents f ag`
    pub fn print_agent(
        no_counters: bool,
        created: bool,
        link: bool,
        sigs: Option<&Signatures>,
        st: &SymbolTable,
        counter_agents: &mut IncrT,
        f: &mut Formatter,
        ag: &RawAgent,
    ) -> KResult<()> {
        match sigs {
            Some(s) => s.print_agent(f, ag.a_type)?,
            None => f.print_int(ag.a_type as i64),
        }
        f.print_string(st.agent_open);
        hbox(f, |f| print_intf(no_counters, link, sigs, st, counter_agents, ag.a_type, f, ag))?;
        f.print_string(st.agent_close);
        if created {
            f.print_string("+");
        }
        Ok(())
    }

    /// `print ~noCounters ~created ?sigs ?symbol_table f mix`
    pub fn print(no_counters: bool, created: bool, sigs: Option<&Signatures>, st: &SymbolTable, f: &mut Formatter, mix: &[RawAgent]) -> KResult<()> {
        let mut counter_agents = raw_mixture::union_find_counters(sigs, mix)?;
        let mut some = false;
        for h in mix {
            if sigs.is_some_and(|s| s.is_counter_agent(h.a_type)) && !no_counters {
                continue;
            }
            if some {
                utils::print_agent_sep_comma(st, f);
            }
            print_agent(no_counters, created, true, sigs, st, &mut counter_agents, f, h)?;
            some = true;
        }
        Ok(())
    }
}

/// `LKappa`
pub mod lkappa_pr {
    use super::*;

    fn print_link_annot(ltypes: bool, sigs: &Signatures, st: &SymbolTable, f: &mut Formatter, (s, a): &(usize, usize)) -> KResult<()> {
        if ltypes {
            f.print_string("/*");
            sigs.print_site(f, *a, *s)?;
            f.print_string(st.btype_sep);
            sigs.print_agent(f, *a)?;
            f.print_string("*/");
        }
        Ok(())
    }

    fn print_switching(show_erased: bool, f: &mut Formatter, s: &Switching) {
        match s {
            Switching::Linked(i) => f.print_string(format!("/{i}")),
            Switching::Freed => f.print_string("/."),
            Switching::Maintained => {}
            Switching::Erased => {
                if show_erased {
                    f.print_string("--")
                }
            }
        }
    }

    fn pr_port(sigs: &Signatures) -> impl Fn(&mut Formatter, usize, usize) -> KResult<()> + '_ {
        move |f, a, p| sigs.print_site(f, a, p)
    }

    fn pr_type(sigs: &Signatures) -> impl Fn(&mut Formatter, usize) -> KResult<()> + '_ {
        move |f, a| sigs.print_agent(f, a)
    }

    fn print_rule_link(sigs: &Signatures, st: &SymbolTable, show_erased: bool, ltypes: bool, f: &mut Formatter, ((e, _), s): &RaPort) -> KResult<()> {
        utils::print_binding_state_and_switch(
            st,
            &|f| ast_print_link(&pr_port(sigs), &pr_type(sigs), &|f, a| print_link_annot(ltypes, sigs, st, f, a), st, f, e),
            &|f| {
                print_switching(show_erased, f, s);
                Ok(())
            },
            f,
        )
    }

    fn print_rule_internal(sigs: &Signatures, st: &SymbolTable, show_erased: bool, ag_ty: usize, site: usize, f: &mut Formatter, x: &RuleInternal) -> KResult<()> {
        match x {
            RuleInternal::IAny => Ok(()),
            RuleInternal::IAnyChanged(j) => {
                f.print_string("{#/");
                sigs.print_internal_state(f, ag_ty, site, *j)?;
                f.print_string("}");
                Ok(())
            }
            RuleInternal::IAnyErased => {
                if show_erased {
                    f.print_string("~--");
                }
                Ok(())
            }
            RuleInternal::IValChanged(i, j) => {
                if i != j {
                    f.print_string("{");
                    sigs.print_internal_state(f, ag_ty, site, *i)?;
                    f.print_string("/");
                    sigs.print_internal_state(f, ag_ty, site, *j)?;
                    f.print_string("}");
                    Ok(())
                } else {
                    pattern_pr::print_internal_state(st, Some(sigs), ag_ty, site, f, *i)
                }
            }
            RuleInternal::IValErased(i) => {
                f.print_string("{");
                sigs.print_internal_state(f, ag_ty, site, *i)?;
                if show_erased {
                    f.print_string("--");
                }
                f.print_string("}");
                Ok(())
            }
        }
    }

    fn print_counter_test(f: &mut Formatter, (c, eq): (i64, bool)) {
        if eq {
            f.print_string(format!("={c}"));
        } else {
            f.print_string(format!(">={c}"));
        }
    }

    fn print_counter_delta(counters: &mut IncrT, j: i64, f: &mut Formatter, switch: &Switching) -> KResult<()> {
        match switch {
            Switching::Linked(i) => {
                let root = raw_mixture::find(counters, *i);
                let (s, (_, is_counter)) = counters.rank.get(root);
                let delta = if is_counter { s - 1 } else { j - i };
                f.print_string(format!("/+={delta}"));
                Ok(())
            }
            Switching::Freed => Err(KappaError::internal("Cannot erase all increment agents", &Loc::dummy())),
            Switching::Maintained | Switching::Erased => Ok(()),
        }
    }

    type Counters = (IncrT, IncrT);

    fn print_rule_intf(
        sigs: &Signatures,
        show_erased: bool,
        ltypes: bool,
        st: &SymbolTable,
        ag_ty: usize,
        counters: &mut Option<Counters>,
        f: &mut Formatter,
        ag: &RuleAgent,
    ) -> KResult<()> {
        let mut empty = true;
        for i in 0..ag.ra_ports.len() {
            let port = &ag.ra_ports[i];
            let int = ag.ra_ints.get(i).ok_or_else(KappaError::index_out_of_bounds)?;
            let show = match port {
                ((Link::LnkAny, _), Switching::Maintained) => *int != RuleInternal::IAny,
                _ => true,
            };
            if !show {
                continue;
            }
            let ((e, _), switch) = port;
            let is_counter = match e {
                Link::LnkValue(j, _) => match counters {
                    None => false,
                    Some((counters, created_counters)) => {
                        let root = raw_mixture::find(counters, *j);
                        let (c, (eq, is_counter2)) = counters.rank.get(root);
                        if is_counter2 {
                            if !empty {
                                f.print_space();
                            }
                            sigs.print_site(f, ag_ty, i)?;
                            f.print_string("{");
                            print_counter_test(f, (c - 1, eq));
                            print_counter_delta(created_counters, *j, f, switch)?;
                            f.print_string("}");
                            true
                        } else {
                            false
                        }
                    }
                },
                _ => false,
            };
            if !is_counter {
                if !empty {
                    utils::print_site_sep(st, f);
                }
                sigs.print_site(f, ag_ty, i)?;
                print_rule_internal(sigs, st, show_erased, ag_ty, i, f, int)?;
                print_rule_link(sigs, st, show_erased, ltypes, f, port)?;
            }
            empty = false;
        }
        Ok(())
    }

    fn print_rule_agent(sigs: &Signatures, ltypes: bool, st: &SymbolTable, counters: &mut Option<Counters>, f: &mut Formatter, ag: &RuleAgent) -> KResult<()> {
        sigs.print_agent(f, ag.ra_type)?;
        f.print_string(st.agent_open);
        hbox(f, |f| print_rule_intf(sigs, false, ltypes, st, ag.ra_type, counters, f, ag))?;
        f.print_string(st.agent_close);
        if ag.ra_erased {
            f.print_string("-");
        }
        Ok(())
    }

    /// `print_rule_mixture ~noCounters sigs ~ltypes ?symbol_table created f
    /// mix`
    pub fn print_rule_mixture(
        no_counters: bool,
        sigs: &Signatures,
        ltypes: bool,
        st: &SymbolTable,
        created: &[RawAgent],
        f: &mut Formatter,
        mix: &[RuleAgent],
    ) -> KResult<()> {
        let mut counters = if no_counters {
            None
        } else {
            // the pair is evaluated right to left
            let b = raw_mixture::union_find_counters(Some(sigs), created)?;
            let a = lkappa::union_find_counters(Some(sigs), mix)?;
            Some((a, b))
        };
        let mut some = false;
        for h in mix {
            if sigs.is_counter_agent(h.ra_type) && !no_counters {
                continue;
            }
            if some {
                utils::print_agent_sep_comma(st, f);
            }
            print_rule_agent(sigs, ltypes, st, &mut counters, f, h)?;
            some = true;
        }
        Ok(())
    }

    fn print_internal_lhs(sigs: &Signatures, st: &SymbolTable, ag_ty: usize, site: usize, f: &mut Formatter, x: &RuleInternal) -> KResult<()> {
        match x {
            RuleInternal::IAny => Ok(()),
            RuleInternal::IAnyChanged(_) | RuleInternal::IAnyErased => {
                utils::print_internal_state_any(f, st);
                Ok(())
            }
            RuleInternal::IValChanged(i, _) | RuleInternal::IValErased(i) => {
                pattern_pr::print_internal_state(st, Some(sigs), ag_ty, site, f, *i)
            }
        }
    }

    fn print_internal_rhs(sigs: &Signatures, st: &SymbolTable, ag_ty: usize, site: usize, f: &mut Formatter, x: &RuleInternal) -> KResult<()> {
        match x {
            RuleInternal::IAny => Ok(()),
            RuleInternal::IAnyChanged(j) | RuleInternal::IValChanged(_, j) => {
                pattern_pr::print_internal_state(st, Some(sigs), ag_ty, site, f, *j)
            }
            RuleInternal::IAnyErased | RuleInternal::IValErased(_) => {
                Err(kappa_ds::error::ocaml_assert_failure("core/symmetries/kade_backend.ml", 573, 53, 59))
            }
        }
    }

    fn print_link_lhs(ltypes: bool, sigs: &Signatures, st: &SymbolTable, f: &mut Formatter, ((e, _), _): &RaPort) -> KResult<()> {
        utils::print_binding_state(
            st,
            &|f| ast_print_link(&pr_port(sigs), &pr_type(sigs), &|f, a| print_link_annot(ltypes, sigs, st, f, a), st, f, e),
            f,
        )
    }

    fn print_link_rhs(ltypes: bool, sigs: &Signatures, st: &SymbolTable, f: &mut Formatter, ((e, _), s): &RaPort) -> KResult<()> {
        utils::print_binding_state(
            st,
            &|f| match s {
                Switching::Linked(i) => {
                    ast_print_link::<()>(&pr_port(sigs), &pr_type(sigs), &|_, _| Ok(()), st, f, &Link::LnkValue(*i, ()))
                }
                Switching::Freed => ast_print_link::<()>(&pr_port(sigs), &pr_type(sigs), &|_, _| Ok(()), st, f, &Link::LnkFree),
                Switching::Maintained => {
                    ast_print_link(&pr_port(sigs), &pr_type(sigs), &|f, a| print_link_annot(ltypes, sigs, st, f, a), st, f, e)
                }
                Switching::Erased => Err(kappa_ds::error::ocaml_assert_failure("core/symmetries/kade_backend.ml", 606, 27, 33)),
            },
            f,
        )
    }

    fn print_intf_lhs(ltypes: bool, sigs: &Signatures, st: &SymbolTable, ag_ty: usize, f: &mut Formatter, ag: &RuleAgent) -> KResult<()> {
        let mut empty = true;
        for i in 0..ag.ra_ports.len() {
            let port = &ag.ra_ports[i];
            let int = ag.ra_ints.get(i).ok_or_else(KappaError::index_out_of_bounds)?;
            let show = match port {
                ((Link::LnkAny, _), _) => matches!(int, RuleInternal::IValChanged(..) | RuleInternal::IValErased(_)),
                _ => true,
            };
            if show {
                if !empty {
                    utils::print_site_sep(st, f);
                }
                sigs.print_site(f, ag_ty, i)?;
                print_internal_lhs(sigs, st, ag_ty, i, f, int)?;
                print_link_lhs(ltypes, sigs, st, f, port)?;
                empty = false;
            }
        }
        Ok(())
    }

    fn print_intf_rhs(ltypes: bool, sigs: &Signatures, st: &SymbolTable, ag_ty: usize, f: &mut Formatter, ag: &RuleAgent) -> KResult<()> {
        let mut empty = true;
        for i in 0..ag.ra_ports.len() {
            let port = &ag.ra_ports[i];
            let int = ag.ra_ints.get(i).ok_or_else(KappaError::index_out_of_bounds)?;
            let show = match port {
                ((Link::LnkAny, _), Switching::Erased | Switching::Freed | Switching::Linked(_)) => true,
                ((Link::LnkAny, _), Switching::Maintained) => match int {
                    RuleInternal::IAny => false,
                    RuleInternal::IValChanged(a, b) => a != b,
                    _ => true,
                },
                _ => true,
            };
            if show {
                if !empty {
                    utils::print_site_sep(st, f);
                }
                sigs.print_site(f, ag_ty, i)?;
                print_internal_rhs(sigs, st, ag_ty, i, f, int)?;
                print_link_rhs(ltypes, sigs, st, f, port)?;
                empty = false;
            }
        }
        Ok(())
    }

    fn print_agent_lhs(ltypes: bool, sigs: &Signatures, st: &SymbolTable, f: &mut Formatter, ag: &RuleAgent) -> KResult<()> {
        sigs.print_agent(f, ag.ra_type)?;
        f.print_string(st.agent_open);
        hbox(f, |f| print_intf_lhs(ltypes, sigs, st, ag.ra_type, f, ag))?;
        f.print_string(st.agent_close);
        Ok(())
    }

    fn print_agent_rhs(ltypes: bool, sigs: &Signatures, st: &SymbolTable, f: &mut Formatter, ag: &RuleAgent) -> KResult<()> {
        if !ag.ra_erased {
            sigs.print_agent(f, ag.ra_type)?;
            f.print_string(st.agent_open);
            hbox(f, |f| print_intf_rhs(ltypes, sigs, st, ag.ra_type, f, ag))?;
            f.print_string(st.agent_close);
        }
        Ok(())
    }

    fn print_rhs(no_counters: bool, ltypes: bool, sigs: &Signatures, st: &SymbolTable, created: &[RawAgent], f: &mut Formatter, mix: &[RuleAgent]) -> KResult<()> {
        let mut empty = true;
        for h in mix {
            if h.ra_erased {
                if st.show_ghost {
                    if !empty {
                        utils::print_agent_sep_comma(st, f);
                    }
                    f.print_string(st.ghost_agent);
                }
            } else {
                if !empty {
                    utils::print_agent_sep_comma(st, f);
                }
                print_agent_rhs(ltypes, sigs, st, f, h)?;
            }
            empty = false;
        }
        if !(empty || created.is_empty()) {
            utils::print_agent_sep_comma(st, f);
        }
        raw_mixture_pr::print(no_counters, false, Some(sigs), st, f, created)
    }

    fn pr_alg_l(
        no_counters: bool,
        sigs: &Signatures,
        st: &SymbolTable,
        pr_tok: &dyn Fn(&mut Formatter, &usize) -> KResult<()>,
        pr_var: &dyn Fn(&mut Formatter, &usize) -> KResult<()>,
        f: &mut Formatter,
        e: &lkappa::LAlgExpr,
    ) -> KResult<()> {
        let mut err = Ok(());
        alg_expr::print(
            &|f: &mut Formatter, m: &Vec<RuleAgent>| {
                f.print_string("|");
                if let Err(e) = print_rule_mixture(no_counters, sigs, false, st, &[], f, m) {
                    let _ = e;
                }
                f.print_string("|");
            },
            &|f: &mut Formatter, t: &usize| {
                let _ = pr_tok(f, t);
            },
            &|f: &mut Formatter, t: &usize| {
                let _ = pr_var(f, t);
            },
            f,
            e,
        );
        err = err.and(Ok(()));
        err
    }

    /// `print_rates ~noCounters sigs ?symbol_table pr_tok pr_var f r`
    pub fn print_rates(
        no_counters: bool,
        sigs: &Signatures,
        st: &SymbolTable,
        pr_tok: &dyn Fn(&mut Formatter, &usize) -> KResult<()>,
        pr_var: &dyn Fn(&mut Formatter, &usize) -> KResult<()>,
        f: &mut Formatter,
        r: &Rule,
    ) -> KResult<()> {
        // `" @@ %a"`: `@@` is a literal `@` in a Format string, not a break
        f.print_string(" @ ");
        pr_alg_l(no_counters, sigs, st, pr_tok, pr_var, f, &r.r_rate.0)?;
        if let Some(((ra, _), max_dist)) = &r.r_un_rate {
            f.print_string(" {");
            pr_alg_l(no_counters, sigs, st, pr_tok, pr_var, f, ra)?;
            pp_option(
                f,
                &|f, (md, _): &kappa_ds::loc::Annoted<lkappa::LAlgExpr>| {
                    f.print_string(":");
                    pr_alg_l(no_counters, sigs, st, pr_tok, pr_var, f, md)
                },
                max_dist,
            )?;
            f.print_string("}");
        }
        Ok(())
    }

    /// `print_rule ~noCounters ~full sigs ?symbol_table pr_tok pr_var f r`
    pub fn print_rule(
        no_counters: bool,
        full: bool,
        sigs: &Signatures,
        st: &SymbolTable,
        pr_tok: &dyn Fn(&mut Formatter, &usize) -> KResult<()>,
        pr_var: &dyn Fn(&mut Formatter, &usize) -> KResult<()>,
        f: &mut Formatter,
        r: &Rule,
    ) -> KResult<()> {
        hbox(f, |f| {
            if full || r.r_edit_style {
                print_rule_mixture(no_counters, sigs, false, st, &r.r_created, f, &r.r_mix)?;
                if !r.r_mix.is_empty() && !r.r_created.is_empty() {
                    utils::print_agent_sep_comma(st, f);
                }
                raw_mixture_pr::print(no_counters, true, Some(sigs), st, f, &r.r_created)?;
            } else {
                pp_list(f, &|f| utils::print_agent_sep_comma(st, f), &|f, a| print_agent_lhs(false, sigs, st, f, a), &r.r_mix)?;
                if !r.r_mix.is_empty() && !r.r_created.is_empty() {
                    utils::print_agent_sep_comma(st, f);
                }
                if st.show_ghost {
                    pp_list(
                        f,
                        &|f| utils::print_agent_sep_comma(st, f),
                        &|f, _: &RawAgent| {
                            f.print_string(st.ghost_agent);
                            Ok(())
                        },
                        &r.r_created,
                    )?;
                }
                f.print_string(" -> ");
                print_rhs(no_counters, false, sigs, st, &r.r_created, f, &r.r_mix)?;
            }
            if !r.r_delta_tokens.is_empty() {
                f.print_string(" | ");
            }
            pp_list(
                f,
                &pp_comma,
                &|f, ((nb, _), tk): &(kappa_ds::loc::Annoted<lkappa::LAlgExpr>, usize)| {
                    pr_alg_l(no_counters, sigs, st, pr_tok, pr_var, f, nb)?;
                    f.print_string(" ");
                    pr_tok(f, tk)
                },
                &r.r_delta_tokens,
            )?;
            if full {
                print_rates(no_counters, sigs, st, pr_tok, pr_var, f, r)?;
            }
            Ok(())
        })
    }
}

/// `Kappa_printer`
pub mod kappa_printer_pr {
    use super::*;

    /// `cc_mix ~noCounters ?env ?symbol_table f mix`
    pub fn cc_mix(f: &mut Formatter, no_counters: bool, env: Option<&Model>, st: &SymbolTable, mix: &[Vec<Id>]) -> KResult<()> {
        let domain = env.map(|e| e.domain());
        pp_list(
            f,
            &|f| {
                f.print_string(" +");
                f.print_space();
            },
            &|f, ccs: &Vec<Id>| {
                pp_array(
                    f,
                    &|f| f.print_string("*"),
                    &|_, f, cc: &Id| {
                        f.print_string("|");
                        pattern_pr::print(f, domain, no_counters, false, st, *cc)?;
                        f.print_string("|");
                        Ok(())
                    },
                    ccs,
                )
            },
            mix,
        )
    }

    /// `alg_expr ~noCounters ?env ?symbol_table f e`
    pub fn alg_expr(f: &mut Formatter, no_counters: bool, env: Option<&Model>, st: &SymbolTable, e: &PAlgExpr) -> KResult<()> {
        // OCaml's printers raise (e.g. `counter_value_cc` on a pending
        // chain): the first error stops the printing and escapes
        let err: std::cell::RefCell<KResult<()>> = std::cell::RefCell::new(Ok(()));
        let keep = |r: KResult<()>| {
            if let Err(x) = r {
                let mut b = err.borrow_mut();
                if b.is_ok() {
                    *b = Err(x);
                }
            }
        };
        let failed = || err.borrow().is_err();
        alg_expr::print(
            &|f: &mut Formatter, m: &Vec<Vec<Id>>| {
                if !failed() {
                    keep(cc_mix(f, no_counters, env, st, m))
                }
            },
            &|f: &mut Formatter, t: &usize| {
                if !failed() {
                    keep(model::print_token(f, env, *t))
                }
            },
            &|f: &mut Formatter, t: &usize| {
                if !failed() {
                    keep(model::print_alg(f, env, *t))
                }
            },
            f,
            e,
        );
        err.into_inner()
    }

    fn print_rate_tail(f: &mut Formatter, no_counters: bool, env: Option<&Model>, st: &SymbolTable, r: &ElementaryRule) -> KResult<()> {
        alg_expr(f, no_counters, env, st, &r.rate.0)?;
        if let Some((rate, dist)) = &r.unary_rate {
            f.print_string(" {");
            alg_expr(f, no_counters, env, st, &rate.0)?;
            pp_option(
                f,
                &|f, md: &PAlgExpr| {
                    f.print_string(":");
                    alg_expr(f, no_counters, env, st, md)
                },
                dist,
            )?;
            f.print_string("}");
        }
        Ok(())
    }

    /// `decompiled_rule ~noCounters ~full ?symbol_table env f r`
    pub fn decompiled_rule(f: &mut Formatter, no_counters: bool, full: bool, st: &SymbolTable, env: &Model, r: &ElementaryRule) -> KResult<()> {
        let sigs = env.signatures();
        let (r_mix, r_created) = kappa_terms::pattern_compiler::lkappa_of_elementary_rule(sigs, env.domain(), r)?;
        lkappa_pr::print_rule_mixture(no_counters, sigs, false, st, &r_created, f, &r_mix)?;
        if !r_mix.is_empty() && !r_created.is_empty() {
            utils::print_agent_sep_dot(st, f);
        }
        raw_mixture_pr::print(no_counters, true, Some(sigs), st, f, &r_created)?;
        if !r.delta_tokens.is_empty() {
            f.print_string("|");
            f.print_space();
        }
        pp_list(
            f,
            &pp_comma,
            &|f, (va, tok): &(kappa_ds::loc::Annoted<PAlgExpr>, usize)| {
                alg_expr(f, no_counters, Some(env), st, &va.0)?;
                f.print_string(" ");
                model::print_token(f, Some(env), *tok)
            },
            &r.delta_tokens,
        )?;
        if full {
            // `" @@@ %a"`: a literal `@`, then a break hint
            f.print_string(" @");
            f.print_space();
            print_rate_tail(f, no_counters, Some(env), st, r)?;
        }
        Ok(())
    }

    /// `elementary_rule ~noCounters ?env ?symbol_table f r`
    pub fn elementary_rule(f: &mut Formatter, no_counters: bool, env: Option<&Model>, st: &SymbolTable, r: &ElementaryRule) -> KResult<()> {
        let domain = env.map(|e| e.domain());
        let sigs = env.map(|e| e.signatures());
        f.print_string(format!("(ast: {})", r.syntactic_rule));
        f.print_space();
        f.open_box(0);
        f.open_box(0);
        pp_array(
            f,
            &pp_comma,
            &|i, f, cc: &Id| {
                f.open_box(2);
                f.print_int(i as i64);
                f.print_string(": ");
                pattern_pr::print(f, domain, no_counters, true, st, *cc)?;
                f.close_box();
                Ok(())
            },
            &r.connected_components,
        )?;
        f.close_box();
        if !r.delta_tokens.is_empty() {
            f.print_string("|");
            f.print_space();
        }
        f.open_box(0);
        pp_list(
            f,
            &pp_comma,
            &|f, (va, tok): &(kappa_ds::loc::Annoted<PAlgExpr>, usize)| {
                alg_expr(f, no_counters, env, st, &va.0)?;
                f.print_string(" ");
                model::print_token(f, env, *tok)
            },
            &r.delta_tokens,
        )?;
        f.close_box();
        f.close_box();
        f.print_space();
        f.print_string("-- ");
        f.open_box(0);
        pp_list(f, &pp_comma, &|f, t| kappa_terms::kappa_printer::print_transformation(f, sigs, t), &r.removed)?;
        f.close_box();
        f.print_space();
        f.print_string("++ ");
        f.open_box(0);
        pp_list(f, &pp_comma, &|f, t| kappa_terms::kappa_printer::print_transformation(f, sigs, t), &r.inserted)?;
        f.close_box();
        f.print_space();
        f.print_string("@");
        print_rate_tail(f, no_counters, env, st, r)
    }
}

/// `Model.print_ast_rule ~noCounters ?env ?symbol_table f i`
pub fn print_ast_rule(f: &mut Formatter, no_counters: bool, env: Option<&Model>, st: &SymbolTable, i: usize) -> KResult<()> {
    let Some(env) = env else {
        f.print_string(format!("__ast_rule_{i}"));
        return Ok(());
    };
    if i == 0 {
        f.print_string("Interventions");
        return Ok(());
    }
    match kappa_ds::error::get(&env.ast_rules, i - 1)? {
        (Some((na, _)), _, _) => {
            f.print_string(na);
            Ok(())
        }
        (None, _guard, (r, _)) => lkappa_pr::print_rule(
            no_counters,
            false,
            env.signatures(),
            st,
            &|f, t| model::print_token(f, Some(env), *t),
            &|f, t| model::print_alg(f, Some(env), *t),
            f,
            r,
        ),
    }
}

/// `Symbol_table.symbol_table_V4` (the default of the printers)
pub fn default_symbol_table() -> SymbolTable {
    SYMBOL_TABLE_V4
}
