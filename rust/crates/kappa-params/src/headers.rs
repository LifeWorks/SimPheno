//! Port of core/parameters/headers.ml (`Headers`): the comment headers of
//! the KaSa output files.

use crate::remanent_parameters::{get_command_line, get_launched_when_and_where, get_short_version};
use crate::remanent_parameters_sig::Parameters;

/// `dot_comment`
pub const DOT_COMMENT: &str = "#";

/// `head parameters`
pub fn head(parameters: &Parameters) -> Vec<String> {
    let cmd = match get_command_line(parameters) {
        [_t, q @ ..] => {
            let mut l = vec!["KaSa".to_string()];
            l.extend(q.iter().cloned());
            l.join(" ")
        }
        [] => String::new(),
    };
    vec![
        format!("This file has been computed by KaSa: a Static Analyzer for Kappa ({})", get_short_version(parameters)),
        "Download sources/binaries at https://github.com/Kappa-Dev/KaSim".to_string(),
        String::new(),
        get_launched_when_and_where(parameters),
        format!("Command line is: {cmd}"),
        String::new(),
    ]
}

/// `dot_to_pdf`
pub const DOT_TO_PDF: &str = "Please use graphviz (http://www.graphviz.org) or OmniGraffle to export it to a PDF";

/// `head_influence_map_in_dot`
pub const HEAD_INFLUENCE_MAP_IN_DOT: [&str; 3] =
    ["This file contains the description of the influence map in dot.", DOT_TO_PDF, ""];

/// `head_contact_map_in_dot`
pub const HEAD_CONTACT_MAP_IN_DOT: [&str; 3] =
    ["This file contains the description of the contact map in dot.", DOT_TO_PDF, ""];
