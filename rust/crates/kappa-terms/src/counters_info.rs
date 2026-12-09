//! Types of `Counters_info` (siteGraphs/counters_info.ml) needed by the AST.

use kappa_ds::loc::Annoted;

/// `translate_int`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TranslateInt {
    BasisMinusInput(i64),
}

impl TranslateInt {
    /// `apply_int` (63-bit wrapping subtraction like OCaml `-`).
    pub fn apply(self, i: i64) -> i64 {
        match self {
            TranslateInt::BasisMinusInput(d) => ocaml_wrap(d.wrapping_sub(i)),
        }
    }
}

fn ocaml_wrap(x: i64) -> i64 {
    (x << 1) >> 1
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ConversionInfo {
    pub from_sig_name: Annoted<String>,
    pub convert_value: TranslateInt,
    pub convert_delta: TranslateInt,
}

/// `origin`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Origin {
    FromOriginalAst,
    FromClteElimination(ConversionInfo),
}

impl Origin {
    /// `apply_origin_to_value`.
    pub fn apply_to_value(&self, i: i64) -> i64 {
        match self {
            Origin::FromOriginalAst => i,
            Origin::FromClteElimination(d) => d.convert_value.apply(i),
        }
    }

    /// `apply_origin_to_delta`.
    pub fn apply_to_delta(&self, i: i64) -> i64 {
        match self {
            Origin::FromOriginalAst => i,
            Origin::FromClteElimination(d) => d.convert_delta.apply(i),
        }
    }
}

/// `Counters_info.counter_sig`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CounterSig {
    pub counter_sig_name: Annoted<String>,
    pub counter_sig_min: Option<Annoted<Option<i64>>>,
    pub counter_sig_max: Option<Annoted<Option<i64>>>,
    pub counter_sig_visible: Origin,
    pub counter_sig_default: i64,
}
