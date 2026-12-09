//! Port of the operator enums of `Operator` (dataStructures/operator.ml).

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BinAlgOp {
    Mult,
    Sum,
    Div,
    Minus,
    Pow,
    Modulo,
    Min,
    Max,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum UnAlgOp {
    Log,
    Sqrt,
    Exp,
    Sinus,
    Cosinus,
    Tan,
    Int,
    UMinus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StateAlgOp {
    CpuTime,
    TimeVar,
    EventVar,
    NullEventVar,
    TmaxVar,
    EmaxVar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BinBoolOp {
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CompareOp {
    Greater,
    Smaller,
    Equal,
    Diff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RevDep {
    Alg(i64),
    Rule(i64),
    Modif(i64),
}
