//! Port of core/KaSa_rep/frontend/quark_type.ml (`Quark_type`): the types
//! of the quarks (which rule / variable tests or modifies which agent,
//! site, state or counter) and of the influence maps.
//!
//! The storages are the imperative `Int_storage` ports (shared, mutated in
//! place as in OCaml: see kappa_toolset::int_storage); `Labels` is
//! [`super::influence_labels`] (`Extensive (Int_labels)`).

use super::cckappa_sig::KaSimSiteSet;
use super::ckappa_sig::{
    AgentTypeQuickNearlyInfIntStorageImperatif, CAgentName, CRuleId, CSiteName, CState, SiteType,
    SiteTypeNearlyInfIntStorageImperatif, SiteTypeQuickNearlyInfIntStorageImperatif,
    StateIndexQuickNearlyInfIntStorageImperatif,
};
use super::influence_labels::{Label, LabelSet, LabelSetCouple};
use kappa_toolset::int_storage::{Extend, QuickNearlyInfImperatif, Storage};

pub use super::influence_labels as labels;

/// `local_trace`
pub const LOCAL_TRACE: bool = false;

/// `agent_quark`
pub type AgentQuark = CAgentName;
/// `site_quark`
pub type SiteQuark = (CAgentName, CSiteName, CState);

/// `BoundSite` element: `c_rule_id * Labels.label * c_agent_name *
/// c_site_name` (`compare = compare`: lexicographic)
pub type BoundSiteElt = (CRuleId, Label, CAgentName, CSiteName);
/// `BoundSite.Set.t`
pub type BoundSiteSet = kappa_ds::set::Set<BoundSiteElt>;

/// `SiteMap` (agent type x (site x state))
pub type SiteMapStorage = Extend<
    AgentTypeQuickNearlyInfIntStorageImperatif,
    Extend<SiteTypeQuickNearlyInfIntStorageImperatif, StateIndexQuickNearlyInfIntStorageImperatif>,
>;
/// `CounterMap` (agent type x site)
pub type CounterMapStorage =
    Extend<AgentTypeQuickNearlyInfIntStorageImperatif, SiteTypeQuickNearlyInfIntStorageImperatif>;
/// `DeadSiteMap` (agent type x site; the site part not "quick")
pub type DeadSiteMapStorage =
    Extend<AgentTypeQuickNearlyInfIntStorageImperatif, SiteTypeNearlyInfIntStorageImperatif>;

/// `Rule_quick_nearly_Inf_Int_storage_Imperatif`
pub type RuleStorage = QuickNearlyInfImperatif;
/// `Labels.label_set Rule_quick_nearly_Inf_Int_storage_Imperatif.t`
pub type RuleLabels = <RuleStorage as Storage>::T<LabelSet>;

/// `'a Agent_type_quick_nearly_Inf_Int_storage_Imperatif.t`
pub type AgentStorage<A> = <AgentTypeQuickNearlyInfIntStorageImperatif as Storage>::T<A>;
/// `'a SiteMap.t`
pub type SiteMap<A> = <SiteMapStorage as Storage>::T<A>;
/// `'a CounterMap.t`
pub type CounterMap<A> = <CounterMapStorage as Storage>::T<A>;
/// `'a DeadSiteMap.t`
pub type DeadSiteMap<A> = <DeadSiteMapStorage as Storage>::T<A>;

/// `Cckappa_sig.KaSim_Site_map_and_set.Map.t` (keys: sites named by
/// strings)
pub type KaSimSiteMap<V> = kappa_ds::map::Map<SiteType<String, String, String>, V>;
/// `Cckappa_sig.KaSim_Site_map_and_set.Set.t`
pub type KaSimSiteSetT = KaSimSiteSet;

/// `StringMap` (`Mods.StringMap`)
pub type StringMap<V> = kappa_ds::map::Map<String, V>;

/// `agents_quarks`
pub type AgentsQuarks = AgentStorage<RuleLabels>;
/// `sites_quarks`
pub type SitesQuarks = SiteMap<RuleLabels>;
/// `counters_quarks`
pub type CountersQuarks = CounterMap<RuleLabels>;
/// the type of `dead_sites*`
pub type DeadSitesQuarks = AgentStorage<KaSimSiteMap<RuleLabels>>;
/// the type of `dead_states*`
pub type DeadStatesQuarks = DeadSiteMap<RuleLabels>;
/// the type of `dead_agent*`
pub type DeadAgentQuarks = StringMap<RuleLabels>;

/// `quarks`
#[derive(Clone)]
pub struct Quarks {
    pub dead_agent: DeadAgentQuarks,
    pub dead_sites: DeadSitesQuarks,
    pub dead_states: DeadStatesQuarks,
    pub dead_agent_plus: DeadAgentQuarks,
    pub dead_sites_plus: DeadSitesQuarks,
    pub dead_states_plus: DeadStatesQuarks,
    pub dead_agent_minus: DeadAgentQuarks,
    pub dead_sites_minus: DeadSitesQuarks,
    pub dead_states_minus: DeadStatesQuarks,
    pub agent_modif_plus: AgentsQuarks,
    pub agent_modif_minus: AgentsQuarks,
    pub agent_test: AgentsQuarks,
    pub agent_var_minus: AgentsQuarks,
    pub site_test_bound: SitesQuarks,
    pub site_modif_bound_minus: SitesQuarks,
    pub site_modif_bound_plus: SitesQuarks,
    pub site_modif_minus: SitesQuarks,
    pub site_test: SitesQuarks,
    pub site_var_minus: SitesQuarks,
    pub site_bound_var_minus: SitesQuarks,
    pub site_bound_var_plus: SitesQuarks,
    pub site_modif_plus: SitesQuarks,
    pub agent_var_plus: AgentsQuarks,
    pub site_var_plus: SitesQuarks,
    pub counter_test_geq: CountersQuarks,
    pub counter_test_leq: CountersQuarks,
    pub counter_delta_plus: CountersQuarks,
    pub counter_delta_minus: CountersQuarks,
}

/// `influence_map`: `Labels.label_set_couple PairRule_setmap.Map.t`
/// (keys: pairs of (flattened) rule ids, rules first then variables)
pub type InfluenceMap = kappa_ds::map::Map<(CRuleId, CRuleId), LabelSetCouple>;

/// `influence_maps`
#[derive(Clone)]
pub struct InfluenceMaps {
    pub wake_up_map: InfluenceMap,
    pub influence_map: InfluenceMap,
}
