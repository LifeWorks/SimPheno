//! Port of boolean_mvbdu.ml: the memoisation tables, the dictionaries
//! (hash consing) and the boolean operations on mvbdus.
//!
//! Faithfulness points:
//! * the dictionaries are persistent (a handler kept aside keeps its own
//!   numbering) while the memo tables are imperative `Int_storage` arrays
//!   shared by every copy of a handler (kappa-toolset reproduces the
//!   aliasing, including `expand_and_copy` making a new array), exactly as
//!   in OCaml;
//! * the generic algorithms of mvbdu_algebra.ml are instantiated with the
//!   memoised functions of this module through [`UnaryMemo`] /
//!   [`BinaryMemo`] (the records of closures of OCaml), in the same order
//!   of memo lookups, allocations and stores.

use crate::list_sig::{List, ListCell, ListNode, ListSkeleton};
use crate::mvbdu_algebra as alg;
use crate::mvbdu_core;
use crate::mvbdu_sig::{Cell, HashKey, Mvbdu, MvbduNode, Skeleton, compare_cell_int};
use kappa_ds::logical_formulae::Formula;
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::dictionary::Dictionary;
use kappa_toolset::int_storage::{
    NearlyInfImperatif, NearlyInfIntIntIntStorageImperatifImperatifImperatif,
    NearlyInfIntIntStorageImperatifImperatif, Storage,
};
use std::cmp::Ordering;
use std::fmt::Debug;
use std::cell::Cell as StdCell;
use std::rc::Rc;

pub(crate) const FILE: &str = "core/KaSa_rep/abstract_domains/mvbdu/boolean_mvbdu.ml";

/// An OCaml exception escaping (the `R<T>` of kappa-toolset)
pub(crate) fn ok<T>(r: Result<T, Exn>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => kappa_params::exception::raise(e),
    }
}

pub type Hash1 = NearlyInfImperatif;
pub type Hash2 = NearlyInfIntIntStorageImperatifImperatif;
pub type Hash3 = NearlyInfIntIntIntStorageImperatifImperatifImperatif;
pub type T1<A> = <Hash1 as Storage>::T<A>;
pub type T2<A> = <Hash2 as Storage>::T<A>;
pub type T3<A> = <Hash3 as Storage>::T<A>;

/// `int List_sig.list`, `(int option * int option) List_sig.list`,
/// `unit List_sig.list`
pub type AssociationList = List<i64>;
pub type RangeList = List<(Option<i64>, Option<i64>)>;
pub type VariablesList = List<()>;

/// `memo_tables`
#[derive(Clone)]
pub struct MemoTables {
    pub boolean_mvbdu_identity: T1<Mvbdu>,
    pub boolean_mvbdu_not: T1<Mvbdu>,
    pub boolean_mvbdu_and: T2<Mvbdu>,
    pub boolean_mvbdu_or: T2<Mvbdu>,
    pub boolean_mvbdu_xor: T2<Mvbdu>,
    pub boolean_mvbdu_nand: T2<Mvbdu>,
    pub boolean_mvbdu_equiv: T2<Mvbdu>,
    pub boolean_mvbdu_is_implied: T2<Mvbdu>,
    pub boolean_mvbdu_imply: T2<Mvbdu>,
    pub boolean_mvbdu_nis_implied: T2<Mvbdu>,
    pub boolean_mvbdu_nimply: T2<Mvbdu>,
    pub boolean_mvbdu_nor: T2<Mvbdu>,
    pub boolean_mvbdu_fst: T2<Mvbdu>,
    pub boolean_mvbdu_nfst: T2<Mvbdu>,
    pub boolean_mvbdu_snd: T2<Mvbdu>,
    pub boolean_mvbdu_nsnd: T2<Mvbdu>,
    pub boolean_mvbdu_clean_head: T1<Mvbdu>,
    pub boolean_mvbdu_height: T1<i64>,
    pub boolean_mvbdu_width: T1<i64>,
    pub boolean_mvbdu_keep_head_only: T1<Mvbdu>,
    pub boolean_mvbdu_keep_head_only_with_threshold: T2<Mvbdu>,
    pub boolean_mvbdu_redefine: T2<Mvbdu>,
    pub boolean_mvbdu_redefine_range: T2<Mvbdu>,
    pub boolean_mvbdu_monotonicaly_rename: T2<Mvbdu>,
    pub boolean_mvbdu_project_keep_only: T2<Mvbdu>,
    pub boolean_mvbdu_project_keep_only_with_threshold: T3<Mvbdu>,
    pub boolean_mvbdu_project_abstract_away: T2<Mvbdu>,
    pub boolean_mvbdu_length_variables_list: T1<i64>,
    pub boolean_mvbdu_merge_variables_lists: T2<VariablesList>,
    pub boolean_mvbdu_overwrite_association_list: T2<AssociationList>,
    pub boolean_mvbdu_extensional_description_of_variables_list: T1<Rc<Vec<i64>>>,
    pub boolean_mvbdu_extensional_description_of_association_list: T1<Rc<Vec<(i64, i64)>>>,
    pub boolean_mvbdu_extensional_description_of_range_list:
        T1<Rc<Vec<(i64, (Option<i64>, Option<i64>))>>>,
    pub boolean_mvbdu_variables_of_mvbdu: T1<VariablesList>,
    pub boolean_mvbdu_variables_of_mvbdu_with_threshold: T2<VariablesList>,
    pub boolean_mvbdu_extensional_description_of_mvbdu: T1<Rc<Vec<Vec<(i64, i64)>>>>,
    pub boolean_mvbdu_extensional_description_of_mvbdu_with_threshold:
        T2<Rc<Vec<(Vec<(i64, i64)>, Mvbdu)>>>,
    pub boolean_mvbdu_printed_guard: T1<(String, bool)>,
    pub boolean_mvbdu_to_formula: T1<Rc<Formula<i64>>>,
    /// UB-116: the high-water mark of the dictionary sizes ([`sizes`]) of
    /// the handlers that use these tables, shared by every copy (as the
    /// tables are)
    mark: Rc<StdCell<[i64; 4]>>,
}

pub type MvbduDic = Dictionary<Skeleton, Cell, Mvbdu>;
pub type ListDic<A> = Dictionary<ListSkeleton<A>, ListCell<A>, List<A>>;

/// `handler` (`Memo_sig.handler` of this module)
#[derive(Clone)]
pub struct Handler {
    /// private: read through [`Handler::memo`] (UB-116 resume check)
    data: MemoTables,
    pub mvbdu_dictionary: MvbduDic,
    pub association_list_dictionary: ListDic<i64>,
    pub variables_list_dictionary: ListDic<()>,
    pub range_list_dictionary: ListDic<(Option<i64>, Option<i64>)>,
}

