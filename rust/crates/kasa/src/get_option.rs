//! Port of core/parameters/get_option.ml: KaSa's option table and
//! `get_option`.

use crate::superarg::{self, Category, Level, Opt, Outcome, Spec};
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{get_parameters, version_kasa_full_name};
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};

const ACTIONS: Category = ("Actions", 0);
const SYNTAX: Category = ("Syntax", 1);
const OUTPUT: Category = ("Output", 2);
const REACHABILITY: Category = ("Reachability analysis", 3);
const TRACES: Category = ("Trace analysis", 4);
const CONTACT_MAP: Category = ("Contact map", 5);
const INFLUENCE_MAP: Category = ("Influence map", 6);
const FLOW: Category = ("Flow of information", 7);
const DEBUG: Category = ("Debugging information", 8);

/// The options as written in get_option.ml (`options` is its `List.rev`)
const WRITTEN: &[Opt] = &[
    Opt { key: "--do-all", spec: Spec::Multi(&["--compute-contact-map", "--compute-influence-map", "--compute-ODE-flow-of-information", "--compute-potential-cycles", "--compute-stochastic-flow-of-information", "--compute-reachability-analysis"], &[]), msg: "launch everything", cats: &[(ACTIONS, 0)], level: Level::Normal },
    Opt { key: "--reset-all", spec: Spec::Multi(&["--no-compute-contact-map", "--no-compute-influence-map", "--no-compute-ODE-flow-of-information", "--no-compute-potential-cycles", "--no-compute-stochastic-flow-of-information", "--no-compute-reachability-analysis"], &[]), msg: "launch nothing", cats: &[(ACTIONS, 1)], level: Level::Normal },
    Opt { key: "--void", spec: Spec::Void, msg: "", cats: &[(ACTIONS, 2)], level: Level::Normal },
    Opt { key: "-syntax", spec: Spec::Choice(&[("V3", "previous version"), ("V4", "current version")], &["V3", "V4", "3", "4", "v3", "v4"], |c| &mut c.syntax_version), msg: "Version of the lexer/parser", cats: &[(SYNTAX, 1), (ACTIONS, 30)], level: Level::Normal },
    Opt { key: "--compute-contact-map", spec: Spec::Bool(|c| &mut c.do_contact_map), msg: "compute the contact map", cats: &[(ACTIONS, 2), (CONTACT_MAP, 0)], level: Level::Normal },
    Opt { key: "--compute-influence-map", spec: Spec::Bool(|c| &mut c.do_influence_map), msg: "compute the influence map", cats: &[(ACTIONS, 3), (INFLUENCE_MAP, 0)], level: Level::Normal },
    Opt { key: "--influence-map-accuracy-level", spec: Spec::Choice(&[("Indirect", "Ignore gluing compatibility"), ("Direct", "Ignore reachable states"), ("Realisable", "Take into account reachable states")], &["Low", "Medium", "High", "Full"], |c| &mut c.influence_map_accuracy_level), msg: "Tune the accuracy level of the influence map", cats: &[(INFLUENCE_MAP, 1)], level: Level::Normal },
    Opt { key: "--compute-ODE-flow-of-information", spec: Spec::Bool(|c| &mut c.do_ode_flow_of_information), msg: "Compute an approximation of the flow of information in the ODE semantics", cats: &[(ACTIONS, 4), (FLOW, 6)], level: Level::Expert },
    Opt { key: "--compute-potential-cycles", spec: Spec::Bool(|c| &mut c.do_scc), msg: "Compute the bonds that may be involved in polymerisation", cats: &[(ACTIONS, 5), (CONTACT_MAP, 1)], level: Level::Normal },
    Opt { key: "--compute-stochastic-flow-of-information", spec: Spec::Bool(|c| &mut c.do_stochastic_flow_of_information), msg: "Compute an approximation of the flow of information in the stochastic semantics", cats: &[(ACTIONS, 6), (FLOW, 6)], level: Level::Expert },
    Opt { key: "--compute-reachability-analysis", spec: Spec::Bool(|c| &mut c.do_reachability_analysis), msg: "Compute an approximation of the states of agent sites", cats: &[(ACTIONS, 7), (REACHABILITY, 0)], level: Level::Normal },
    Opt { key: "--enable-every-domain", spec: Spec::Multi(&["--contact-map-domain", "dynamic", "--views-domain", "--double-bonds-domain", "--sites-across-bonds-domain"], &[]), msg: "enable every abstract domain", cats: &[(REACHABILITY, 1)], level: Level::Normal },
    Opt { key: "--disable-every-domain", spec: Spec::Multi(&["--contact-map-domain", "static", "--no-views-domain", "--no-double-bonds-domain", "--no-sites-across-bonds-domain"], &[]), msg: "disable every abstract domain", cats: &[(REACHABILITY, 2)], level: Level::Normal },
    Opt { key: "--contact-map-domain", spec: Spec::Choice(&[("static", "Very coarse static abstraction: every bond that occurs in initial states and rhs of rules is considered"), ("dynamic", "More accurate abstraction: only the bonds that occur in the initial state or a rule that has already been applied successfully, are considered")], &[], |c| &mut c.with_dynamic_contact_map), msg: "contact map domain is used to over-approximate side-effects", cats: &[(REACHABILITY, 3)], level: Level::Normal },
    Opt { key: "--views-domain", spec: Spec::Bool(|c| &mut c.with_views_analysis), msg: "enable local views analysis", cats: &[(REACHABILITY, 4)], level: Level::Normal },
    Opt { key: "--counters-domain", spec: Spec::Bool(|c| &mut c.with_counters_analysis), msg: "enable counter analysis", cats: &[(REACHABILITY, 5)], level: Level::Normal },
    Opt { key: "--counters-accuracy", spec: Spec::Choice(&[("non-relational", "Lower and upper bounds for each variable"), ("octagons", "Lower and upper bounds for each variable,  an each sum and each difference among two variables"), ("mi", "Approximate reduced product between intervals and affine relationships")], &["oct", "octo", "octagon", "MI", "Mi", "Oct", "Octo", "Octagon", "Octagons", "non-relational", "nr", "non-rel", "non_rel", "non_relational", "Non-relational", "Nr", "Non-rel", "Non_rel", "Non_relational"], |c| &mut c.counter_analysis_domain), msg: "Abstract domain for counter analysis", cats: &[(REACHABILITY, 6)], level: Level::Normal },
    Opt { key: "--double-bonds-domain", spec: Spec::Bool(|c| &mut c.with_parallel_bonds_analysis), msg: "enable double bonds analysis", cats: &[(REACHABILITY, 7)], level: Level::Normal },
    Opt { key: "--sites-across-bonds-domain", spec: Spec::Bool(|c| &mut c.with_site_across_bonds_analysis), msg: "enable the analysis of the relation among the states of sites in connected agents", cats: &[(REACHABILITY, 8)], level: Level::Normal },
    Opt { key: "--sites-accross-bonds-domain", spec: Spec::Bool(|c| &mut c.with_site_across_bonds_analysis), msg: "enable the analysis of the relation among the states of sites in connected agents", cats: &[(REACHABILITY, 8)], level: Level::Hidden },
    Opt { key: "--compute-symmetries", spec: Spec::Bool(|c| &mut c.do_symmetries), msg: "Look up for pairs of symmetric sites", cats: &[(ACTIONS, 8)], level: Level::Normal },
    Opt { key: "--verbosity-level-for-view-analysis", spec: Spec::Choice(&[("Mute", "No information displayed"), ("Low", "Show analysis result only"), ("Medium", "Also show which rules are applied"), ("High", "Also show when new views are discovered"), ("Full", "Also show which rules are put in the working list")], &[], |c| &mut c.verbosity_level_for_reachability_analysis), msg: "Tune the verbosity level for the view analysis", cats: &[(REACHABILITY, 9)], level: Level::Hidden },
    Opt { key: "--verbosity-level-for-reachability-analysis", spec: Spec::Choice(&[("Mute", "No information displayed"), ("Low", "Show analysis result only"), ("Medium", "Also show which rules are applied"), ("High", "Also show when patterns are discovered"), ("Full", "Also show which rules are put in the working list")], &[], |c| &mut c.verbosity_level_for_reachability_analysis), msg: "Tune the verbosity level for the reachability analysis", cats: &[(REACHABILITY, 10)], level: Level::Normal },
    Opt { key: "--hide-one-d-relations-from-cartesian-decomposition", spec: Spec::Bool(|c| &mut c.hide_one_d_relations_from_cartesian_decomposition), msg: "Filter out 1-d relations from the Cartesian decomposition", cats: &[(REACHABILITY, 11)], level: Level::Developper },
    Opt { key: "--smash-relations", spec: Spec::Bool(|c| &mut c.smash_relations), msg: "Recombine relations to get a more precise & compact output", cats: &[(REACHABILITY, 12)], level: Level::Developper },
    Opt { key: "--output-mode-for-reachability-analysis", spec: Spec::Choice(&[("raw", "no post-processing"), ("kappa", "kappa mode"), ("english", "natural language")], &[], |c| &mut c.use_natural_language), msg: "post-process relation and output the result in the chosen format", cats: &[(REACHABILITY, 13)], level: Level::Normal },
    Opt { key: "--compute-local-traces", spec: Spec::Bool(|c| &mut c.compute_local_traces), msg: "Compute the local traces of interesting parts of agent interfaces", cats: &[(ACTIONS, 9), (TRACES, 0)], level: Level::Normal },
    Opt { key: "--show-rule-names-in-local-traces", spec: Spec::Bool(|c| &mut c.show_rule_names_in_local_traces), msg: "Annotate each transition with the name of the rules in trace abstraction", cats: &[(TRACES, 1)], level: Level::Normal },
    Opt { key: "--use-macrotransitions-in-local-traces", spec: Spec::Bool(|c| &mut c.use_macrotransitions_in_local_traces), msg: "Use macrotransitions to get a compact trace up to change of the interleaving order of commuting microtransitions", cats: &[(TRACES, 2)], level: Level::Normal },
    Opt { key: "--ignore-trivial-losanges", spec: Spec::Bool(|c| &mut c.do_not_compress_trivial_losanges), msg: "Do not use macrotransitions for simplifying trivial losanges", cats: &[(TRACES, 3)], level: Level::Expert },
    Opt { key: "--add-singular-macrostates", spec: Spec::Bool(|c| &mut c.add_singular_macrostates), msg: "Complete the simplicial complexes with singular intersection of higher-dimension faces", cats: &[(TRACES, 4)], level: Level::Hidden },
    Opt { key: "--add-singular-microstates", spec: Spec::Bool(|c| &mut c.add_singular_microstates), msg: "Complete the simplicial complexes with singular intersection of higher-dimension faces", cats: &[(TRACES, 5)], level: Level::Hidden },
    Opt { key: "--compute-separating-transitions", spec: Spec::Bool(|c| &mut c.compute_separating_transitions), msg: "Compute the transitions that separates strongly connected set of configurations", cats: &[(ACTIONS, 10), (TRACES, 6)], level: Level::Normal },
    Opt { key: "--output-directory", spec: Spec::MultiExt(&[("--output-contact-map-directory", ""), ("--output-influence-map-directory", ""), ("--output-local-traces-directory", ""), ("--output-log-directory", "")]), msg: "Default repository for outputs", cats: &[(OUTPUT, 0)], level: Level::Normal },
    Opt { key: "--output-contact-map-directory", spec: Spec::String(|c| &mut c.output_cm_directory), msg: "put the contact map file in this directory", cats: &[(OUTPUT, 0), (CONTACT_MAP, 3)], level: Level::Normal },
    Opt { key: "--output-contact-map", spec: Spec::String(|c| &mut c.contact_map_file), msg: "file name for the contact map output", cats: &[(OUTPUT, 1), (CONTACT_MAP, 4)], level: Level::Normal },
    Opt { key: "--contact-map-format", spec: Spec::Choice(&[("DOT", "dot format"), ("GEPHI", "Gephi format")], &[], |c| &mut c.contact_map_format), msg: "Tune the output format for the contact map", cats: &[(OUTPUT, 2), (CONTACT_MAP, 5)], level: Level::Normal },
    Opt { key: "--contact-map-accuracy-level", spec: Spec::Choice(&[("Low", "Collect info from rhs of rules and initial state"), ("High", "Only consider reachable rules")], &[], |c| &mut c.contact_map_accuracy_level), msg: "Tune the accuracy level of the contact map", cats: &[(CONTACT_MAP, 6)], level: Level::Normal },
    Opt { key: "--polymer-detection-accuracy-level", spec: Spec::Choice(&[("Low", "based only on the contact map"), ("High", "use reachability analysis as well")], &[], |c| &mut c.scc_accuracy_level), msg: "Tune the accuracy level of the detection of polymers", cats: &[(CONTACT_MAP, 7)], level: Level::Normal },
    Opt { key: "--pure-contact", spec: Spec::Bool(|c| &mut c.pure_contact), msg: "show in the contact map  only the sites with a binding state", cats: &[(CONTACT_MAP, 8)], level: Level::Expert },
    Opt { key: "--output-influence-map-directory", spec: Spec::String(|c| &mut c.output_im_directory), msg: "put the influence map file in this directory", cats: &[(OUTPUT, 3), (INFLUENCE_MAP, 2)], level: Level::Normal },
    Opt { key: "--output-influence-map", spec: Spec::String(|c| &mut c.influence_map_file), msg: "file name for the influence map", cats: &[(OUTPUT, 3), (INFLUENCE_MAP, 3)], level: Level::Normal },
    Opt { key: "--influence-map-format", spec: Spec::Choice(&[("DOT", "dot format"), ("DIM", "DIM format"), ("HTML", "HTML format")], &[], |c| &mut c.influence_map_format), msg: "Tune the output format for the influence map", cats: &[(OUTPUT, 4), (INFLUENCE_MAP, 4)], level: Level::Normal },
    Opt { key: "--output-local-traces-directory", spec: Spec::String(|c| &mut c.output_local_trace_directory), msg: "put the files about local traces in this directory", cats: &[(OUTPUT, 5), (TRACES, 7)], level: Level::Normal },
    Opt { key: "--local-traces-format", spec: Spec::Choice(&[("DOT", "dot format"), ("HTML", "HTML format")], &[], |c| &mut c.local_trace_format), msg: "Tune the output format for the local transition systems", cats: &[(OUTPUT, 6), (TRACES, 8)], level: Level::Normal },
    Opt { key: "--output-log-directory", spec: Spec::String(|c| &mut c.output_directory), msg: "put the log files in this directory", cats: &[(OUTPUT, 7), (DEBUG, 0)], level: Level::Expert },
    Opt { key: "--debug", spec: Spec::Bool(|c| &mut c.trace), msg: "dump debugging information", cats: &[(DEBUG, 1)], level: Level::Expert },
    Opt { key: "--debug-mode", spec: Spec::Bool(|c| &mut c.trace), msg: "dump debugging information", cats: &[(DEBUG, 2)], level: Level::Hidden },
    Opt { key: "--debugging-mode", spec: Spec::Bool(|c| &mut c.trace), msg: "dump debugging information", cats: &[(DEBUG, 3)], level: Level::Hidden },
    Opt { key: "--unsafe-mode", spec: Spec::Bool(|c| &mut c.unsafe_), msg: "exceptions are gathered at the end of the computation, instead of halting it ", cats: &[(DEBUG, 4)], level: Level::Expert },
    Opt { key: "--print-efficiency", spec: Spec::Bool(|c| &mut c.print_efficiency), msg: "prompt CPU time and various datas", cats: &[(DEBUG, 5)], level: Level::Expert },
    Opt { key: "--backdoor-dump-nbr-rules", spec: Spec::Bool(|c| &mut c.backdoor_nbr_of_rules), msg: "dump the number of rules", cats: &[], level: Level::Hidden },
    Opt { key: "--backdoor-dump-nbr-constraints", spec: Spec::Bool(|c| &mut c.backdoor_nbr_of_constraints), msg: "dump the number of refinement constraints", cats: &[], level: Level::Hidden },
    Opt { key: "--backdoor-dump-nbr-nr-constraints", spec: Spec::Bool(|c| &mut c.backdoor_nbr_of_nr_constraints), msg: "dump the number of non relational refinement constraints", cats: &[], level: Level::Hidden },
    Opt { key: "--backdoor-dump-nbr-influences", spec: Spec::Bool(|c| &mut c.backdoor_nbr_of_influences), msg: "dump the number of influence relations", cats: &[], level: Level::Hidden },
    Opt { key: "--backdoor-dump-nbr-dead-rules", spec: Spec::Bool(|c| &mut c.backdoor_nbr_of_dead_rules), msg: "dump the number of dead rules", cats: &[], level: Level::Hidden },
    Opt { key: "--backdoor-dump-nbr-non-weakly-reversible-transitions", spec: Spec::Bool(|c| &mut c.backdoor_nbr_of_non_weakly_reversible_transitions), msg: "dump the number of non weakly reversible transitions", cats: &[], level: Level::Hidden },
    Opt { key: "--backdoor-dump-nbr-of-rules-with-non-weakly-reversible-transitions", spec: Spec::Bool(|c| &mut c.backdoor_nbr_of_rules_with_non_weakly_reversible_transitions), msg: "dump the number of rules with non weakly reversible transitions", cats: &[], level: Level::Hidden },
    Opt { key: "--backdoor-dump-nbr-scc", spec: Spec::Bool(|c| &mut c.backdoor_nbr_of_scc), msg: "dump the number of strongly connected components", cats: &[], level: Level::Hidden },
    Opt { key: "--backdoor-dump-average-scc", spec: Spec::Bool(|c| &mut c.backdoor_average_size_of_scc), msg: "dump the average size of strongly connected components", cats: &[], level: Level::Hidden },
    Opt { key: "--backdoor-dump-timing", spec: Spec::Bool(|c| &mut c.backdoor_timing), msg: "dump CPU time", cats: &[], level: Level::Hidden },
    Opt { key: "--backdoor-file", spec: Spec::String(|c| &mut c.backdoor_file), msg: "select the file to dump backdoor information", cats: &[], level: Level::Hidden },
    Opt { key: "--backdoor-directory", spec: Spec::String(|c| &mut c.backdoor_directory), msg: "select the directory for the file to dump backdoor information", cats: &[], level: Level::Hidden },];

