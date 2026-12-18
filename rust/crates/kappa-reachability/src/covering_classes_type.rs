//! Port of core/KaSa_rep/reachability_analysis/covering_classes_type.ml:
//! the covering classes (sets of sites of an agent that some rule tests
//! together) and their dictionaries.

use kappa_kasa::frontend::ckappa_sig::{
    AgentSiteOrGuardMap, CAgentId, CAgentName, CMvbduVar, CRuleId, CSiteName, CSiteOrGuardP,
    QuickNearlyInf, SiteMap, SiteOrGuardSet,
};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::dictionary::Dictionary;
use kappa_toolset::int_storage::{NearlyInfImperatif, Storage};
use kappa_toolset::map_wrapper::map as wmap;

pub const LOCAL_TRACE: bool = false;

/// `covering_classes`
#[derive(Clone, Debug)]
pub struct CoveringClasses {
    pub store_modified_map: QuickNearlyInf<SiteMap<CSiteName>>,
    pub store_covering_classes: QuickNearlyInf<Vec<Vec<CSiteName>>>,
}

/// `cv_id`
pub type CvId = i64;

/// `Cv_id_nearly_Inf_Int_storage_Imperatif`
pub type CvIdNearlyInfIntStorageImperatif = NearlyInfImperatif;
/// `'a Cv_id_nearly_Inf_Int_storage_Imperatif.t`
pub type CvIdStorage<A> = <NearlyInfImperatif as Storage>::T<A>;

pub const DUMMY_CV_ID: CvId = 0;
pub fn int_of_cv_id(a: CvId) -> i64 {
    a
}
pub fn cv_id_of_int(a: i64) -> CvId {
    a
}

/// `CV_map_and_set.Set.t`
pub type CvSet = kappa_ds::set::Set<CvId>;
/// `CV_map_and_set.Map.t`
pub type CvMap<V> = kappa_ds::map::Map<CvId, V>;

/// `Dictionary_of_List_sites_or_guard` (`Dictionary_of_Ord`: OCaml list
/// order is the `Vec` order)
pub type DictionaryOfListSitesOrGuard<A, B> = Dictionary<Vec<CSiteOrGuardP>, A, B>;

/// `pair_dic`
pub type PairDic = DictionaryOfListSitesOrGuard<(), ()>;

/// `remanent`
#[derive(Clone, Debug)]
pub struct Remanent {
    /// `CV_map_and_set.Set.t Site_type_nearly_Inf_Int_storage_Imperatif.t`
    pub store_pointer_backward: <NearlyInfImperatif as Storage>::T<CvSet>,
    pub store_dic: PairDic,
}

/// `AgentCV_map_and_set`
pub type AgentCvMap<V> = kappa_ds::map::Map<(CAgentName, CvId), V>;
pub type AgentCvSet = kappa_ds::set::Set<(CAgentName, CvId)>;
/// `AgentIDCV_map_and_set`
pub type AgentIdCvMap<V> = kappa_ds::map::Map<(CAgentId, CvId), V>;
pub type AgentIdCvSet = kappa_ds::set::Set<(CAgentId, CvId)>;
/// `AgentsRuleCV_map_and_set`
pub type AgentsRuleCvMap<V> = kappa_ds::map::Map<(CAgentId, CAgentName, CRuleId, CvId), V>;
pub type AgentsRuleCvSet = kappa_ds::set::Set<(CAgentId, CAgentName, CRuleId, CvId)>;

/// `AgentCV_setmap`
pub type AgentCvSetmapMap<V> = AgentCvMap<V>;
/// `AgentsCV_setmap`
pub type AgentsCvMap<V> = kappa_ds::map::Map<(CAgentId, CAgentName, CvId), V>;
pub type AgentsCvSet = kappa_ds::set::Set<(CAgentId, CAgentName, CvId)>;
/// `AgentSiteCV_setmap`
pub type AgentSiteCvMap<V> = kappa_ds::map::Map<(CAgentName, CMvbduVar, CvId), V>;
pub type AgentSiteCvSet = kappa_ds::set::Set<(CAgentName, CMvbduVar, CvId)>;
/// `AgentRuleCV_setmap`
pub type AgentRuleCvMap<V> = kappa_ds::map::Map<(CAgentName, CRuleId, CvId), V>;
pub type AgentRuleCvSet = kappa_ds::set::Set<(CAgentName, CRuleId, CvId)>;
/// `AgentsRuleCV_setmap`
pub type AgentsRuleCvSetmapMap<V> = AgentsRuleCvMap<V>;
/// `AgentSiteRuleCV_setmap`
pub type AgentSiteRuleCvMap<V> = kappa_ds::map::Map<(CAgentName, CMvbduVar, CRuleId, CvId), V>;
pub type AgentSiteRuleCvSet = kappa_ds::set::Set<(CAgentName, CMvbduVar, CRuleId, CvId)>;

/// the `site_correspondence` of one agent: per covering class, sites to
/// mvbdu variables and back
pub type SiteCorrespondence = CvIdStorage<(
    <NearlyInfImperatif as Storage>::T<CMvbduVar>,
    <NearlyInfImperatif as Storage>::T<CSiteName>,
)>;

/// `predicate_covering_classes`
#[derive(Clone, Debug)]
pub struct PredicateCoveringClasses {
    pub store_covering_classes_predicate: QuickNearlyInf<Remanent>,
    pub store_list_of_site_type_in_covering_classes: AgentCvMap<Vec<CSiteOrGuardP>>,
    pub store_covering_classes_id: AgentSiteOrGuardMap<Vec<CvId>>,
    pub store_remanent_triple: QuickNearlyInf<Vec<(CvId, Vec<CSiteOrGuardP>, SiteOrGuardSet)>>,
    pub site_correspondence: QuickNearlyInf<SiteCorrespondence>,
}

/// `Common_map.get_pair_agent_cv parameters error (agent_type, cv_id)
/// store_result` (needs this module's types, hence here)
pub fn get_pair_agent_cv(
    parameters: &Parameters,
    error: Errors,
    key: (CAgentName, CvId),
    store_result: &AgentCvMap<Vec<CSiteOrGuardP>>,
) -> (Errors, Vec<CSiteOrGuardP>) {
    match wmap::find_option_without_logs(parameters, error, &key, store_result) {
        (error, None) => (error, Vec::new()),
        (error, Some(l)) => (error, l),
    }
}
