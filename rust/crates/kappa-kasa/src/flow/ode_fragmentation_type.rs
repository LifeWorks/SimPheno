//! Port of core/KaSa_rep/flow/ode_fragmentation_type.ml: the result of the
//! flow of information analysis in the ODE semantics.
//!
//! The site lists (OCaml `c_site_name list`, extended by prepending) are
//! persistent cons lists, as the stores share their tails across rules.

use crate::frontend::ckappa_sig::{CAgentName, CSiteName, QuickNearlyInf, SiteSet};
use kappa_ds::map::Map;
use kappa_params::plist::PList;

/// `Agent_type_quick_nearly_Inf_Int_storage_Imperatif.t`
pub type AgentTypeStorage<A> = QuickNearlyInf<A>;

/// `Internal_flow_map.Map.t`
pub type InternalFlowMap<V> = Map<CAgentName, V>;
/// `External_flow_map.Map.t`
pub type ExternalFlowMap<V> = Map<(CAgentName, CAgentName), V>;

/// `c_site_name list * Site_map_and_set.Set.t`
pub type InternalFlow = (PList<CSiteName>, SiteSet);
/// the anchor sites, the bound sites of the first agent and of the second
pub type ExternalFlow = (SiteSet, SiteSet, SiteSet);

/// `ode_frag`
#[derive(Clone)]
pub struct OdeFrag {
    pub store_sites_modified_set: AgentTypeStorage<SiteSet>,
    pub store_sites_bond_pair_set: (AgentTypeStorage<SiteSet>, AgentTypeStorage<SiteSet>),
    pub store_sites_bond_pair_set_external: (AgentTypeStorage<SiteSet>, AgentTypeStorage<SiteSet>),
    pub store_sites_lhs: AgentTypeStorage<PList<CSiteName>>,
    pub store_sites_anchor_set: (AgentTypeStorage<SiteSet>, AgentTypeStorage<SiteSet>),
    pub store_internal_flow: (InternalFlowMap<InternalFlow>, InternalFlowMap<InternalFlow>),
    pub store_external_flow: ExternalFlowMap<ExternalFlow>,
}