impl std::fmt::Debug for Handler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<mvbdu handler>")
    }
}

/// The association types of the hash-consed lists, each with its
/// dictionary in the handler
pub trait ListAsso: Clone + Ord + Debug + 'static {
    fn dic(h: &Handler) -> &ListDic<Self>;
    fn set_dic(h: &mut Handler, d: ListDic<Self>);
}

impl ListAsso for i64 {
    fn dic(h: &Handler) -> &ListDic<Self> {
        &h.association_list_dictionary
    }
    fn set_dic(h: &mut Handler, d: ListDic<Self>) {
        h.association_list_dictionary = d
    }
}
impl ListAsso for (Option<i64>, Option<i64>) {
    fn dic(h: &Handler) -> &ListDic<Self> {
        &h.range_list_dictionary
    }
    fn set_dic(h: &mut Handler, d: ListDic<Self>) {
        h.range_list_dictionary = d
    }
}
impl ListAsso for () {
    fn dic(h: &Handler) -> &ListDic<Self> {
        &h.variables_list_dictionary
    }
    fn set_dic(h: &mut Handler, d: ListDic<Self>) {
        h.variables_list_dictionary = d
    }
}

fn c1<A: Clone>(parameters: &Parameters, error: Errors) -> (Errors, T1<A>) {
    ok(Hash1::create(parameters, error, 0))
}
fn c2<A: Clone>(parameters: &Parameters, error: Errors) -> (Errors, T2<A>) {
    ok(Hash2::create(parameters, error, (0, 0)))
}

/// `init_data`
pub fn init_data(parameters: &Parameters, error: Errors) -> (Errors, MemoTables) {
    let p = parameters;
    let (error, id) = c1(p, error);
    let (error, not) = c1(p, error);
    let (error, clean_head) = c1(p, error);
    let (error, keep_head_only) = c1(p, error);
    let (error, keep_head_only_with_threshold) = c2(p, error);
    let (error, width) = c1(p, error);
    let (error, height) = c1(p, error);
    let (error, and) = c2(p, error);
    let (error, or) = c2(p, error);
    let (error, xor) = c2(p, error);
    let (error, nand) = c2(p, error);
    let (error, eq) = c2(p, error);
    let (error, nor) = c2(p, error);
    let (error, fst) = c2(p, error);
    let (error, snd) = c2(p, error);
    let (error, nfst) = c2(p, error);
    let (error, nsnd) = c2(p, error);
    let (error, imply) = c2(p, error);
    let (error, is_implied) = c2(p, error);
    let (error, nimply) = c2(p, error);
    let (error, nis_implied) = c2(p, error);
    let (error, redefine) = c2(p, error);
    let (error, redefine_range) = c2(p, error);
    let (error, project_keep_only) = c2(p, error);
    let (error, project_keep_only_with_threshold) = ok(Hash3::create(p, error, (0, (0, 0))));
    let (error, project_abstract_away) = c2(p, error);
    let (error, merge) = c2(p, error);
    let (error, length) = c1(p, error);
    let (error, overwrite) = c2(p, error);
    let (error, ext_range) = c1(p, error);
    let (error, ext_variables) = c1(p, error);
    let (error, ext_association) = c1(p, error);
    let (error, variables_of) = c1(p, error);
    let (error, variables_of_with_threshold) = c2(p, error);
    let (error, ext_mvbdu) = c1(p, error);
    let (error, ext_mvbdu_with_threshold) = c2(p, error);
    let (error, rename) = c2(p, error);
    let (error, printed_guard) = c1(p, error);
    let (error, to_formula) = c1(p, error);
    (
        error,
        MemoTables {
            boolean_mvbdu_identity: id,
            boolean_mvbdu_not: not,
            boolean_mvbdu_and: and,
            boolean_mvbdu_or: or,
            boolean_mvbdu_xor: xor,
            boolean_mvbdu_nand: nand,
            boolean_mvbdu_equiv: eq,
            boolean_mvbdu_is_implied: is_implied,
            boolean_mvbdu_imply: imply,
            boolean_mvbdu_nis_implied: nis_implied,
            boolean_mvbdu_nimply: nimply,
            boolean_mvbdu_nor: nor,
            boolean_mvbdu_fst: fst,
            boolean_mvbdu_nfst: nfst,
            boolean_mvbdu_snd: snd,
            boolean_mvbdu_nsnd: nsnd,
            boolean_mvbdu_clean_head: clean_head,
            boolean_mvbdu_height: height,
            boolean_mvbdu_width: width,
            boolean_mvbdu_keep_head_only: keep_head_only,
            boolean_mvbdu_keep_head_only_with_threshold: keep_head_only_with_threshold,
            boolean_mvbdu_redefine: redefine,
            boolean_mvbdu_redefine_range: redefine_range,
            boolean_mvbdu_monotonicaly_rename: rename,
            boolean_mvbdu_project_keep_only: project_keep_only,
            boolean_mvbdu_project_keep_only_with_threshold: project_keep_only_with_threshold,
            boolean_mvbdu_project_abstract_away: project_abstract_away,
            boolean_mvbdu_length_variables_list: length,
            boolean_mvbdu_merge_variables_lists: merge,
            boolean_mvbdu_overwrite_association_list: overwrite,
            boolean_mvbdu_extensional_description_of_variables_list: ext_variables,
            boolean_mvbdu_extensional_description_of_association_list: ext_association,
            boolean_mvbdu_extensional_description_of_range_list: ext_range,
            boolean_mvbdu_variables_of_mvbdu: variables_of,
            boolean_mvbdu_variables_of_mvbdu_with_threshold: variables_of_with_threshold,
            boolean_mvbdu_extensional_description_of_mvbdu: ext_mvbdu,
            boolean_mvbdu_extensional_description_of_mvbdu_with_threshold: ext_mvbdu_with_threshold,
            boolean_mvbdu_printed_guard: printed_guard,
            boolean_mvbdu_to_formula: to_formula,
            mark: Rc::new(StdCell::new([-1; 4])),
        },
    )
}

// ---------------------------------------------------------------------
// UB-116: memo tables against resumed handlers

/// `sizes h`: the last entries of the four dictionaries (mvbdu,
/// association, variables, range lists); they only grow along one line
/// of handlers
pub fn sizes(handler: &Handler) -> [i64; 4] {
    [
        handler.mvbdu_dictionary.last_entry_value(),
        handler.association_list_dictionary.last_entry_value(),
        handler.variables_list_dictionary.last_entry_value(),
        handler.range_list_dictionary.last_entry_value(),
    ]
}

