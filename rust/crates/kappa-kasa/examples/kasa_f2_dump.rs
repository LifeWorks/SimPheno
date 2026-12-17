//! Rust mirror of dev/oracle/oracle_kasa_f2.ml (`List_tokens`, `Handler`,
//! `Print_handler` dump): `kasa_f2_dump SYNTAX TRACE FILE...`.

use kappa_grammar::driver::{parse_files_logged, Syntax};
use kappa_kasa::frontend::cckappa_sig::KappaHandler;
use kappa_kasa::frontend::ckappa_sig::{CBindingState, SiteType};
use kappa_kasa::frontend::handler as h;
use kappa_kasa::frontend::list_tokens::scan_compil;
use kappa_kasa::frontend::prepreprocess::translate_compil;
use kappa_kasa::frontend::print_handler;
use kappa_logging::lfprintf;
use kappa_logging::loggers::print_newline;
use kappa_params::exception::catch;
use kappa_params::exception_without_parameter::{
    empty_exceptions_caught_and_uncaught, to_json, Errors,
};
use kappa_params::remanent_parameters::{get_logger, get_parameters, update_prefix};
use kappa_params::remanent_parameters_sig::{CalledFrom, MarshalisableParameters, Parameters, Tm};
use ocaml_compat::stdio;
use std::rc::Rc;

fn det(p: Parameters) -> Parameters {
    let m = MarshalisableParameters {
        command_line: Rc::from(vec!["KaSa".to_string(), "oracle".to_string()]),
        // Unix.gmtime 0.
        launching_date: Tm {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 1,
            tm_mon: 0,
            tm_year: 70,
        },
        time_shift: 0,
        hostname: "host".into(),
        version: "VERSION".into(),
        tk_interface: false,
        ..(*p.marshalisable_parameters).clone()
    };
    Parameters {
        marshalisable_parameters: Rc::new(m),
        ..p
    }
}

