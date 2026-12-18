//! Port of memo_sig.ml. The OCaml handler record is polymorphic in its
//! tables; KaSa only has the `Boolean_mvbdu` instance, so the handler is
//! [`crate::boolean_mvbdu::Handler`] (re-exported here). Its
//! `print_cell` / `print_skel` / `print_mvbdu` fields are always
//! `Boolean_mvbdu`'s printers (functions of that module).

pub use crate::boolean_mvbdu::{Handler, MemoTables};