thread_local! {
    static STALE_RESUMES: StdCell<u64> = const { StdCell::new(0) };
}

/// the number of resumed handlers detected on this thread (each got fresh
/// memo tables; probe P13a, tests)
pub fn stale_resume_count() -> u64 {
    STALE_RESUMES.with(|c| c.get())
}

/// `KAPPA_MVBDU_STALE_TRACE=1`: print each detected resume, with the
/// reachability / KaSa frames of the call stack, to stderr; any other
/// non-empty value is a file the lines are appended to (with the process
/// id and working directory; probe P13a)
fn stale_trace() -> Option<&'static str> {
    static T: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    T.get_or_init(|| std::env::var("KAPPA_MVBDU_STALE_TRACE").ok().filter(|v| !v.is_empty()))
        .as_deref()
}

#[track_caller]
fn report_stale(s: [i64; 4], m: [i64; 4]) {
    STALE_RESUMES.with(|c| c.set(c.get() + 1));
    if let Some(dest) = stale_trace() {
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let mut frames: Vec<&str> = Vec::new();
        for l in bt.lines() {
            if let Some((_, f)) = l.trim().split_once(": ") {
                if (f.starts_with("kappa_reachability::") || f.starts_with("kasa::"))
                    && frames.last() != Some(&f)
                {
                    frames.push(f);
                }
            }
        }
        frames.truncate(6);
        let line = format!(
            "KAPPA_MVBDU_STALE at {} sizes {:?} mark {:?} via {}",
            std::panic::Location::caller(),
            s,
            m,
            frames.join(" < ")
        );
        if dest == "1" {
            eprintln!("{line}");
        } else {
            use std::io::Write;
            let cwd = std::env::current_dir().map(|d| d.display().to_string()).unwrap_or_default();
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dest) {
                let args: Vec<String> = std::env::args().skip(1).collect();
                let _ = f.write_all(format!("{} {} {} | {}\n", std::process::id(), cwd, line, args.join(" ")).as_bytes());
            }
        }
    }
}

impl Handler {
    /// `refresh h` (UB-116): a handler whose dictionaries are below the
    /// mark is a copy resumed after another copy allocated
    #[track_caller]
    pub(crate) fn refresh(&mut self, parameters: &Parameters) {
        let s = sizes(self);
        let m = self.data.mark.get();
        if s.iter().zip(m.iter()).any(|(a, b)| a < b) {
            report_stale(s, m);
            // its own fresh tables: the shared ones may map its ids to
            // mvbdus of the other copy's dictionaries (`init_data` of
            // empty tables adds no error)
            let (_, data) = init_data(parameters, kappa_params::exception_without_parameter::empty_exceptions_caught_and_uncaught());
            data.mark.set(s);
            self.data = data;
        } else {
            self.data.mark.set(s);
        }
    }

    /// the memo tables, for a lookup (after the resume check)
    #[track_caller]
    pub(crate) fn memo(&mut self, parameters: &Parameters) -> &MemoTables {
        self.refresh(parameters);
        &self.data
    }

    /// the memo tables, for a store (the lookup before it checked)
    pub(crate) fn memo_mut(&mut self) -> &mut MemoTables {
        &mut self.data
    }

    /// the memo tables, read only (printing)
    pub fn memo_tables(&self) -> &MemoTables {
        &self.data
    }

    /// set the mark after an allocation
    fn mark_sizes(&mut self) {
        let s = sizes(self);
        self.data.mark.set(s);
    }
}

/// `init_remanent`
pub fn init_remanent(parameters: &Parameters, error: Errors) -> (Errors, Handler) {
    let (error, data) = init_data(parameters, error);
    (
        error,
        Handler {
            data,
            range_list_dictionary: Dictionary::init(),
            mvbdu_dictionary: Dictionary::init(),
            association_list_dictionary: Dictionary::init(),
            variables_list_dictionary: Dictionary::init(),
        },
    )
}

/// `mvbdu_allocate parameters error compare skeleton cell build handler`
/// (`compare` is OCaml's on cells, `build` makes the `{id; value = cell}`
/// node); the handler gets the new dictionary
pub fn mvbdu_allocate(
    parameters: &Parameters,
    error: Errors,
    skeleton: Skeleton,
    cell: Cell,
    handler: &mut Handler,
) -> (Errors, Option<mvbdu_core::Allocated>) {
    handler.refresh(parameters);
    let cell2 = cell.clone();
    let (error, output) = Dictionary::allocate(
        parameters,
        error,
        &mut |a: &Cell, b: &Cell| compare_cell_int(a, b),
        skeleton,
        cell,
        &mut |key| {
            Rc::new(MvbduNode {
                id: key,
                value: cell2.clone(),
            })
        },
        &handler.mvbdu_dictionary,
    );
    match output {
        None => (error, None),
        Some((i, a, b, new_dic)) => {
            handler.mvbdu_dictionary = new_dic;
            handler.mark_sizes();
            (error, Some((i, a, b)))
        }
    }
}

fn compare_list_cell_int<A: Ord>(a: &ListCell<A>, b: &ListCell<A>) -> i64 {
    match crate::list_sig::compare_list_cell(a, b) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

/// `association_list_allocate` / `range_list_allocate` /
/// `variables_list_allocate` (`gen_list_allocate`)
pub fn list_allocate<A: ListAsso>(
    parameters: &Parameters,
    error: Errors,
    skeleton: ListSkeleton<A>,
    cell: ListCell<A>,
    handler: &mut Handler,
) -> (Errors, Option<(HashKey, ListCell<A>, List<A>)>) {
    handler.refresh(parameters);
    let cell2 = cell.clone();
    let (error, output) = Dictionary::allocate(
        parameters,
        error,
        &mut |a: &ListCell<A>, b: &ListCell<A>| compare_list_cell_int(a, b),
        skeleton,
        cell,
        &mut |key| {
            Rc::new(ListNode {
                id: key,
                value: cell2.clone(),
            })
        },
        A::dic(handler),
    );
    match output {
        None => (error, None),
        Some((i, a, b, new_dic)) => {
            A::set_dic(handler, new_dic);
            handler.mark_sizes();
            (error, Some((i, a, b)))
        }
    }
}

// ---------------------------------------------------------------------
// the memoised functions (the records of mvbdu_algebra)

/// The unary memoised functions (`memo_identity`, `memo_not`,
/// `memo_constant_true`, `memo_constant_false`, the second
/// `memo_clean_head`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryMemo {
    Identity,
    Not,
    ConstTrue,
    ConstFalse,
    CleanHead,
}

