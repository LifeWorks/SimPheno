//! Port of counting_print.ml: the dump of an induction state (only used
//! when `Counting_engine.verbose_mode` is on, which it is not).

use super::counting_algebrae::Enumeration;
use super::counting_engine::{HoleMultiset, InductionState, InterfaceKey};

type Out<'a> = &'a mut dyn FnMut(&str);
type PrintHole<'a> = &'a dyn Fn(&mut dyn FnMut(&str), i64);

/// `dump_hole_set`
fn dump_hole_set(log: Out<'_>, print_hole: PrintHole<'_>, hole_set: &HoleMultiset) {
    hole_set.iter(&mut |x, i| match *i {
        0 => {}
        1 => {
            print_hole(log, *x);
            log(";");
        }
        i => {
            log(&format!("{i}*"));
            print_hole(log, *x);
            log(";");
        }
    })
}

/// `dump_interface`
fn dump_interface(log: Out<'_>, prefix: &str, print_hole: PrintHole<'_>, InterfaceKey(other, self_): &InterfaceKey) {
    log(&format!("{prefix}   * Hole connected to other kind of pieces: "));
    dump_hole_set(log, print_hole, other);
    log(&format!("\n{prefix}   * Hole connected to identical kind of pieces: "));
    dump_hole_set(log, print_hole, self_);
    log("\n");
}

/// `dump_state log prefix print_handler state`
pub fn dump_state<E: Enumeration>(log: Out<'_>, prefix: &str, print_hole: PrintHole<'_>, state: &InductionState<E::Set>) {
    log(&format!("{prefix}State:\n"));
    // dump_dependence_graph
    let p2 = format!("{prefix} ");
    log(&format!("{p2}Dependence_graph:\n{p2} * Known interfaces:\n"));
    state.dependence_graph.interfaces.iter_in_order(&mut |i: &InterfaceKey| dump_interface(&mut *log, &p2, print_hole, i));
    log(&format!("{p2} * Dependences:\n"));
    state.dependence_graph.dependences.iter(&mut |hole, list| {
        log(&format!("{p2}   * Hole :"));
        print_hole(&mut *log, *hole);
        log("\n");
        for i in list {
            dump_interface(&mut *log, &format!("     {p2}"), print_hole, i);
        }
    });
    log(&format!("{prefix} Available pieces:\n"));
    state.species.iter(&mut |interface, (species, forbidden)| {
        log(&format!("{prefix}  * species\n"));
        dump_interface(&mut *log, &format!("{prefix}  "), print_hole, interface);
        log(&format!("{prefix}  * regular formula\n{prefix}     "));
        E::print_short(&mut *log, print_hole, species);
        log(&format!("{prefix}  * forbidden holes\n{prefix}     "));
        forbidden.iter_in_order(&mut |x: &i64| {
            print_hole(&mut *log, *x);
            log(";");
        });
        log("\n");
    });
    log("\n");
    log(&format!("{prefix} To be visited:\n"));
    for (hole, species, holeset, _) in &state.to_visit {
        log(&format!("{prefix}  * element\n"));
        log(&format!("{prefix}    - hole "));
        print_hole(&mut *log, *hole);
        log(",");
        log("regular formula ");
        E::print_short(&mut *log, print_hole, species);
        log("forbidden holes ");
        holeset.iter_in_order(&mut |x: &i64| {
            print_hole(&mut *log, *x);
            log(";");
        });
        log("\n");
    }
}
