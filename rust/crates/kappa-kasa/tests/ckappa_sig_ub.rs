//! Pins of the upstream bugs of `Ckappa_sig` (UB-80, UB-81).

use kappa_kasa::frontend::ckappa_sig::{
    add_agent, dummy_agent, has_counter, Counter, Interface, Link, Mixture, Port,
};
use kappa_params::exception::catch;
use kappa_params::exception_without_parameter::empty_exceptions_caught_and_uncaught;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::get_parameters;
use kappa_params::remanent_parameters_sig::CalledFrom;
use std::rc::Rc;

fn port(n: &str) -> Port {
    Port {
        port_name: n.into(),
        port_int: vec![],
        port_link: Link::Free,
        port_free: None,
    }
}

#[test]
fn ub81_has_counter_looks_for_a_site_after_a_port() {
    // KaSa's parameters (and the oracles) write output/profiling.html in
    // the current directory: work outside the source tree
    let wd = std::env::temp_dir().join("kappa-kasa-tests");
    std::fs::create_dir_all(wd.join("output")).unwrap();
    std::env::set_current_dir(&wd).unwrap();
    let c = Counter {
        counter_name: "c".into(),
        counter_test: None,
        counter_delta: None,
    };
    let i1 = Interface::PortSep(
        port("p"),
        Rc::new(Interface::CounterSep(
            c.clone(),
            Rc::new(Interface::EmptyIntf),
        )),
    );
    assert!(!has_counter("c", &i1));
    let i2 = Interface::PortSep(
        port("p"),
        Rc::new(Interface::PortSep(port("c"), Rc::new(Interface::EmptyIntf))),
    );
    assert!(has_counter("c", &i2));
    let i3 = Interface::CounterSep(c, Rc::new(Interface::EmptyIntf));
    assert!(has_counter("c", &i3));
}

#[test]
fn ub80_add_agent_at_a_skip() {
    // KaSa's parameters (and the oracles) write output/profiling.html in
    // the current directory: work outside the source tree
    let wd = std::env::temp_dir().join("kappa-kasa-tests");
    std::fs::create_dir_all(wd.join("output")).unwrap();
    std::env::set_current_dir(&wd).unwrap();
    let p = get_parameters(None, CalledFrom::Server).unwrap();
    let m = Mixture::Skip(Rc::new(Mixture::EmptyMix));
    // at the SKIP itself: OCaml overflows its stack
    let r = catch(|| add_agent(&p, empty_exceptions_caught_and_uncaught(), 0, "A", &m));
    assert!(matches!(r, Err(Exn::StackOverflow)));
    // below a SKIP: the updated tail is dropped
    let (_, m2) = add_agent(&p, empty_exceptions_caught_and_uncaught(), 2, "A", &m);
    assert_eq!(m2, m);
    // on an empty mixture: two SKIPs then the agent
    let (_, m3) = add_agent(
        &p,
        empty_exceptions_caught_and_uncaught(),
        2,
        "A",
        &Mixture::EmptyMix,
    );
    let a = kappa_kasa::frontend::ckappa_sig::Agent {
        agent_name: "A".into(),
        ..dummy_agent()
    };
    let expect = Mixture::Skip(Rc::new(Mixture::Skip(Rc::new(Mixture::Comma(
        a,
        Rc::new(Mixture::EmptyMix),
    )))));
    assert_eq!(m3, expect);
}