/// The binary memoised functions
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryMemo {
    And,
    Or,
    Xor,
    Nand,
    Equiv,
    Nor,
    Imply,
    IsImplied,
    Nimply,
    NisImplied,
    Nfst,
    Nsnd,
    BiTrue,
    BiFalse,
    Fst,
    Snd,
}

/// `memoized_fun.get` of a unary memoised function
pub(crate) fn unary_get(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    memo: UnaryMemo,
    x: &Mvbdu,
) -> (Errors, Option<Mvbdu>) {
    match memo {
        // not_recursive_not_memoize_unary (fun error x -> error, x.value, Some x)
        UnaryMemo::Identity => (error, Some(x.clone())),
        UnaryMemo::ConstTrue | UnaryMemo::ConstFalse => {
            let b = memo == UnaryMemo::ConstTrue;
            match mvbdu_allocate(parameters, error, Skeleton::Leaf(b), Cell::Leaf(b), handler) {
                (_, None) => kappa_params::exception::raise(Exn::Exit),
                (error, Some((_, _, m))) => (error, Some(m)),
            }
        }
        UnaryMemo::Not => ok(Hash1::unsafe_get(
            parameters,
            error,
            x.id,
            &handler.memo(parameters).boolean_mvbdu_not,
        )),
        UnaryMemo::CleanHead => {
            match ok(Hash1::unsafe_get(
                parameters,
                error,
                x.id,
                &handler.memo(parameters).boolean_mvbdu_clean_head,
            )) {
                (error, None) => clean_head(parameters, error, handler, x),
                (error, Some(x)) => (error, Some(x)),
            }
        }
    }
}

/// `memoized_fun.store` of a unary memoised function
pub(crate) fn unary_store(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    memo: UnaryMemo,
    key: &Mvbdu,
    value: Mvbdu,
) -> Errors {
    match memo {
        UnaryMemo::Identity | UnaryMemo::ConstTrue | UnaryMemo::ConstFalse => error,
        UnaryMemo::Not => {
            let t = handler.memo_mut().boolean_mvbdu_not.clone();
            let (error, t) = ok(Hash1::set(parameters, error, key.id, value, t));
            handler.memo_mut().boolean_mvbdu_not = t;
            error
        }
        UnaryMemo::CleanHead => {
            let t = handler.memo_mut().boolean_mvbdu_clean_head.clone();
            let (error, t) = ok(Hash1::set(parameters, error, key.id, value, t));
            handler.memo_mut().boolean_mvbdu_clean_head = t;
            error
        }
    }
}

/// `memoized_fun.f parameters error leaf` of a unary memoised function:
/// the error and the cell of the result (the "depreciated" function
/// applied)
pub(crate) fn unary_f(
    parameters: &Parameters,
    error: Errors,
    memo: UnaryMemo,
    a: bool,
) -> (Errors, Cell) {
    match memo {
        UnaryMemo::Not => (error, Cell::Leaf(!a)),
        UnaryMemo::Identity => warn(parameters, error, (FILE, 505), "", Exn::Exit, Cell::Leaf(a)),
        UnaryMemo::ConstTrue => warn(
            parameters,
            error,
            (FILE, 525),
            "",
            Exn::Exit,
            Cell::Leaf(true),
        ),
        UnaryMemo::ConstFalse => warn(
            parameters,
            error,
            (FILE, 534),
            "",
            Exn::Exit,
            Cell::Leaf(false),
        ),
        // memoize_no_fun: (fun _ -> raise Exit)
        UnaryMemo::CleanHead => kappa_params::exception::raise(Exn::Exit),
    }
}

fn binary_table(d: &MemoTables, memo: BinaryMemo) -> &T2<Mvbdu> {
    match memo {
        BinaryMemo::And => &d.boolean_mvbdu_and,
        BinaryMemo::Or => &d.boolean_mvbdu_or,
        BinaryMemo::Xor => &d.boolean_mvbdu_xor,
        BinaryMemo::Nand => &d.boolean_mvbdu_nand,
        BinaryMemo::Equiv => &d.boolean_mvbdu_equiv,
        BinaryMemo::Nor => &d.boolean_mvbdu_nor,
        BinaryMemo::Imply => &d.boolean_mvbdu_imply,
        BinaryMemo::IsImplied => &d.boolean_mvbdu_is_implied,
        BinaryMemo::Nimply => &d.boolean_mvbdu_nimply,
        BinaryMemo::NisImplied => &d.boolean_mvbdu_nis_implied,
        BinaryMemo::Nfst => &d.boolean_mvbdu_nfst,
        BinaryMemo::Nsnd => &d.boolean_mvbdu_nsnd,
        BinaryMemo::BiTrue | BinaryMemo::BiFalse | BinaryMemo::Fst | BinaryMemo::Snd => {
            &d.boolean_mvbdu_fst
        }
    }
}

fn binary_table_mut(handler: &mut Handler, memo: BinaryMemo) -> &mut T2<Mvbdu> {
    let d = handler.memo_mut();
    match memo {
        BinaryMemo::And => &mut d.boolean_mvbdu_and,
        BinaryMemo::Or => &mut d.boolean_mvbdu_or,
        BinaryMemo::Xor => &mut d.boolean_mvbdu_xor,
        BinaryMemo::Nand => &mut d.boolean_mvbdu_nand,
        BinaryMemo::Equiv => &mut d.boolean_mvbdu_equiv,
        BinaryMemo::Nor => &mut d.boolean_mvbdu_nor,
        BinaryMemo::Imply => &mut d.boolean_mvbdu_imply,
        BinaryMemo::IsImplied => &mut d.boolean_mvbdu_is_implied,
        BinaryMemo::Nimply => &mut d.boolean_mvbdu_nimply,
        BinaryMemo::NisImplied => &mut d.boolean_mvbdu_nis_implied,
        BinaryMemo::Nfst => &mut d.boolean_mvbdu_nfst,
        BinaryMemo::Nsnd => &mut d.boolean_mvbdu_nsnd,
        BinaryMemo::BiTrue | BinaryMemo::BiFalse | BinaryMemo::Fst | BinaryMemo::Snd => {
            &mut d.boolean_mvbdu_fst
        }
    }
}

fn binary_is_memoized(memo: BinaryMemo) -> bool {
    !matches!(
        memo,
        BinaryMemo::BiTrue | BinaryMemo::BiFalse | BinaryMemo::Fst | BinaryMemo::Snd
    )
}

