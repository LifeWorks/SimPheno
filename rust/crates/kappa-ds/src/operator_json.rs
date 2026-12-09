//! JSON (de)serialisers of `Operator` (dataStructures/operator.ml), plus
//! `un_bool_op` which `operator.rs` does not define.

use crate::json::Json;
use crate::json_read::{type_error, JResult};
use crate::operator::{BinAlgOp, BinBoolOp, CompareOp, StateAlgOp, UnAlgOp};

/// `Operator.un_bool_op` (only `NOT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum UnBoolOp {
    Not,
}

macro_rules! str_enum {
    ($t:ty, $msg:expr, $($v:path => $s:expr),+ $(,)?) => {
        impl $t {
            /// `Operator.*_to_string`.
            pub fn to_ocaml_string(self) -> &'static str {
                match self { $($v => $s),+ }
            }
            /// `Operator.*_to_json`.
            pub fn to_json(self) -> Json {
                Json::str(self.to_ocaml_string())
            }
            /// `Operator.*_of_json`.
            pub fn of_json(j: &Json) -> JResult<Self> {
                match j {
                    $(Json::String(s) if s == $s => Ok($v),)+
                    x => Err(type_error($msg, x)),
                }
            }
        }
    };
}

str_enum!(BinAlgOp, "Uncorrect bin_alg_op",
    BinAlgOp::Mult => "*", BinAlgOp::Sum => "+", BinAlgOp::Div => "/", BinAlgOp::Minus => "-",
    BinAlgOp::Pow => "^", BinAlgOp::Modulo => "[mod]", BinAlgOp::Min => "[min]", BinAlgOp::Max => "[max]");
str_enum!(UnAlgOp, "Uncorrect un_alg_op",
    UnAlgOp::Cosinus => "[cos]", UnAlgOp::Sinus => "[sin]", UnAlgOp::Tan => "[tan]", UnAlgOp::Exp => "[exp]",
    UnAlgOp::Sqrt => "[sqrt]", UnAlgOp::Int => "[int]", UnAlgOp::Log => "[log]", UnAlgOp::UMinus => "-");
str_enum!(StateAlgOp, "Uncorrect state_alg_op",
    StateAlgOp::CpuTime => "[Tsim]", StateAlgOp::TimeVar => "[T]", StateAlgOp::EventVar => "[E]",
    StateAlgOp::NullEventVar => "[E-]", StateAlgOp::TmaxVar => "[Tmax]", StateAlgOp::EmaxVar => "[Emax]");
str_enum!(BinBoolOp, "Uncorrect boolean op", BinBoolOp::And => "&&", BinBoolOp::Or => "||");
str_enum!(UnBoolOp, "Uncorrect boolean op", UnBoolOp::Not => "[not]");
str_enum!(CompareOp, "Uncorrect compare_op",
    CompareOp::Greater => ">", CompareOp::Smaller => "<", CompareOp::Equal => "=", CompareOp::Diff => "!=");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        for op in [BinAlgOp::Mult, BinAlgOp::Modulo, BinAlgOp::Max] {
            assert_eq!(BinAlgOp::of_json(&op.to_json()).unwrap(), op);
        }
        assert_eq!(UnAlgOp::of_json(&Json::str("-")).unwrap(), UnAlgOp::UMinus);
        assert!(CompareOp::of_json(&Json::str("==")).is_err());
    }
}
