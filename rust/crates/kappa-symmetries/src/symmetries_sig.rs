//! Port of core/symmetries/symmetries_sig.ml: partitions of the sites of
//! an agent type into equivalence classes.

use kappa_ds::error::KResult;
use kappa_logging::channel::Fmt;
use kappa_logging::loggers::{self, formatter_of_logger, print_newline, Logger};

/// `'a site_partition`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SitePartition<A> {
    pub over_binding_states: Vec<Vec<A>>,
    pub over_internal_states: Vec<Vec<A>>,
    pub over_full_states: Vec<Vec<A>>,
}

impl<A> Default for SitePartition<A> {
    fn default() -> Self {
        SitePartition { over_binding_states: Vec::new(), over_internal_states: Vec::new(), over_full_states: Vec::new() }
    }
}

/// `empty`
pub fn empty<A>() -> SitePartition<A> {
    SitePartition::default()
}

/// `map_list_list f list`: `f` is applied last list first, each list last
/// element first (`List.rev_map` on the reversed lists)
fn map_list_list<A, B>(f: &mut dyn FnMut(&A) -> KResult<B>, list: &[Vec<A>]) -> KResult<Vec<Vec<B>>> {
    let mut out: Vec<Vec<B>> = Vec::with_capacity(list.len());
    for l in list.iter().rev() {
        let mut inner: Vec<B> = Vec::with_capacity(l.len());
        for x in l.iter().rev() {
            inner.push(f(x)?);
        }
        inner.reverse();
        out.push(inner);
    }
    out.reverse();
    Ok(out)
}

/// `map f site_partition` (record fields evaluated right to left:
/// full, internal, binding)
pub fn map<A, B>(f: &mut dyn FnMut(&A) -> KResult<B>, p: &SitePartition<A>) -> KResult<SitePartition<B>> {
    let over_full_states = map_list_list(f, &p.over_full_states)?;
    let over_internal_states = map_list_list(f, &p.over_internal_states)?;
    let over_binding_states = map_list_list(f, &p.over_binding_states)?;
    Ok(SitePartition { over_binding_states, over_internal_states, over_full_states })
}

fn at_least_two<A>(l: &[A]) -> bool {
    l.len() >= 2
}

/// `clean`
pub fn clean<A: Clone>(p: &SitePartition<A>) -> SitePartition<A> {
    let f = |l: &Vec<Vec<A>>| l.iter().filter(|x| at_least_two(x)).cloned().collect();
    SitePartition {
        over_binding_states: f(&p.over_binding_states),
        over_internal_states: f(&p.over_internal_states),
        over_full_states: f(&p.over_full_states),
    }
}

/// The site printer: gets the logger's formatter (`print_site agent fmt
/// site`)
pub type PrintSite<'a, Ag, S> = &'a dyn Fn(&Ag, &Fmt, &S) -> KResult<()>;
pub type PrintAgent<'a, Ag> = &'a dyn Fn(&Fmt, &Ag) -> KResult<()>;

fn print_l<Ag, S>(
    print_site: PrintSite<'_, Ag, S>,
    logger: &Logger,
    fmt: &Fmt,
    agent: &Ag,
    s: &str,
    l: &[Vec<S>],
) -> KResult<()> {
    if l.is_empty() {
        return Ok(());
    }
    loggers::print_string(logger, s);
    print_newline(logger);
    for equ_class in l {
        loggers::print_string(logger, "      {");
        let mut b = false;
        for site in equ_class {
            if b {
                loggers::print_string(logger, ",");
            }
            print_site(agent, fmt, site)?;
            b = true;
        }
        loggers::print_string(logger, "}");
        print_newline(logger);
    }
    Ok(())
}

/// `print logger print_site print_agent agent partition`
pub fn print<Ag, S: PartialEq>(
    logger: &Logger,
    print_site: PrintSite<'_, Ag, S>,
    print_agent: PrintAgent<'_, Ag>,
    agent: &Ag,
    partition: &SitePartition<S>,
) -> KResult<()> {
    if *partition == empty() {
        return Ok(());
    }
    let Some(fmt) = formatter_of_logger(logger) else { return Ok(()) };
    loggers::print_string(logger, "************");
    print_newline(logger);
    loggers::print_string(logger, "Agent: ");
    print_agent(&fmt, agent)?;
    print_newline(logger);
    print_l(
        print_site,
        logger,
        &fmt,
        agent,
        "  -Equivalence classes of sites for internal states:",
        &partition.over_internal_states,
    )?;
    print_l(
        print_site,
        logger,
        &fmt,
        agent,
        "  -Equivalence classes of sites for bindings states:",
        &partition.over_binding_states,
    )?;
    print_l(print_site, logger, &fmt, agent, "  -Equivalence classes of sites (both):", &partition.over_full_states)?;
    loggers::print_string(logger, "************");
    print_newline(logger);
    Ok(())
}