/// `memoized_fun.get` of a binary memoised function
pub(crate) fn binary_get(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    memo: BinaryMemo,
    a: &Mvbdu,
    b: &Mvbdu,
) -> (Errors, Option<Mvbdu>) {
    if binary_is_memoized(memo) {
        return ok(Hash2::unsafe_get(
            parameters,
            error,
            (a.id, b.id),
            binary_table(handler.memo(parameters), memo),
        ));
    }
    // not_recursive_binary
    match memo {
        BinaryMemo::Fst => (error, Some(a.clone())),
        BinaryMemo::Snd => (error, Some(b.clone())),
        _ => {
            let v = memo == BinaryMemo::BiTrue;
            match mvbdu_allocate(parameters, error, Skeleton::Leaf(v), Cell::Leaf(v), handler) {
                (_, None) => kappa_params::exception::raise(Exn::Exit),
                (error, Some((_, _, m))) => (error, Some(m)),
            }
        }
    }
}

/// `memoized_fun.store` of a binary memoised function
pub(crate) fn binary_store(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    memo: BinaryMemo,
    a: &Mvbdu,
    b: &Mvbdu,
    value: Mvbdu,
) -> Errors {
    if !binary_is_memoized(memo) {
        return error;
    }
    let t = binary_table(handler.memo_mut(), memo).clone();
    let (error, t) = ok(Hash2::set(parameters, error, (a.id, b.id), value, t));
    *binary_table_mut(handler, memo) = t;
    error
}

/// `fst (memoized_fun.f parameters error) a` (`left = true`) or `snd`:
/// the unary memoised function to apply to the other argument
pub(crate) fn binary_f(
    parameters: &Parameters,
    error: Errors,
    memo: BinaryMemo,
    left: bool,
    x: bool,
) -> (Errors, UnaryMemo) {
    use UnaryMemo::*;
    let r = match memo {
        BinaryMemo::And => {
            if x {
                Identity
            } else {
                ConstFalse
            }
        }
        BinaryMemo::Or => {
            if x {
                ConstTrue
            } else {
                Identity
            }
        }
        BinaryMemo::Xor => {
            if x {
                Not
            } else {
                Identity
            }
        }
        BinaryMemo::Nand => {
            if x {
                Not
            } else {
                ConstTrue
            }
        }
        BinaryMemo::Equiv => {
            if x {
                Identity
            } else {
                Not
            }
        }
        BinaryMemo::Nor => {
            if x {
                ConstFalse
            } else {
                Not
            }
        }
        BinaryMemo::Imply => {
            if left {
                if x { Identity } else { ConstTrue }
            } else if x {
                ConstTrue
            } else {
                Not
            }
        }
        BinaryMemo::IsImplied => {
            if left {
                if x { ConstTrue } else { Not }
            } else if x {
                Identity
            } else {
                ConstTrue
            }
        }
        BinaryMemo::Nimply => {
            if left {
                if x { Not } else { ConstFalse }
            } else if x {
                ConstFalse
            } else {
                Identity
            }
        }
        BinaryMemo::NisImplied => {
            if left {
                if x { ConstFalse } else { Identity }
            } else if x {
                Not
            } else {
                ConstFalse
            }
        }
        BinaryMemo::Nfst => {
            if left {
                if x { ConstFalse } else { ConstTrue }
            } else {
                Not
            }
        }
        BinaryMemo::Nsnd => {
            if left {
                Not
            } else if x {
                ConstFalse
            } else {
                ConstTrue
            }
        }
        BinaryMemo::BiTrue => return warn(parameters, error, (FILE, 785), "", Exn::Exit, Identity),
        BinaryMemo::BiFalse => {
            return warn(parameters, error, (FILE, 797), "", Exn::Exit, Identity);
        }
        BinaryMemo::Fst => return warn(parameters, error, (FILE, 809), "", Exn::Exit, Identity),
        BinaryMemo::Snd => return warn(parameters, error, (FILE, 821), "", Exn::Exit, Identity),
    };
    (error, r)
}

// ---------------------------------------------------------------------
// the operations

/// `boolean_mvbdu_true parameters handler error parameters`
pub fn boolean_mvbdu_true(
    parameters: &Parameters,
    handler: &mut Handler,
    error: Errors,
) -> (Errors, Option<Mvbdu>) {
    alg::generic_zeroary(parameters, handler, error, Cell::Leaf(true))
}

/// `boolean_mvbdu_false`
pub fn boolean_mvbdu_false(
    parameters: &Parameters,
    handler: &mut Handler,
    error: Errors,
) -> (Errors, Option<Mvbdu>) {
    alg::generic_zeroary(parameters, handler, error, Cell::Leaf(false))
}

/// `boolean_mvbdu_not` (and the other unary operations by their memo)
pub fn boolean_mvbdu_unary(
    parameters: &Parameters,
    handler: &mut Handler,
    error: Errors,
    memo: UnaryMemo,
    x: &Mvbdu,
) -> (Errors, Option<Mvbdu>) {
    alg::generic_unary(parameters, memo, handler, error, x)
}

/// `boolean_mvbdu_and`, `_or`, ...: the binary operations by their memo
pub fn boolean_mvbdu_binary(
    parameters: &Parameters,
    handler: &mut Handler,
    error: Errors,
    memo: BinaryMemo,
    a: &Mvbdu,
    b: &Mvbdu,
) -> (Errors, Option<Mvbdu>) {
    alg::generic_binary(parameters, memo, handler, error, a, b)
}

/// `clean_head parameters error handler` (the first `memo_clean_head`:
/// a plain table lookup, then `Mvbdu_algebra.clean_head` with
/// `boolean_mvbdu_or`)
pub fn clean_head(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    x: &Mvbdu,
) -> (Errors, Option<Mvbdu>) {
    alg::clean_head(parameters, handler, error, x)
}

/// `keep_head_only parameters error handler`
pub fn keep_head_only(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    x: &Mvbdu,
) -> (Errors, Option<Mvbdu>) {
    alg::keep_head_only(parameters, handler, error, x)
}

/// `keep_head_only_with_threshold parameters error handler ~threshold`
pub fn keep_head_only_with_threshold(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    threshold: i64,
    x: &Mvbdu,
) -> (Errors, Option<Mvbdu>) {
    alg::keep_head_only_with_threshold(parameters, handler, error, threshold, x)
}

/// `height parameters error handler`
pub fn height(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    x: &Mvbdu,
) -> (Errors, Option<i64>) {
    alg::height(parameters, error, handler, x)
}

