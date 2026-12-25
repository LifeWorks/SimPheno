//! Port of the memo-table printers of boolean_mvbdu.ml (Phase 8d, for the
//! sanity test): `print_boolean_mvbdu`, `split_memo`, `print_hash1` ..
//! `print_hash10`, `print_gen`, `print_memo`.
//!
//! As in OCaml, the table titles ("Print Hash_N:") and `print_int` go to
//! the `stdout` channel (`Printf`), everything else to the logger
//! (`Format`).

use crate::boolean_mvbdu::{Handler, Hash1, Hash2};
use crate::list_algebra::{print_association_list, print_variables_list};
use crate::mvbdu_core;
use crate::mvbdu_sig::Mvbdu;
use kappa_logging::lfprintf;
use kappa_logging::loggers::print_newline;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters::{get_logger, get_prefix, get_symbols, update_prefix};
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{Storage, R};

/// `print_boolean_mvbdu parameters error mvbdu`
pub fn print_boolean_mvbdu(parameters: &Parameters, error: Errors, mvbdu: &Mvbdu) -> Errors {
    mvbdu_core::print_mvbdu(
        error,
        &mut |error, parameters, a| {
            lfprintf!(get_logger(parameters), "%s %s", get_prefix(parameters), if a { "true" } else { "false" });
            print_newline(get_logger(parameters));
            error
        },
        &|i| format!("x{i}"),
        parameters,
        mvbdu,
    )
}

fn print1<A: Clone>(
    p: &Parameters,
    error: Errors,
    t: &crate::boolean_mvbdu::T1<A>,
    f: &mut dyn FnMut(&Parameters, Errors, A) -> R<Errors>,
) -> R<Errors> {
    Hash1::print(p, error, f, t)
}

fn print2<A: Clone>(
    p: &Parameters,
    error: Errors,
    t: &crate::boolean_mvbdu::T2<A>,
    f: &mut dyn FnMut(&Parameters, Errors, A) -> R<Errors>,
) -> R<Errors> {
    Hash2::print(p, error, f, t)
}

fn title(t: &str) {
    ocaml_compat::stdio::print_out(format!("{t}:\n"));
}

fn prefixed(p: &Parameters, pref: &str) -> Parameters {
    update_prefix(p, pref)
}