fn queries(p: &Parameters, error: Errors, handler: &KappaHandler) -> Errors {
    let log = get_logger(p).clone();
    let line = |s: &str| {
        lfprintf!(&log, "%s", s);
        print_newline(&log);
    };
    let mut error = error;
    let q = |error: &mut Errors, name: String, f: &mut dyn FnMut(Errors) -> (Errors, String)| {
        let e0 = error.clone();
        match catch(|| f(e0)) {
            Ok((e, s)) => {
                *error = e;
                line(&format!("{name} = {s}"));
            }
            Err(e) => line(&format!("{name} EXN {}", e.to_printexc())),
        }
    };
    let site_str = |x: &SiteType<String, String, String>| match x {
        SiteType::Internal(s) => format!("I {s}"),
        SiteType::Binding(s) => format!("B {s}"),
        SiteType::Counter(s) => format!("C {s}"),
    };
    let state_str = |x: &kappa_kasa::frontend::ckappa_sig::StateP| match x {
        SiteType::Internal(s) => format!("I {s}"),
        SiteType::Binding(CBindingState::CFree) => "B free".to_string(),
        SiteType::Binding(CBindingState::CLnkType(a, s)) => format!("B {a}.{s}"),
        SiteType::Counter(s) => format!("C {s}"),
    };
    let nagents = h::nagents(p, &error, handler);
    let nsites = h::get_nsites(handler);
    let nguard = h::get_nr_guard_parameters(handler);
    line(&format!(
        "nagents={nagents} nsites={nsites} nguard={nguard} nrules={} nvars={}",
        h::nrules(p, &error, handler),
        h::nvars(p, &error, handler)
    ));
    let join = |l: &[i64]| {
        l.iter()
            .map(|x| x.to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    for a in 0..=nagents {
        let pa = format!("agent {a}");
        q(&mut error, format!("{pa} string_of_agent"), &mut |e| {
            h::string_of_agent(p, e, handler, a)
        });
        q(&mut error, format!("{pa} translate_agent"), &mut |e| {
            h::translate_agent(p, e, handler, a)
        });
        q(&mut error, format!("{pa} translate_agent_pos"), &mut |e| {
            h::translate_agent_gen(Some(("f2", 1)), None, "msg", p, e, handler, a)
        });
        q(&mut error, format!("{pa} info_of_agent"), &mut |e| {
            let (e, (n, l, k)) = h::info_of_agent(p, e, handler, &(), a);
            let l: Vec<String> = l.iter().map(|x| x.to_ocaml_string()).collect();
            (e, format!("{n} {k} [{}]", l.join("; ")))
        });
        let e0 = error.clone();
        let (e, last) = catch(|| h::last_site_of_agent(p, e0.clone(), handler, a))
            .unwrap_or((error.clone(), -2));
        error = e;
        line(&format!("{pa} last_site {last}"));
        q(
            &mut error,
            format!("{pa} complementary_interface"),
            &mut |e| {
                let (e, l) = h::complementary_interface(p, e, handler, a, &[0, 2]);
                (e, join(&l))
            },
        );
        for s in 0..=last + 1 {
            let ps = format!("{pa} site {s}");
            q(&mut error, format!("{ps} translate_site"), &mut |e| {
                let (e, x) = h::translate_site(p, e, handler, a, s);
                (e, site_str(&x))
            });
            q(&mut error, format!("{ps} is_binding_site"), &mut |e| {
                let (e, x) = h::is_binding_site(p, e, handler, a, s);
                (e, x.to_string())
            });
            q(&mut error, format!("{ps} is_internal_site"), &mut |e| {
                let (e, x) = h::is_internal_site(p, e, handler, a, s);
                (e, x.to_string())
            });
            q(&mut error, format!("{ps} is_counter"), &mut |e| {
                let (e, x) = h::is_counter(p, e, handler, a, s);
                (e, x.to_string())
            });
            q(&mut error, format!("{ps} string_of_site"), &mut |e| {
                h::string_of_site(p, e, handler, None, false, a, s)
            });
            q(&mut error, format!("{ps} string_of_site_p"), &mut |e| {
                h::string_of_site(p, e, handler, None, true, a, s)
            });
            q(
                &mut error,
                format!("{ps} string_of_site_state0"),
                &mut |e| h::string_of_site(p, e, handler, Some(0), false, a, s),
            );
            q(
                &mut error,
                format!("{ps} string_of_site_contact_map"),
                &mut |e| h::string_of_site_contact_map(p, e, handler, a, s),
            );
            q(&mut error, format!("{ps} file_name"), &mut |e| {
                h::string_of_site_in_file_name(p, e, handler, a, s)
            });
            q(&mut error, format!("{ps} update_views"), &mut |e| {
                h::string_of_site_update_views(p, e, handler, a, s)
            });
            q(&mut error, format!("{ps} has_a_binding_state"), &mut |e| {
                let (e, x) = h::has_a_binding_state(p, e, handler, a, s);
                (e, x.to_string())
            });
            q(&mut error, format!("{ps} state_list"), &mut |e| {
                let (e, l) = h::state_list(p, handler, e, a, s);
                (e, join(&l))
            });
            let e0 = error.clone();
            let (e, last_st) = catch(|| h::last_state_of_site(p, e0.clone(), handler, a, s))
                .unwrap_or((error.clone(), -2));
            error = e;
            line(&format!("{ps} last_state {last_st}"));
            for st in 0..=last_st + 1 {
                let pst = format!("{ps} state {st}");
                q(&mut error, format!("{pst} translate_state"), &mut |e| {
                    let (e, x) = h::translate_state(p, e, handler, a, s, st);
                    (e, state_str(&x))
                });
                q(&mut error, format!("{pst} string_of_state"), &mut |e| {
                    h::string_of_state(p, e, handler, a, s, st)
                });
                q(&mut error, format!("{pst} fully"), &mut |e| {
                    h::string_of_state_fully_deciphered(p, e, handler, a, s, st)
                });
                q(&mut error, format!("{pst} dual"), &mut |e| {
                    let (e, x) = h::dual(p, e, handler, a, s, st);
                    (
                        e,
                        match x {
                            None => "None".to_string(),
                            Some((x, y, z)) => format!("{x}.{y}.{z}"),
                        },
                    )
                });
                if let (_, Some((a2, s2, _))) = h::dual(p, error.clone(), handler, a, s, st) {
                    q(&mut error, format!("{pst} id_of_binding_type"), &mut |e| {
                        let (e, x) = h::id_of_binding_type(p, e, handler, a, s, a2, s2);
                        (e, x.to_string())
                    });
                }
            }
        }
        for v in 0..=nsites + nguard {
            let pv = format!("{pa} var {v}");
            q(&mut error, format!("{pv} natural"), &mut |e| {
                h::string_of_site_or_guard_in_natural_language(p, e, handler, a, v)
            });
            q(&mut error, format!("{pv} contact_map"), &mut |e| {
                h::string_of_site_or_guard_contact_map_gen(None, None, "", p, e, handler, a, v)
            });
            q(&mut error, format!("{pv} with_guard 1"), &mut |e| {
                h::string_of_state_fully_deciphered_with_guard(p, e, handler, a, v, 1)
            });
        }
    }
    error
}

fn run() -> i32 {
    let args: Vec<String> = std::env::args().collect();
    let syntax = args[1].clone();
    let trace = args[2] == "1";
    let files: Vec<String> = args[3..].to_vec();
    kappa_params::config::update(|c| {
        c.syntax_version = syntax.clone();
        c.trace = trace;
    });
    let p = match get_parameters(None, CalledFrom::KaSa) {
        Ok(p) => det(p),
        Err(e) => {
            stdio::print_out(format!("EXN {}\n", e.to_printexc()));
            return 2;
        }
    };
    let sv = if matches!(syntax.as_str(), "3" | "v3" | "V3") {
        Syntax::V3
    } else {
        Syntax::V4
    };
    let compil = match parse_files_logged(
        sv,
        &files,
        |f| std::fs::read(ocaml_compat::ostr::path(f)).map_err(|e| e.to_string()),
        &mut |s| {
            stdio::with_out(|f| {
                f.print_string(s);
                f.print_newline();
            })
        },
    ) {
        Ok(c) => c,
        Err(_) => {
            stdio::print_out("PARSE ERROR\n");
            return 3;
        }
    };
    let log = get_logger(&p).clone();
    let r = catch(|| {
        let (error, refined) =
            translate_compil(&p, empty_exceptions_caught_and_uncaught(), &compil);
        let (error, handler) = scan_compil(&p, error, &refined);
        let error = print_handler::print_handler(&update_prefix(&p, "Signature:"), error, &handler);
        let error = queries(&p, error, &handler);
        let error = print_handler::dot_of_contact_map(Some(&log), &p, error, &handler);
        print_handler::gexf_of_contact_map(Some(&log), &p, error, &handler)
    });
    stdio::with_out(|f| f.print_flush());
    match r {
        Ok(error) => stdio::print_out(format!("{}\n", to_json(&error).to_compact_string())),
        Err(e) => stdio::print_out(format!("EXN {}\n", e.to_printexc())),
    }
    stdio::flush_out();
    0
}

fn main() {
    let code = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(run)
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