/// `width parameters error handler`
pub fn width(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    x: &Mvbdu,
) -> (Errors, Option<i64>) {
    alg::width(parameters, error, handler, x)
}

// ---------------------------------------------------------------------
// lists

/// `merge_variables_lists parameters error handler list1 list2`
pub fn merge_variables_lists(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    list1: &VariablesList,
    list2: &VariablesList,
) -> (Errors, Option<VariablesList>) {
    crate::list_algebra::overwrite(
        &mut |p, e, h: &mut Handler, x1: &VariablesList, x2: &VariablesList| {
            ok(Hash2::unsafe_get(
                p,
                e,
                (x1.id, x2.id),
                &h.memo(p).boolean_mvbdu_merge_variables_lists,
            ))
        },
        &mut |p, e, h: &mut Handler, x1: &VariablesList, x2: &VariablesList, o| {
            let t = h.memo_mut().boolean_mvbdu_merge_variables_lists.clone();
            let (e, t) = ok(Hash2::set(p, e, (x1.id, x2.id), o, t));
            h.memo_mut().boolean_mvbdu_merge_variables_lists = t;
            e
        },
        error,
        parameters,
        handler,
        list1,
        list2,
    )
}

/// `length parameters error handler list`
pub fn length(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    list: &VariablesList,
) -> (Errors, i64) {
    crate::list_algebra::length(
        &mut |p, e, h: &mut Handler, x: &VariablesList| {
            ok(Hash1::unsafe_get(
                p,
                e,
                x.id,
                &h.memo(p).boolean_mvbdu_length_variables_list,
            ))
        },
        &mut |p, e, h: &mut Handler, x: &VariablesList, o| {
            let t = h.memo_mut().boolean_mvbdu_length_variables_list.clone();
            let (e, t) = ok(Hash1::set(p, e, x.id, o, t));
            h.memo_mut().boolean_mvbdu_length_variables_list = t;
            e
        },
        error,
        parameters,
        handler,
        list,
    )
}

/// `overwrite_association_lists parameters error handler list1 list2`
pub fn overwrite_association_lists(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    list1: &AssociationList,
    list2: &AssociationList,
) -> (Errors, Option<AssociationList>) {
    crate::list_algebra::overwrite(
        &mut |p, e, h: &mut Handler, x1: &AssociationList, x2: &AssociationList| {
            ok(Hash2::unsafe_get(
                p,
                e,
                (x1.id, x2.id),
                &h.memo(p).boolean_mvbdu_overwrite_association_list,
            ))
        },
        &mut |p, e, h: &mut Handler, x1: &AssociationList, x2: &AssociationList, o| {
            let t = h.memo_mut().boolean_mvbdu_overwrite_association_list.clone();
            let (e, t) = ok(Hash2::set(p, e, (x1.id, x2.id), o, t));
            h.memo_mut().boolean_mvbdu_overwrite_association_list = t;
            e
        },
        error,
        parameters,
        handler,
        list1,
        list2,
    )
}

/// `extensional_description_of_variables_list _ error parameters handler list`
pub fn extensional_description_of_variables_list(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    list: &VariablesList,
) -> (Errors, Option<Rc<Vec<i64>>>) {
    crate::list_algebra::extensional_gen(
        &|v, _: &()| v,
        &mut |p, e, h: &mut Handler, x: &VariablesList| {
            ok(Hash1::unsafe_get(
                p,
                e,
                x.id,
                &h.memo(p)
                    .boolean_mvbdu_extensional_description_of_variables_list,
            ))
        },
        &mut |p, e, h: &mut Handler, x: &VariablesList, o| {
            let t = h
                .memo_mut()
                .boolean_mvbdu_extensional_description_of_variables_list
                .clone();
            let (e, t) = ok(Hash1::set(p, e, x.id, o, t));
            h.memo_mut()
                .boolean_mvbdu_extensional_description_of_variables_list = t;
            e
        },
        error,
        parameters,
        handler,
        list,
    )
}

/// `extensional_description_of_association_list _ error parameters handler list`
pub fn extensional_description_of_association_list(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    list: &AssociationList,
) -> (Errors, Option<Rc<Vec<(i64, i64)>>>) {
    crate::list_algebra::extensional_gen(
        &|v, a: &i64| (v, *a),
        &mut |p, e, h: &mut Handler, x: &AssociationList| {
            ok(Hash1::unsafe_get(
                p,
                e,
                x.id,
                &h.memo(p)
                    .boolean_mvbdu_extensional_description_of_association_list,
            ))
        },
        &mut |p, e, h: &mut Handler, x: &AssociationList, o| {
            let t = h
                .memo_mut()
                .boolean_mvbdu_extensional_description_of_association_list
                .clone();
            let (e, t) = ok(Hash1::set(p, e, x.id, o, t));
            h.memo_mut()
                .boolean_mvbdu_extensional_description_of_association_list = t;
            e
        },
        error,
        parameters,
        handler,
        list,
    )
}

/// `extensional_description_of_range_list _ error parameters handler list`
pub fn extensional_description_of_range_list(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    list: &RangeList,
) -> (Errors, Option<Rc<Vec<(i64, (Option<i64>, Option<i64>))>>>) {
    crate::list_algebra::extensional_gen(
        &|v, a: &(Option<i64>, Option<i64>)| (v, *a),
        &mut |p, e, h: &mut Handler, x: &RangeList| {
            ok(Hash1::unsafe_get(
                p,
                e,
                x.id,
                &h.memo(p).boolean_mvbdu_extensional_description_of_range_list,
            ))
        },
        &mut |p, e, h: &mut Handler, x: &RangeList, o| {
            let t = h
                .memo_mut()
                .boolean_mvbdu_extensional_description_of_range_list
                .clone();
            let (e, t) = ok(Hash1::set(p, e, x.id, o, t));
            h.memo_mut().boolean_mvbdu_extensional_description_of_range_list = t;
            e
        },
        error,
        parameters,
        handler,
        list,
    )
}

/// `variables_of_mvbdu parameters error handler mvbdu`
pub fn variables_of_mvbdu(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    mvbdu: &Mvbdu,
) -> (Errors, Option<VariablesList>) {
    variables_of_mvbdu_gen(parameters, error, handler, None, mvbdu)
}

/// `variables_of_mvbdu_with_threshold parameters error handler ~threshold mvbdu`
pub fn variables_of_mvbdu_with_threshold(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    threshold: i64,
    mvbdu: &Mvbdu,
) -> (Errors, Option<VariablesList>) {
    variables_of_mvbdu_gen(parameters, error, handler, Some(threshold), mvbdu)
}

