//! Port of core/KaSa_rep/frontend/print_handler.ml (`Print_handler`):
//! pretty printing of the kappa handler, and the contact map of the handler
//! in dot and gexf.

use super::cckappa_sig::KappaHandler;
use super::ckappa_sig::{
    get_agent_color, get_agent_shape, AgentDic, CBindingState, SiteDic, SiteType, StateDic, StateP,
    DUMMY_SITE_NAME,
};
use super::handler;
use crate::ok;
use kappa_logging::graph_loggers::{dot_color_encoding, shape_in_dot};
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, close_logger, flush_logger, print_newline, Logger};
use kappa_params::exception::{raise, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::headers;
use kappa_params::remanent_parameters::{
    get_contact_map, get_logger, get_prefix, open_contact_map_file, set_logger, update_prefix,
};
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{
    NearlyInfImperatif, NearlyInfIntIntIntStorageImperatifImperatifImperatif,
    NearlyInfIntIntStorageImperatifImperatif, Storage,
};
use kappa_toolset::misc_sa;

pub const FILE: &str = "core/KaSa_rep/frontend/print_handler.ml";

fn pos(line: i64) -> kappa_params::exception::Pos<'static> {
    (FILE, line)
}

/// `trace`
pub const TRACE: bool = false;
pub const LOCAL_TRACE: bool = false;

/// `print_state parameters state`
pub fn print_state(parameters: &Parameters, state: &StateP) {
    let logger = get_logger(parameters);
    let prefix = get_prefix(parameters);
    match state {
        SiteType::Internal(a) => lfprintf!(logger, "%s%s", prefix, a.as_str()),
        SiteType::Counter(a) => lfprintf!(logger, "%s%i", prefix, *a),
        SiteType::Binding(CBindingState::CFree) => lfprintf!(logger, "%sfree", prefix),
        SiteType::Binding(CBindingState::CLnkType(a, b)) => lfprintf!(
            logger,
            "%sagent_type:%s@@site_type:%s",
            prefix,
            a.to_string().as_str(),
            b.to_string().as_str()
        ),
    }
}

/// `print_site parameters site`
pub fn print_site(parameters: &Parameters, site: &super::ckappa_sig::Site) {
    let logger = get_logger(parameters);
    let prefix = get_prefix(parameters);
    match site {
        SiteType::Internal(a) => lfprintf!(logger, "%s%s(internal state)", prefix, a.as_str()),
        SiteType::Counter(a) => lfprintf!(logger, "%s%s(counter value)", prefix, a.as_str()),
        SiteType::Binding(a) => lfprintf!(logger, "%s%s(binding state)", prefix, a.as_str()),
    }
}

/// `string_of_site _parameters site`
pub fn string_of_site(_parameters: &Parameters, site: &super::ckappa_sig::Site) -> String {
    match site {
        SiteType::Internal(a) => format!("{a}(internal state)"),
        SiteType::Binding(a) => format!("{a}(binding state)"),
        SiteType::Counter(a) => format!("{a} (counter value)"),
    }
}

/// `print_handler parameters error handler`
pub fn print_handler(parameters: &Parameters, error: Errors, handler: &KappaHandler) -> Errors {
    let log = get_logger(parameters).clone();
    lfprintf!(&log, "%s", get_prefix(parameters));
    print_newline(&log);
    let parameters_agent = update_prefix(parameters, "agents:");
    lfprintf!(&log, "%s", get_prefix(&parameters_agent));
    print_newline(&log);
    let error = AgentDic::iter(
        &parameters_agent,
        error,
        &mut |_parameters, error, i, agent_name, _, _| {
            let logger = get_logger(&parameters_agent);
            lfprintf!(
                logger,
                "%sagent_type:%s:%s",
                get_prefix(&parameters_agent),
                i.to_string().as_str(),
                agent_name.as_str()
            );
            print_newline(logger);
            error
        },
        &handler.agents_dic,
    );
    let parameters_sites = update_prefix(parameters, "sites:");
    lfprintf!(&log, "%s", get_prefix(&parameters_sites));
    print_newline(&log);
    let error = ok(NearlyInfImperatif::print(
        &parameters_sites,
        error,
        &mut |parameters, error, a: SiteDic| {
            Ok(SiteDic::iter(
                parameters,
                error,
                &mut |parameters, error, i, site, _, _| {
                    let parameters = update_prefix(parameters, &format!("site_type:{i}->"));
                    print_site(&parameters, site);
                    print_newline(&log);
                    error
                },
                &a,
            ))
        },
        &handler.sites,
    ));
    let parameters_states = update_prefix(parameters, "states:");
    lfprintf!(&log, "%s \n", get_prefix(&parameters_states));
    let error = ok(NearlyInfIntIntStorageImperatifImperatif::print(
        &parameters_states,
        error,
        &mut |parameters, error, a: StateDic| {
            Ok(StateDic::iter(
                parameters,
                error,
                &mut |parameters, error, i, state, _, _| {
                    let parameters = update_prefix(parameters, &format!("state_id:{i}->"));
                    print_state(&parameters, state);
                    loggers::fprintf(get_logger(&parameters), "\n", &mut []);
                    error
                },
                &a,
            ))
        },
        &handler.states_dic,
    ));
    let parameters_duals = update_prefix(parameters, "duals:");
    lfprintf!(&log, "%s \n", get_prefix(&parameters_duals));
    ok(NearlyInfIntIntIntStorageImperatifImperatifImperatif::print(
        &parameters_duals,
        error,
        &mut |parameters, error, (a, b, c): (i64, i64, i64)| {
            lfprintf!(
                &log,
                "%sagent_type:%s,site_type:%s,state_id:%s\n",
                get_prefix(parameters),
                a.to_string().as_str(),
                b.to_string().as_str(),
                c.to_string().as_str()
            );
            Ok(error)
        },
        &handler.dual,
    ))
}