/// `print_memo error handler parameters`
pub fn print_memo(error: Errors, handler: &Handler, parameters: &Parameters) -> R<Errors> {
    let x = handler.memo_tables();
    lfprintf!(get_logger(parameters), "%s", get_prefix(parameters));
    print_newline(get_logger(parameters));
    let mut error = error;
    let mut pm = |p: &Parameters, e: Errors, m: Mvbdu| -> R<Errors> { Ok(print_boolean_mvbdu(p, e, &m)) };
    // Hash_1: _ -> mvbdu
    title("Print Hash_1");
    for (pref, t) in [
        ("id:", &x.boolean_mvbdu_identity),
        ("not:", &x.boolean_mvbdu_not),
        ("clean_head:", &x.boolean_mvbdu_clean_head),
        ("keep_head_only:", &x.boolean_mvbdu_keep_head_only),
    ] {
        error = print1(&prefixed(parameters, pref), error, t, &mut pm)?;
    }
    // Hash_2: _ -> _ -> mvbdu
    title("Print Hash_2");
    for (pref, t) in [
        ("and:", &x.boolean_mvbdu_and),
        ("or:", &x.boolean_mvbdu_or),
        ("xor:", &x.boolean_mvbdu_xor),
        ("nand:", &x.boolean_mvbdu_nand),
        ("<=>:", &x.boolean_mvbdu_equiv),
        ("<=:", &x.boolean_mvbdu_is_implied),
        ("=>:", &x.boolean_mvbdu_imply),
        ("not <=:", &x.boolean_mvbdu_nis_implied),
        ("not =>:", &x.boolean_mvbdu_nimply),
        ("not:", &x.boolean_mvbdu_nor),
        ("fst:", &x.boolean_mvbdu_fst),
        ("not fst:", &x.boolean_mvbdu_nfst),
        ("snd:", &x.boolean_mvbdu_snd),
        ("not snd:", &x.boolean_mvbdu_nsnd),
        ("reset:", &x.boolean_mvbdu_redefine),
        ("rename:", &x.boolean_mvbdu_monotonicaly_rename),
        ("project_onto:", &x.boolean_mvbdu_project_keep_only),
        ("project_away:", &x.boolean_mvbdu_project_abstract_away),
    ] {
        error = print2(&prefixed(parameters, pref), error, t, &mut pm)?;
    }
    // Hash_3: _ -> int (`print_int` on stdout)
    title("Print Hash_3");
    for (pref, t) in [("width", &x.boolean_mvbdu_width), ("height", &x.boolean_mvbdu_height)] {
        error = print1(&prefixed(parameters, pref), error, t, &mut |_, e, c: i64| {
            ocaml_compat::stdio::print_out(c.to_string());
            Ok(e)
        })?;
    }
    title("Print Hash_4");
    error = print1(&prefixed(parameters, "variables_of:"), error, &x.boolean_mvbdu_variables_of_mvbdu, &mut |p, e, c| {
        print_variables_list(p, &c);
        Ok(e)
    })?;
    title("Print Hash_5");
    error = print2(&prefixed(parameters, "merge:"), error, &x.boolean_mvbdu_merge_variables_lists, &mut |p, e, c| {
        print_variables_list(p, &c);
        Ok(e)
    })?;
    title("Print Hash_6");
    error = print2(&prefixed(parameters, "overwrite:"), error, &x.boolean_mvbdu_overwrite_association_list, &mut |p, e, c| {
        print_association_list(p, &c);
        Ok(e)
    })?;
    title("Print Hash_7");
    error = print1(
        &prefixed(parameters, "extensional_of_variables_list:"),
        error,
        &x.boolean_mvbdu_extensional_description_of_variables_list,
        &mut |a, b, c| {
            let log = get_logger(a);
            lfprintf!(log, "%s", get_prefix(a));
            for i in c.iter() {
                lfprintf!(log, "%i;", *i);
            }
            print_newline(log);
            Ok(b)
        },
    )?;
    title("Print Hash_8");
    error = print1(
        &prefixed(parameters, "Boolean_mvbdu_extensional_description_of_association_list:"),
        error,
        &x.boolean_mvbdu_extensional_description_of_association_list,
        &mut |a, b, c| {
            let log = get_logger(a);
            lfprintf!(log, "%s", get_prefix(a));
            for (i, j) in c.iter() {
                lfprintf!(log, "%i,%i;", *i, *j);
            }
            print_newline(log);
            Ok(b)
        },
    )?;
    title("Print Hash_9");
    let minus = get_symbols(parameters).minus_infinity;
    let plus = get_symbols(parameters).plus_infinity;
    error = print1(
        &prefixed(parameters, "Boolean_mvbdu_extensional_description_of_range_list:"),
        error,
        &x.boolean_mvbdu_extensional_description_of_range_list,
        &mut |a, b, c| {
            let log = get_logger(a);
            lfprintf!(log, "%s", get_prefix(a));
            for (i, (lo, hi)) in c.iter() {
                let lo = lo.map_or_else(|| minus.to_string(), |x| x.to_string());
                let hi = hi.map_or_else(|| plus.to_string(), |x| x.to_string());
                lfprintf!(log, "%i,[%s,%s];", *i, lo.as_str(), hi.as_str());
            }
            print_newline(log);
            Ok(b)
        },
    )?;
    title("Print Hash_10");
    error = print1(
        &prefixed(parameters, "Boolean_mvbdu_extensional_description_of_mvbdu:"),
        error,
        &x.boolean_mvbdu_extensional_description_of_mvbdu,
        &mut |a, b, c| {
            let log = get_logger(a);
            lfprintf!(log, "%s", get_prefix(a));
            for l in c.iter() {
                for (i, j) in l {
                    lfprintf!(log, "%i,%i;", *i, *j);
                }
                lfprintf!(log, "\n");
            }
            lfprintf!(log, "\n");
            Ok(b)
        },
    )?;
    Ok(error)
}