fn variables_of_mvbdu_gen(
    parameters: &Parameters,
    error: Errors,
    handler: &mut Handler,
    threshold: Option<i64>,
    mvbdu: &Mvbdu,
) -> (Errors, Option<VariablesList>) {
    // the two OCaml functions differ by their table and lines only
    let (l1, l2, l3) = if threshold.is_some() {
        (1606, 1610, 1638)
    } else {
        (1538, 1542, 1560)
    };
    let got = match threshold {
        None => ok(Hash1::unsafe_get(
            parameters,
            error,
            mvbdu.id,
            &handler.memo(parameters).boolean_mvbdu_variables_of_mvbdu,
        )),
        Some(t) => ok(Hash2::unsafe_get(
            parameters,
            error,
            (t, mvbdu.id),
            &handler.memo(parameters).boolean_mvbdu_variables_of_mvbdu_with_threshold,
        )),
    };
    match got {
        (error, Some(o)) => (error, Some(o)),
        (error, None) => {
            let empty = |error, handler: &mut Handler| {
                let (error, list) = crate::list_algebra::build_reversed_sorted_list::<()>(
                    parameters,
                    error,
                    handler,
                    &[],
                );
                (error, Some(list))
            };
            let (error, output) = match &mvbdu.value {
                Cell::Leaf(_) => empty(error, handler),
                Cell::Node(a) if threshold.is_none_or(|t| a.variable <= t) => {
                    let (error, list_false) = variables_of_mvbdu_gen(
                        parameters,
                        error,
                        handler,
                        threshold,
                        &a.branch_false,
                    );
                    let (error, list_true) = variables_of_mvbdu_gen(
                        parameters,
                        error,
                        handler,
                        threshold,
                        &a.branch_true,
                    );
                    let (error, singleton) = crate::list_algebra::build_reversed_sorted_list(
                        parameters,
                        error,
                        handler,
                        &[(a.variable, ())],
                    );
                    match (list_false, list_true) {
                        (Some(lf), Some(lt)) => {
                            let (error, ls) =
                                merge_variables_lists(parameters, error, handler, &lf, &lt);
                            match ls {
                                Some(ls) => merge_variables_lists(
                                    parameters, error, handler, &singleton, &ls,
                                ),
                                None => warn(parameters, error, (FILE, l1), "", Exn::Exit, None),
                            }
                        }
                        _ => warn(parameters, error, (FILE, l2), "", Exn::Exit, None),
                    }
                }
                Cell::Node(_) => empty(error, handler),
            };
            match output {
                Some(o) => {
                    let error = match threshold {
                        None => {
                            let t = handler.memo_mut().boolean_mvbdu_variables_of_mvbdu.clone();
                            let (error, t) =
                                ok(Hash1::set(parameters, error, mvbdu.id, o.clone(), t));
                            handler.memo_mut().boolean_mvbdu_variables_of_mvbdu = t;
                            error
                        }
                        Some(th) => {
                            let t = handler
                                .memo_mut()
                                .boolean_mvbdu_variables_of_mvbdu_with_threshold
                                .clone();
                            let (error, t) =
                                ok(Hash2::set(parameters, error, (th, mvbdu.id), o.clone(), t));
                            handler.memo_mut().boolean_mvbdu_variables_of_mvbdu_with_threshold = t;
                            error
                        }
                    };
                    (error, Some(o))
                }
                None => warn(parameters, error, (FILE, l3), "", Exn::Exit, None),
            }
        }
    }
}

/// `head_list`: `[lower_bound + 1; ...; upper_bound]`
fn head_list(lower_bound: i64, upper_bound: i64) -> std::ops::RangeInclusive<i64> {
    (lower_bound + 1)..=upper_bound
}

/// `extensional_description_of_mvbdu parameters handler error mvbdu`
/// (lists in OCaml order: index 0 is the head)
pub fn extensional_description_of_mvbdu(
    parameters: &Parameters,
    handler: &mut Handler,
    error: Errors,
    mvbdu: &Mvbdu,
) -> (Errors, Rc<Vec<Vec<(i64, i64)>>>) {
    let (error, got) = ok(Hash1::unsafe_get(
        parameters,
        error,
        mvbdu.id,
        &handler.memo(parameters).boolean_mvbdu_extensional_description_of_mvbdu,
    ));
    if let Some(o) = got {
        return (error, o);
    }
    // aux, iterative on the false branches; `output` is kept reversed
    // (its last element is the head of the OCaml list)
    let mut rev_output: Vec<Vec<(i64, i64)>> = Vec::new();
    let mut error = error;
    let mut cur = mvbdu.clone();
    let mut remanent: Option<(i64, i64)> = None;
    loop {
        match &cur.value {
            Cell::Leaf(true) => {
                rev_output.push(Vec::new());
                break;
            }
            Cell::Leaf(false) => break,
            Cell::Node(a) => {
                let (e, branch_true) =
                    extensional_description_of_mvbdu(parameters, handler, error, &a.branch_true);
                error = e;
                let upper_bound = a.upper_bound;
                if !branch_true.is_empty() {
                    match remanent {
                        None => {
                            let (e, ()) = warn(parameters, error, (FILE, 1808), "", Exn::Exit, ());
                            error = e;
                            rev_output.clear();
                        }
                        Some((var, lower_bound)) => {
                            for head in head_list(lower_bound, upper_bound) {
                                for tail in branch_true.iter() {
                                    let mut l = Vec::with_capacity(tail.len() + 1);
                                    l.push((var, head));
                                    l.extend_from_slice(tail);
                                    rev_output.push(l);
                                }
                            }
                        }
                    }
                }
                remanent = Some((a.variable, upper_bound));
                let next = a.branch_false.clone();
                cur = next;
            }
        }
    }
    rev_output.reverse();
    let output = Rc::new(rev_output);
    let t = handler
        .memo_mut()
        .boolean_mvbdu_extensional_description_of_mvbdu
        .clone();
    let (error, t) = ok(Hash1::set(parameters, error, mvbdu.id, output.clone(), t));
    handler.memo_mut().boolean_mvbdu_extensional_description_of_mvbdu = t;
    (error, output)
}

