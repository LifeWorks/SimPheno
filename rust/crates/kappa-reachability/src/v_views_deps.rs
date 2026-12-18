//! Fork V's view of what `views_domain` needs from fork M
//! (`Covering_classes_type`, `Covering_classes_main`, `Bdu_static_views`,
//! `Bdu_dynamic_views`) and fork T (`Agent_trace`), under the OCaml names.

pub mod covering_classes_type {
    pub use crate::covering_classes_type::*;
    /// the elements of `store_remanent_triple`
    pub type RemanentTriple = Vec<crate::bdu_static_views::Triple>;
}

pub mod covering_classes_main {
    pub use crate::covering_classes_main::scan_predicate_covering_classes;
}

pub mod bdu_static_views {
    pub use crate::bdu_static_views::{
        get_pair_cv_map_with_missing_association_creation, get_pair_cv_map_with_restriction_views, init_bdu_analysis_static,
        init_bdu_analysis_static_pattern, scan_rule_set, scan_rule_set_pattern, BduAnalysisStatic, BduAnalysisStaticPattern,
    };
}

pub mod bdu_dynamic_views {
    pub use crate::bdu_dynamic_views::{init_bdu_analysis_dynamic, scan_rule_set_dynamic, BduAnalysisDynamic};
}

pub mod agent_trace {
    pub use crate::agent_trace::{agent_trace, Bridges, Output};
}