/// `options` (`List.rev` of the written list)
pub fn options() -> Vec<Opt> {
    WRITTEN.iter().rev().copied().collect()
}

/// How `get_option` ends
pub enum GetOption {
    /// the parameters and the input files (`FileNames.input`)
    Ok(Box<Parameters>, Vec<String>),
    /// `exit 0` (help or version printed)
    Exit0,
    /// `Failure "bad option"` (message printed on stdout)
    BadOption,
    /// an exception of `get_parameters` (e.g. `Sys_error`)
    Exn(Exn),
}

/// `get_option error` on the arguments after the program name.
/// `input` is `FileNames.input` (kept between the two calls of KaSa).
pub fn get_option(args: &[String], input: &mut Vec<String>) -> GetOption {
    let title = version_kasa_full_name();
    match superarg::parse(&title, &options(), args) {
        Err(superarg::BadOption) => return GetOption::BadOption,
        Ok(Some(Outcome::Exit0)) => return GetOption::Exit0,
        Ok(Some(Outcome::Files(f))) => *input = f,
        Ok(None) => (),
    }
    match get_parameters(None, CalledFrom::KaSa) {
        Ok(p) => GetOption::Ok(Box::new(p), input.clone()),
        Err(e) => GetOption::Exn(e),
    }
}