/// `match loggers with None -> open_contact_map_file parameters | Some l -> set_logger parameters l`
fn contact_map_parameters(loggers: Option<&Logger>, parameters: &Parameters) -> Parameters {
    match loggers {
        None => match open_contact_map_file(parameters) {
            Ok(p) => p,
            Err(e) => raise(e),
        },
        Some(l) => set_logger(parameters, l.clone()),
    }
}

/// `dot_of_contact_map ?loggers parameters error handler`
///
/// (the errors of the agent and dual iterations are dropped, as in OCaml:
/// the result is `error`)
pub fn dot_of_contact_map(
    loggers: Option<&Logger>,
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
) -> Errors {
    let parameters_dot = contact_map_parameters(loggers, parameters);
    let logger = get_logger(&parameters_dot).clone();
    for x in headers::head(&parameters_dot) {
        lfprintf!(&logger, "%s%s", headers::DOT_COMMENT, x.as_str());
        print_newline(&logger);
    }
    for x in headers::HEAD_CONTACT_MAP_IN_DOT {
        lfprintf!(&logger, "%s%s", headers::DOT_COMMENT, x);
        print_newline(&logger);
    }
    lfprintf!(&logger, "graph G{ \n");
    let _ = AgentDic::iter(
        &parameters_dot,
        error.clone(),
        &mut |parameters_dot, error, i, agent_name, _, _| {
            let logger = get_logger(parameters_dot).clone();
            lfprintf!(&logger, "subgraph cluster%s {\n", i.to_string().as_str());
            let (error, site_dic) = misc_sa::unsome(
                ok(NearlyInfImperatif::get(
                    parameters_dot,
                    error,
                    i,
                    &handler.sites,
                )),
                |error| {
                    warn(
                        parameters_dot,
                        error,
                        pos(233),
                        "",
                        Exn::Exit,
                        SiteDic::init(),
                    )
                },
            );
            let error = SiteDic::iter(
                parameters_dot,
                error,
                &mut |parameters_dot, error, j, site, _, _| {
                    let logger = get_logger(parameters_dot);
                    let cm = get_contact_map(parameters_dot);
                    let i_s = i.to_string();
                    let j_s = j.to_string();
                    match site {
                        SiteType::Counter(site_name) => {
                            if !cm.pure_contact {
                                lfprintf!(
                                    logger,
                                    "   %s.%s [style = filled label = \"%s\"  %s color = %s size = \"5\"]",
                                    i_s.as_str(),
                                    j_s.as_str(),
                                    site_name.as_str(),
                                    shape_in_dot(cm.counter_site_shape),
                                    dot_color_encoding(cm.counter_site_color)
                                );
                                print_newline(logger);
                            }
                        }
                        SiteType::Internal(site_name) => {
                            if !cm.pure_contact {
                                lfprintf!(
                                    logger,
                                    "   %s.%s [style = filled label = \"%s\" %s color = %s size = \"5\"]",
                                    i_s.as_str(),
                                    j_s.as_str(),
                                    site_name.as_str(),
                                    shape_in_dot(cm.internal_site_shape),
                                    dot_color_encoding(cm.internal_site_color)
                                );
                                print_newline(logger);
                            }
                        }
                        SiteType::Binding(site_name) => {
                            lfprintf!(
                                logger,
                                "   %s.%s [style = filled label = \"%s\" %s color = %s size = \"5\"]",
                                i_s.as_str(),
                                j_s.as_str(),
                                site_name.as_str(),
                                shape_in_dot(cm.binding_site_shape),
                                dot_color_encoding(cm.binding_site_color)
                            );
                            print_newline(logger);
                        }
                    }
                    error
                },
                &site_dic,
            );
            let (error, n_sites) = SiteDic::last_entry(parameters_dot, error, &site_dic);
            if n_sites < DUMMY_SITE_NAME {
                lfprintf!(
                    &logger,
                    "   %s.0 [shape = plaintext label = \"\"]",
                    i.to_string().as_str()
                );
                print_newline(&logger);
            }
            let color = get_agent_color(n_sites, parameters_dot);
            let shape = get_agent_shape(n_sites, parameters_dot);
            lfprintf!(
                &logger,
                "label =  \"%s\";  %s; color = %s",
                agent_name.as_str(),
                shape_in_dot(shape),
                dot_color_encoding(color)
            );
            print_newline(&logger);
            lfprintf!(&logger, "} ; ");
            print_newline(&logger);
            error
        },
        &handler.agents_dic,
    );
    let _ = ok(NearlyInfIntIntIntStorageImperatifImperatifImperatif::iter(
        &parameters_dot,
        error.clone(),
        &mut |parameters_dot, error, (i, (j, _k)), (i2, j2, _k2)| {
            if i < i2 || (i == i2 && j <= j2) {
                lfprintf!(
                    get_logger(parameters_dot),
                    "%s.%s -- %s.%s\n",
                    i.to_string().as_str(),
                    j.to_string().as_str(),
                    i2.to_string().as_str(),
                    j2.to_string().as_str()
                );
            }
            Ok(error)
        },
        &handler.dual,
    ));
    lfprintf!(&logger, "}");
    print_newline(&logger);
    match loggers {
        None => close_logger(&logger),
        Some(_) => flush_logger(&logger),
    }
    error
}