/// `extensional_description_of_mvbdu_with_threshold parameters handler error ~threshold mvbdu`
pub fn extensional_description_of_mvbdu_with_threshold(
    parameters: &Parameters,
    handler: &mut Handler,
    error: Errors,
    threshold: i64,
    mvbdu: &Mvbdu,
) -> (Errors, Rc<Vec<(Vec<(i64, i64)>, Mvbdu)>>) {
    let (error, bdd_true) = boolean_mvbdu_true(parameters, handler, error);
    let Some(bdd_true) = bdd_true else {
        return (error, Rc::new(Vec::new()));
    };
    fn aux1(
        parameters: &Parameters,
        handler: &mut Handler,
        error: Errors,
        threshold: i64,
        bdd_true: &Mvbdu,
        mvbdu: &Mvbdu,
    ) -> (Errors, Rc<Vec<(Vec<(i64, i64)>, Mvbdu)>>) {
        let (error, got) = ok(Hash2::unsafe_get(
            parameters,
            error,
            (threshold, mvbdu.id),
            &handler
                .memo(parameters)
                .boolean_mvbdu_extensional_description_of_mvbdu_with_threshold,
        ));
        if let Some(o) = got {
            return (error, o);
        }
        let mut rev_output: Vec<(Vec<(i64, i64)>, Mvbdu)> = Vec::new();
        let mut error = error;
        let mut cur = mvbdu.clone();
        let mut remanent: Option<(i64, i64)> = None;
        loop {
            match &cur.value {
                Cell::Leaf(true) => {
                    rev_output.push((Vec::new(), bdd_true.clone()));
                    break;
                }
                Cell::Leaf(false) => break,
                Cell::Node(a) if a.variable <= threshold => {
                    let (e, branch_true) = aux1(
                        parameters,
                        handler,
                        error,
                        threshold,
                        bdd_true,
                        &a.branch_true,
                    );
                    error = e;
                    let upper_bound = a.upper_bound;
                    if !branch_true.is_empty() {
                        match remanent {
                            None => {
                                let (e, ()) =
                                    warn(parameters, error, (FILE, 1881), "", Exn::Exit, ());
                                error = e;
                                rev_output.clear();
                            }
                            Some((var, lower_bound)) => {
                                for head in head_list(lower_bound, upper_bound) {
                                    for (tail, b) in branch_true.iter() {
                                        let mut l = Vec::with_capacity(tail.len() + 1);
                                        l.push((var, head));
                                        l.extend_from_slice(tail);
                                        rev_output.push((l, b.clone()));
                                    }
                                }
                            }
                        }
                    }
                    remanent = Some((a.variable, upper_bound));
                    let next = a.branch_false.clone();
                    cur = next;
                }
                Cell::Node(_) => {
                    rev_output.push((Vec::new(), cur.clone()));
                    break;
                }
            }
        }
        rev_output.reverse();
        let output = Rc::new(rev_output);
        let t = handler
            .memo_mut()
            .boolean_mvbdu_extensional_description_of_mvbdu_with_threshold
            .clone();
        let (error, t) = ok(Hash2::set(
            parameters,
            error,
            (threshold, mvbdu.id),
            output.clone(),
            t,
        ));
        handler
            .memo_mut()
            .boolean_mvbdu_extensional_description_of_mvbdu_with_threshold = t;
        (error, output)
    }
    aux1(parameters, handler, error, threshold, &bdd_true, mvbdu)
}

/// `to_formula parameters handler error mvbdu`
pub fn to_formula(
    parameters: &Parameters,
    handler: &mut Handler,
    error: Errors,
    mvbdu: &Mvbdu,
) -> (Errors, Rc<Formula<i64>>) {
    let (error, got) = ok(Hash1::unsafe_get(
        parameters,
        error,
        mvbdu.id,
        &handler.memo(parameters).boolean_mvbdu_to_formula,
    ));
    if let Some(o) = got {
        return (error, o);
    }
    let (error, output) = match &mvbdu.value {
        Cell::Leaf(true) => (error, Rc::new(Formula::True)),
        Cell::Leaf(false) => (error, Rc::new(Formula::False)),
        Cell::Node(a) => match a.upper_bound {
            -1 => to_formula(parameters, handler, error, &a.branch_false),
            1 => to_formula(parameters, handler, error, &a.branch_true),
            0 => {
                let atom = Formula::P(a.variable);
                let (error, ot) = to_formula(parameters, handler, error, &a.branch_true);
                let (error, of) = to_formula(parameters, handler, error, &a.branch_false);
                let imply_false = Formula::Imply(
                    Box::new(Formula::Not(Box::new(atom.clone()))),
                    Box::new((*ot).clone()),
                );
                let imply_true = Formula::Imply(Box::new(atom), Box::new((*of).clone()));
                (
                    error,
                    Rc::new(Formula::And(Box::new(imply_false), Box::new(imply_true))),
                )
            }
            n => warn(
                parameters,
                error,
                (FILE, 1966),
                &format!("The mvbdu should only contain predicates. Upper bound: {n}"),
                Exn::Exit,
                Rc::new(Formula::True),
            ),
        },
    };
    let t = handler.memo_mut().boolean_mvbdu_to_formula.clone();
    let (error, t) = ok(Hash1::set(parameters, error, mvbdu.id, output.clone(), t));
    handler.memo_mut().boolean_mvbdu_to_formula = t;
    (error, output)
}

/// `last_entry parameter handler error`
pub fn last_entry(parameters: &Parameters, handler: &Handler, error: Errors) -> (Errors, i64) {
    MvbduDic::last_entry(parameters, error, &handler.mvbdu_dictionary)
}

/// `print_mvbdu parameter mvbdu` (`print_cell` inlined)
pub fn print_mvbdu(parameter: &Parameters, mvbdu: &Mvbdu) {
    use kappa_logging::lfprintf;
    use kappa_logging::loggers::print_newline;
    use kappa_params::remanent_parameters::{get_logger, get_prefix, update_prefix};
    lfprintf!(
        get_logger(parameter),
        "%sId=%i",
        get_prefix(parameter),
        mvbdu.id
    );
    print_newline(get_logger(parameter));
    let parameter = update_prefix(parameter, " ");
    match &mvbdu.value {
        Cell::Leaf(x) => {
            let s = format!("Leaf {} \n", if *x { "True" } else { "False" });
            lfprintf!(
                get_logger(&parameter),
                "%s%s",
                get_prefix(&parameter),
                s.as_str()
            );
            print_newline(get_logger(&parameter));
        }
        Cell::Node(x) => {
            lfprintf!(
                get_logger(&parameter),
                "%sNode(site_type:%i<%i)",
                get_prefix(&parameter),
                x.variable,
                x.upper_bound + 1
            );
            print_newline(get_logger(&parameter));
            let parameter = update_prefix(&parameter, " ");
            print_mvbdu(&parameter, &x.branch_true);
            print_mvbdu(&parameter, &x.branch_false);
        }
    }
}
