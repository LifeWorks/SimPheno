//! Port of core/KaSa_rep/counting_enumerating_species (Phase 8d): the
//! enumeration / counting of the chemical species built from bricks with
//! holes (`Int_inf`, `Linear_combination`, `Counting_algebrae`,
//! `Counting_engine`, `Counting_print`, `Counting_test`). KaSa does not
//! use it; the sanity test (core/KaSa_rep/sanity_test) runs
//! `Counting_test`.

pub mod counting_algebrae;
pub mod counting_engine;
pub mod counting_print;
pub mod counting_test;
pub mod int_inf;

/// `Linear_combination.linear_combination`: (coefficient, brick)
pub type LinearCombination<B> = Vec<(i64, B)>;