/// `print_list_of_lines parameters list`
pub fn print_list_of_lines(parameters: &Parameters, list: &[&str]) {
    let logger = get_logger(parameters);
    for line in list {
        lfprintf!(logger, "%s", *line);
        print_newline(logger);
    }
}

/// `gexf_of_contact_map ?loggers parameters error handler`
///
/// Upstream bug fixed (UB-90, batch b5): the edges from an agent to its
/// sites name the agent as the nodes do (upstream used the agent number,
/// `string_of_agent_name` of the dictionary key, so the edges pointed to
/// nodes that do not exist).
pub fn gexf_of_contact_map(
    loggers: Option<&Logger>,
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
) -> Errors {
    let parameters_gexf = contact_map_parameters(loggers, parameters);
    print_list_of_lines(
        &parameters_gexf,
        &[
            "<?xml version='1.0' encoding='utf-8'?>",
            "<gexf version=\"1.2\" xmlns=\"http://www.gexf.net/1.2draft\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:schemaLocation=\"http://www.w3.org/2001/XMLSchema-instance\">",
            "<graph defaultedgetype=\"undirected\" mode=\"static\" name=\"\">",
            "  <attributes class=\"node\" mode=\"static\">",
            "    <attribute id=\"0\" title=\"Type\" type=\"string\" />",
            "    <attribute id=\"1\" title=\"size\" type=\"integer\" />",
            "  </attributes>",
            "  <nodes> ",
        ],
    );
    let _ = AgentDic::iter(
        &parameters_gexf,
        error.clone(),
        &mut |parameters_gexf, error, i, agent_name, _, _| {
            let string_name = agent_name.as_str();
            print_list_of_lines(
                parameters_gexf,
                &[
                    &format!("     <node id=\"{string_name}\" label=\"{string_name}\">"),
                    "       <attvalues>",
                    "         <attvalue for=\"0\" value=\"Agent\" />",
                    "         <attvalue for=\"1\" value=\"10\" />",
                    "       </attvalues>",
                    "     </node>",
                ],
            );
            let (error, site_dic) = misc_sa::unsome(
                ok(NearlyInfImperatif::get(
                    parameters_gexf,
                    error,
                    i,
                    &handler.sites,
                )),
                |error| {
                    warn(
                        parameters_gexf,
                        error,
                        pos(438),
                        "",
                        Exn::Exit,
                        SiteDic::init(),
                    )
                },
            );
            SiteDic::iter(
                parameters_gexf,
                error,
                &mut |parameters_gexf, error, _j, site, _, _| match site {
                    SiteType::Counter(_) | SiteType::Internal(_) => error,
                    SiteType::Binding(site) => {
                        let site_name = format!("{string_name}:{site}");
                        print_list_of_lines(
                            parameters_gexf,
                            &[
                                &format!("     <node id=\"{site_name}\"  label=\"{site_name}\">"),
                                "       <attvalues>",
                                "         <attvalue for=\"0\" value=\"Domaine\" />",
                                "         <attvalue for=\"1\" value=\"1\" />",
                                "       </attvalues>",
                                "     </node>",
                            ],
                        );
                        error
                    }
                },
                &site_dic,
            )
        },
        &handler.agents_dic,
    );
    print_list_of_lines(&parameters_gexf, &["   </nodes>", "   <edges>"]);
    let (error, counter) = AgentDic::fold(
        &mut |agent_string, _, agent_name, (error, counter): (Errors, i64)| {
            // UB-90: the edges name the agent (the node ids), not its number
            let string_name = agent_string.to_string();
            let (error, site_dic) = misc_sa::unsome(
                ok(NearlyInfImperatif::get(
                    &parameters_gexf,
                    error,
                    agent_name,
                    &handler.sites,
                )),
                |error| {
                    warn(
                        &parameters_gexf,
                        error,
                        pos(478),
                        "",
                        Exn::Exit,
                        SiteDic::init(),
                    )
                },
            );
            SiteDic::fold(
                &mut |j, _, _, (error, counter): (Errors, i64)| match j {
                    SiteType::Counter(_) | SiteType::Internal(_) => (error, counter),
                    SiteType::Binding(site) => {
                        let site_name = format!("{string_name}:{site}");
                        print_list_of_lines(
                            &parameters_gexf,
                            &[&format!(
                                "     <edge id=\"{counter}\" source =\"{string_name}\" target=\"{site_name}\" weight=\"10\" />"
                            )],
                        );
                        (error, counter + 1)
                    }
                },
                &site_dic,
                (error, counter),
            )
        },
        &handler.agents_dic,
        (error, 0),
    );
    let _ = ok(NearlyInfIntIntIntStorageImperatifImperatifImperatif::fold(
        &parameters_gexf,
        error.clone(),
        &mut |parameters_gexf, error, (i, (j, _k)), (i2, j2, _k2), counter| {
            if i < i2 || (i == i2 && j <= j2) {
                let (error, agent_name) = handler::translate_agent_gen(
                    Some(pos(510)),
                    None,
                    "unknown agent type",
                    parameters_gexf,
                    error,
                    handler,
                    i,
                );
                let (error, site) = handler::translate_site(parameters_gexf, error, handler, i, j);
                let (error, site_name) = match site {
                    SiteType::Internal(_) | SiteType::Counter(_) => warn(
                        parameters_gexf,
                        error,
                        pos(518),
                        "",
                        Exn::Exit,
                        String::new(),
                    ),
                    SiteType::Binding(site_name) => (error, site_name),
                };
                let (error, agent_name2) = handler::translate_agent_gen(
                    Some(pos(524)),
                    None,
                    "unknown agent type",
                    parameters_gexf,
                    error,
                    handler,
                    i2,
                );
                let (error, site2) =
                    handler::translate_site(parameters_gexf, error, handler, i2, j2);
                let (error, site_name2) = match site2 {
                    SiteType::Internal(_) | SiteType::Counter(_) => warn(
                        parameters_gexf,
                        error,
                        pos(532),
                        "",
                        Exn::Exit,
                        String::new(),
                    ),
                    SiteType::Binding(site_name) => (error, site_name),
                };
                print_list_of_lines(
                    parameters_gexf,
                    &[&format!(
                        "     <edge id=\"{counter}\" source =\"{agent_name}:{site_name}\" target=\"{agent_name2}:{site_name2}\" weight=\"1\" />"
                    )],
                );
                Ok((error, counter + 1))
            } else {
                Ok((error, counter))
            }
        },
        &handler.dual,
        counter,
    ));
    print_list_of_lines(&parameters_gexf, &["    </edges>", "  </graph>", "</gexf>"]);
    let logger = get_logger(&parameters_gexf);
    match loggers {
        None => close_logger(logger),
        Some(_) => flush_logger(logger),
    }
    error
}
