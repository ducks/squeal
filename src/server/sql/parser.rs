pub(in crate::sql) mod aggregate;
mod drop_statement;
mod support_function;
mod write_rule;
use super::relation::RelationName;
use super::types::*;
pub(super) use drop_statement::{missing_signature, missing_target};
pub(super) mod administration;
mod anonymous;
mod casts;
pub(super) mod local_sql;
mod number;
mod partition_bound;
mod partition_key;
pub(super) mod portal;
pub(super) mod scalar_block;
pub use administration::{
    Administration, MemberOptions, RoleCommand, RoleOptions, SchemaCommand, TableGrant,
};
mod escape;
pub(super) mod exists;
pub(super) mod function;
pub(super) mod login;
mod table_like;
mod trigger_body;
pub(super) mod typed;
pub(super) use anonymous::{execute as execute_anonymous, table_command, table_commands};
pub(super) use table_like::{Generation, LikeClause};

pub(super) use trigger_body::parse as parse_trigger_body;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expr {
    pub kind: ExprKind,
    pub position: usize,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum ExprKind {
    CurrentTimestamp(Option<u8>),
    Default,
    #[serde(skip)]
    InferredParameter(usize, std::sync::Arc<super::inference::Context>),
    Parameter(usize, Option<Type>),
    Literal(Value, Type),
    Column(Option<String>, String),
    WholeRow(String),
    // Source qualifier, field position and expected arity for SET (...) = ROW(q.*).
    ExpandedField(String, usize, usize),
    Attribute(String, usize, Type),
    Cast(Box<Expr>, Type, Option<usize>, Option<String>),
    ExtractEpoch(Box<Expr>),
    AtZone(Vec<Expr>),
    UnaryPlus(Box<Expr>),
    BitNot(Box<Expr>),
    ReverseNullOrder(Box<Expr>),
    UnaryMinus(Box<Expr>),
    Not(Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    Is(Box<Expr>, Option<bool>, bool, bool),
    Call(String, Vec<Expr>),
    RoutineCall(RelationName, Vec<Expr>),
    Row(Vec<Expr>),
    Field(Box<Expr>, String),
    Coalesce(Vec<Expr>),
    NullIf(Vec<Expr>),
    MinMax(bool, Vec<Expr>),
    // Existing stored searched CASE expressions have just the first two fields.
    Case(
        Vec<(Expr, Expr)>,
        Box<Expr>,
        #[serde(default)] Option<Box<Expr>>,
    ),
    In(Box<Expr>, Vec<Expr>, bool),
    #[serde(skip)]
    Exists(usize, Vec<Expr>),
    ScalarSelect(usize),
    InSelect(Box<Expr>, usize, bool),
    #[serde(skip)]
    ArrayProbe(Box<Expr>, usize),
    #[serde(skip)]
    ArrayRows(Option<Box<(String, String)>>, Vec<Expr>),
    ScalarArray(String, Box<Expr>, Box<Expr>, bool),
    Array(Vec<Expr>, Option<super::array::Element>),
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Item {
    #[serde(skip)]
    RowNumber(Option<String>, usize, Option<Box<WindowOrder>>),
    #[serde(skip)]
    Lag(Box<Expr>, Option<String>, usize, Box<WindowOrder>),
    #[serde(skip)]
    ArraySelect(usize, Option<String>, usize),
    #[serde(skip)]
    Subscripts(Box<Select>, Option<String>, usize),
    Star(Option<String>),
    Expr(Expr, Option<String>),
}
#[derive(Clone, Debug)]
pub struct WindowOrder {
    pub rank: bool,
    pub key: Expr,
    pub descending: bool,
    pub nulls_first: bool,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum JoinType {
    Inner,
    Cross,
    Left,
    Full,
}
#[derive(Clone, Debug)]
pub enum TableFunction {
    RestoreAttributeStats,
    CatalogForeignKeys,
    Routine(String),
    Unnest,
    UnnestOrdinality,
    RegexpMatches,
    RegexpSplitToTable,
    InputErrorInfo,
}

impl TableFunction {
    fn set_name(name: &str) -> bool {
        name == "generate_series" || Self::single_column(name).is_some()
    }

    fn single_column(name: &str) -> Option<Self> {
        match name {
            "unnest" => Some(Self::Unnest),
            "regexp_matches" => Some(Self::RegexpMatches),
            "regexp_split_to_table" => Some(Self::RegexpSplitToTable),
            _ => None,
        }
    }
}

impl Expr {
    fn check_column_default(&self, tokens: &[Token]) -> Result<()> {
        self.check_restricted(tokens, false)
    }
    fn check_restricted(&self, tokens: &[Token], partition: bool) -> Result<()> {
        use ExprKind::*;
        let invalid = |code, message| {
            let position = if matches!(&self.kind, Column(..) | Call(..)) {
                // Parentheses group the expression but the diagnostic points to its name.
                let start = tokens.partition_point(|t| t.position < self.position);
                tokens[start..]
                    .iter()
                    .find(|t| !matches!(&t.kind,TokenKind::Symbol(s) if s=="("))
                    .map_or(self.position, |t| t.position)
            } else {
                self.position
            };
            SqlError::new(code, message).at(position)
        };
        match &self.kind {
            Column(..) | WholeRow(..) | Attribute(..) => Err(invalid(
                "0A000",
                if partition {
                    "cannot use column reference in partition bound expression"
                } else {
                    "cannot use column reference in DEFAULT expression"
                },
            )),
            ScalarSelect(..) | Exists(..) | InSelect(..) | ArrayProbe(..) => Err(invalid(
                "0A000",
                if partition {
                    "cannot use subquery in partition bound"
                } else {
                    "cannot use subquery in DEFAULT expression"
                },
            )),
            Cast(e, ..)
            | Is(e, ..)
            | UnaryPlus(e)
            | UnaryMinus(e)
            | BitNot(e)
            | Not(e)
            | Field(e, ..)
            | ExtractEpoch(e) => e.check_restricted(tokens, partition),
            Binary(_, a, b) | ScalarArray(_, a, b, ..) => {
                a.check_restricted(tokens, partition)?;
                b.check_restricted(tokens, partition)
            }
            In(e, args, ..) => {
                e.check_restricted(tokens, partition)?;
                args.iter()
                    .try_for_each(|e| e.check_restricted(tokens, partition))
            }
            Case(arms, otherwise, test) => {
                if let Some(expr) = test {
                    expr.check_restricted(tokens, partition)?;
                }
                for (a, b) in arms {
                    a.check_restricted(tokens, partition)?;
                    b.check_restricted(tokens, partition)?;
                }
                otherwise.check_restricted(tokens, partition)
            }
            Call(_, args)
            | RoutineCall(_, args)
            | Row(args)
            | Array(args, ..)
            | Coalesce(args)
            | AtZone(args)
            | NullIf(args)
            | MinMax(_, args) => {
                // The arguments are transformed before the function is classified.
                args.iter()
                    .try_for_each(|e| e.check_restricted(tokens, partition))?;
                if matches!(&self.kind,Call(name,_) if aggregate::builtin_name(name)) {
                    return Err(invalid(
                        "42803",
                        if partition {
                            "aggregate functions are not allowed in partition bound"
                        } else {
                            "aggregate functions are not allowed in DEFAULT expressions"
                        },
                    ));
                }
                if self.returns_set() {
                    return Err(invalid(
                        "0A000",
                        if partition {
                            "set-returning functions are not allowed in partition bound"
                        } else {
                            "set-returning functions are not allowed in DEFAULT expressions"
                        },
                    ));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
    fn returns_set(&self) -> bool {
        matches!(&self.kind, ExprKind::Call(name, _) if TableFunction::set_name(name))
    }

    fn set_position(&self) -> Option<usize> {
        use ExprKind::*;
        if self.returns_set() {
            return Some(self.position);
        }
        match &self.kind {
            Cast(e, ..)
            | Is(e, ..)
            | UnaryPlus(e)
            | UnaryMinus(e)
            | BitNot(e)
            | Not(e)
            | Field(e, ..)
            | ExtractEpoch(e) => e.set_position(),
            Binary(_, a, b) | ScalarArray(_, a, b, ..) => {
                a.set_position().or_else(|| b.set_position())
            }
            Call(_, args)
            | Row(args)
            | Array(args, ..)
            | RoutineCall(_, args)
            | AtZone(args)
            | NullIf(args)
            | MinMax(_, args) => args.iter().find_map(Self::set_position),
            _ => None,
        }
    }

    fn set_error(message: &str, position: usize) -> SqlError {
        SqlError::new("0A000", message)
            .at(position)
            .hint("You might be able to move the set-returning function into a LATERAL FROM item.")
    }

    fn require_scalar(&self, clause: &str) -> Result<()> {
        if let Some(position) = self.set_position() {
            return Err(SqlError::new(
                "0A000",
                format!("set-returning functions are not allowed in {clause}"),
            )
            .at(position));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum SampleMethod {
    System,
    Bernoulli,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Source {
    Sample(RelationName, Option<String>, SampleMethod, Vec<Expr>),
    Table(RelationName, Option<String>),
    Only(RelationName, Option<String>),
    Derived(Box<Select>, Option<String>, DerivedMode, Vec<String>),
    #[serde(skip)]
    Recursive(Box<Select>, Vec<String>, String),
    #[serde(skip)]
    Working(String),
    #[serde(skip)]
    Subscripts(String, Vec<Expr>),
    #[serde(skip)]
    Series(String, Vec<Expr>),
    Function(String, Vec<Expr>),
    #[serde(skip)]
    PartitionOrdinal(String, Vec<Expr>, String, Vec<String>),
    #[serde(skip)]
    TableFunction(TableFunction, Vec<Expr>, String, Vec<String>),
    Join(Box<Source>, Box<Source>, Expr, JoinType),
    #[serde(skip)]
    // NATURAL defers the key list until both source descriptors are known.
    Using(Box<Source>, Box<Source>, Option<Vec<String>>, JoinType),
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DerivedMode {
    Table,
    Scalar,
    Lateral,
    #[serde(skip)]
    LateralValues,
}
// Preserve the existing boolean representation of UNION arms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum SetOp {
    Union(bool),
    Except { all: bool },
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Select {
    pub distinct: bool,
    #[serde(default)]
    pub distinct_on: Box<[Expr]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unions: Vec<(SetOp, Select)>,
    #[serde(skip)]
    pub exists_keys: Option<usize>,
    #[serde(skip)]
    pub array_probe: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memberships: Vec<Select>,
    pub items: Vec<Item>,
    pub sources: Vec<Source>,
    pub filter: Option<Expr>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group_by: Vec<Expr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub having: Option<Expr>,
    pub order: Vec<(Expr, bool)>,
    pub limit: Option<Expr>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub with_ties: bool,
    pub offset: Option<Expr>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexOrder {
    pub descending: bool,
    pub nulls_first: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lower: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<TextOrder>,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum TextOrder {
    Bpchar,
    Varchar,
    TextPattern,
    VarcharPattern,
}

#[derive(Clone, Debug)]
pub struct IndexClass {
    pub position: usize,
    pub name: RelationName,
    pub options: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ConcatForm {
    Operator,
    Function,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum NumericKey {
    TextC,
    Divide(i32),
    Constant(i32),
    Abs,
    Add(i32),
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrinClass {
    pub name: String,
    pub options: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BtreeDedup {
    pub value: String,
    pub first: bool,
}

impl BtreeDedup {
    pub fn enabled(&self) -> Result<bool> {
        super::types::boolean(&self.value).map_err(|_| {
            SqlError::new(
                "22023",
                format!(
                    r#"invalid value for boolean option "deduplicate_items": {}"#,
                    self.value
                ),
            )
        })
    }
}

#[derive(Clone, Debug)]
pub enum IndexKind {
    Brin(Option<u32>, Vec<BrinClass>, Option<String>),
    Gist(
        usize,
        Vec<(String, String)>,
        Option<Box<Expr>>,
        Vec<Option<u16>>,
        Option<Box<str>>,
    ),
    Rtree,
    InetGist,
    SpGist(Option<u8>, Option<Box<Expr>>, bool),
    Gin(Vec<(String, String)>),
    Hash {
        class: Option<IndexClass>,
        predicate: Option<String>,
        fillfactor: Option<u8>,
    },
    Ordinary {
        dedup: Option<Box<BtreeDedup>>,
        fillfactor: Option<u8>,
        only: bool,
        classes: Vec<IndexClass>,
        predicate: Option<String>,
        order: Vec<IndexOrder>,
        expressions: Vec<(usize, String)>,
    },
    Unique {
        order: Vec<IndexOrder>,
        dedup: Option<Box<BtreeDedup>>,
        only: bool,
        include: usize,
        classes: Vec<IndexClass>,
        nulls_not_distinct: bool,
        c_collation: Vec<usize>,
        posix_collation: Vec<usize>,
        lower_keys: Vec<usize>,
        upper_keys: Vec<usize>,
        md5_keys: Vec<usize>,
        numeric_keys: Vec<(usize, NumericKey)>,
        date_keys: Vec<usize>,
        concat_keys: Vec<(usize, String, ConcatForm)>,
        coalesce_keys: Vec<(usize, i32)>,
        predicate: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DeleteAction {
    NoAction,
    Cascade,
    SetNull,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TriggerWhen {
    AfterInsertStatement,
    AfterUpdateStatement(String),
    Truncate {
        after: bool,
        args: Vec<String>,
    },
    Events {
        after: bool,
        insert: bool,
        update: bool,
        delete: bool,
    },
    NotNull(String),
    AnyInt(String, Vec<i32>),
}

impl TriggerWhen {
    fn from_expr(expr: Expr) -> Result<Self> {
        let unsupported = || SqlError::new("0A000", "unsupported trigger WHEN condition");
        let field = |expr: Expr| match expr.kind {
            ExprKind::Column(Some(row), name) if row == "new" => Ok(name),
            _ => Err(unsupported()),
        };
        match expr.kind {
            ExprKind::Is(value, None, true, true) => Ok(Self::NotNull(field(*value)?)),
            ExprKind::ScalarArray(op, left, right, false) if op == "=" => {
                let name = field(*left)?;
                let ExprKind::Array(elements, None) = right.kind else {
                    return Err(unsupported());
                };
                if elements.is_empty() {
                    return Err(unsupported());
                }
                if elements.len() > 128 {
                    return Err(SqlError::new("54000", "trigger WHEN array limit exceeded"));
                }
                let mut values = Vec::with_capacity(elements.len());
                for element in elements {
                    let ExprKind::Literal(Value::Integer(n), Type::Int4) = element.kind else {
                        return Err(unsupported());
                    };
                    values.push(i32::try_from(n).map_err(|_| unsupported())?);
                }
                Ok(Self::AnyInt(name, values))
            }
            _ => Err(unsupported()),
        }
    }
}

#[derive(Clone, Debug)]
pub enum InsertReturn {
    Integer(i32),
    Target(String),
    All,
    Column(String),
    TableOid(Type),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictExpression {
    Column,
    Lower,
    Upper,
    Coalesce(i32),
}

#[derive(Clone, Debug)]
pub struct ConflictKey {
    pub position: usize,
    pub expression: ConflictExpression,
    pub name: String,
    pub pattern: bool,
    pub c_collation: bool,
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum CheckOption {
    Local,
    Cascaded,
}

#[derive(Clone, Copy, Debug)]
pub struct ViewOptions {
    pub security_invoker: bool,
    pub check: Option<CheckOption>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Isolation {
    ReadUncommitted,
    #[default]
    ReadCommitted,
    RepeatableRead,
    Serializable,
}
impl Isolation {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::ReadUncommitted => "read uncommitted",
            Self::ReadCommitted => "read committed",
            Self::RepeatableRead => "repeatable read",
            Self::Serializable => "serializable",
        }
    }
}

#[derive(Clone, Debug)]
pub enum ConflictTarget {
    Keys(Vec<ConflictKey>, Option<Box<(Expr, Option<String>)>>),
    Constraint(String),
}

#[derive(Clone, Debug)]
pub enum Conflict {
    Nothing(Option<String>),
    Ignore(ConflictTarget, Option<String>),
    Update(
        ConflictTarget,
        Vec<(String, Expr)>,
        Option<Expr>,
        Vec<Select>,
        Option<String>,
    ),
}

#[derive(Clone, Debug)]
pub struct CurrentOf {
    pub cursor: String,
    pub address: Option<(u32, u32, u16)>,
    pub analyze: bool,
    pub returning_all: bool,
}

#[derive(Clone, Debug, Default)]
pub struct MutationScope {
    pub current: Option<CurrentOf>,
    pub alias: Option<String>,
    pub from: Option<Source>,
    pub returning: Vec<(Expr, Option<String>)>,
}

#[derive(Clone, Debug)]
pub struct Reference {
    pub on_delete: DeleteAction,
    pub name: Option<String>,
    pub column: String,
    pub parent: RelationName,
    pub target: Option<String>,
}

#[derive(Clone, Debug)]
pub struct TableKey {
    pub deferrable: bool,
    pub name: Option<String>,
    pub primary: bool,
    pub exclusion: bool,
    pub columns: Vec<String>,
    pub include: Vec<String>,
    pub using_index: Option<String>,
    pub drop_constraint: Option<String>,
    pub position: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct GistExclusion {
    pub name: Option<String>,
    pub column: String,
    pub overlap: Option<String>,
    pub include: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum RangeDatum {
    Min,
    Integer(i64),
    Text(String),
    Max,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TupleBound {
    pub lower: Vec<RangeDatum>,
    pub upper: Vec<RangeDatum>,
}

#[derive(Clone, Debug)]
pub enum PartitionBound {
    Hash((i64, i64)),
    Number((i64, i64), bool),
    Text(Vec<Option<String>>),
    Tuple(TupleBound),
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum PartitionFunction {
    Abs,
    SqlOffset { oid: u32, delta: i32 },
    Substr { start: i32, length: i32 },
}

// Integer offsets predate function expressions and serialize as plain numbers.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum PartitionExpression {
    Offset(i32),
    Function(PartitionFunction),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OnCommit {
    Drop,
    DeleteRows,
}

#[derive(Clone, Debug)]
pub struct CheckDefinition {
    pub name: Option<String>,
    pub sql: String,
    pub unenforced: bool,
    pub no_inherit: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PartitionColumn {
    pub collation: Option<super::collation::Locale>,
    pub required: Option<Option<String>>,
    pub default: Option<Expr>,
}
#[derive(Clone, Debug, Default)]
pub struct CreateOptions {
    pub method: Option<Box<str>>,
    pub partition_columns: std::collections::BTreeMap<String, PartitionColumn>,
    pub base_modifiers: Vec<(String, i32)>,
    pub compression: Vec<(String, String)>,
    pub local_not_null: Vec<String>,
    pub copied_storage: Vec<(String, StorageStrategy)>,
    pub tuple_bound: Option<TupleBound>,
    pub range_offsets: std::collections::BTreeMap<usize, PartitionExpression>,
    pub keys: Vec<TableKey>,
    pub exclusions: Vec<GistExclusion>,
    pub hash_ops: Vec<Option<String>>,
    pub range_bound: Option<(i64, i64)>,
    pub default_bound: bool,
    pub list_key: bool,
    pub list_divisor: Option<i32>,
    pub list_lower: bool,
    pub text_bound: Option<Vec<Option<String>>>,
    pub list_bound: bool,
    pub hash_bound: Option<(i64, i64)>,
    pub if_not_exists: bool,
    pub range_keys: Vec<String>,
    pub row_key: Option<bool>,
    pub row_bound: bool,
    pub boolean_bound: bool,
    pub bound_position: Option<usize>,
    pub bound_value_position: Option<usize>,
    pub bound_positions: Vec<usize>,
    pub key_positions: Vec<usize>,
    pub key_collations: std::collections::BTreeMap<usize, String>,
    pub key_classes: std::collections::BTreeMap<usize, IndexClass>,
    pub key_calls: Vec<(usize, Expr)>,
    pub references: Vec<Reference>,
    pub unlogged: bool,
    pub reloptions: Vec<(String, String)>,
    pub like: Vec<LikeClause>,
    pub space: Option<String>,
    pub parents: Vec<RelationName>,
    pub serial: Vec<(String, super::sequence::Options)>,
    pub sequences: std::collections::BTreeMap<String, Expr>,
    pub generated: std::collections::BTreeMap<String, Generation>,
    pub primary: Option<String>,
    pub deferred_primary: bool,
    pub on_commit: Option<OnCommit>,
}

#[derive(Clone, Debug)]
pub struct AddEnumValue {
    pub name: RelationName,
    pub label: String,
    pub if_not_exists: bool,
    pub neighbor: Option<(String, bool)>,
}

#[derive(Clone, Debug)]
pub enum EnumChange {
    Rename(String),
    RenameValue(String, String),
    Drop,
}

#[derive(Clone, Debug)]
pub enum CursorCommand {
    Declare(String, Box<Select>, bool),
    Fetch {
        name: String,
        count: usize,
        boundary: bool,
        backward: bool,
        move_only: bool,
    },
    Close(Option<String>),
}

#[derive(Clone, Debug)]
pub enum Materialize {
    Create(Box<Select>, bool, Vec<String>, Option<Box<str>>),
    Refresh { concurrent: bool, data: bool },
    Drop,
}
#[derive(Clone, Debug)]
pub struct Ctas {
    pub method: Option<Box<str>>,
    pub on_commit: Option<OnCommit>,
    pub reloptions: Vec<(String, String)>,
    pub data: bool,
    pub if_not_exists: bool,
    pub explain: bool,
}
impl Ctas {
    pub fn new(data: bool, if_not_exists: bool) -> Self {
        Self {
            data,
            method: None,
            on_commit: None,
            if_not_exists,
            reloptions: Vec::new(),
            explain: false,
        }
    }
}

#[derive(Clone, Debug)]
pub enum SqlPrepared {
    Explain(String, Vec<Expr>),
    Prepare(String, Vec<Type>, Box<Statement>),
    Execute(String, Vec<Expr>, Option<(RelationName, Vec<String>, Ctas)>),
    Deallocate(Option<String>),
}

#[derive(Clone, Debug)]
pub struct TruncateOptions {
    pub restart: bool,
    pub only: Vec<bool>,
    pub cascade: bool,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum InsertStep {
    Field(String),
    Index(Box<Expr>),
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct InsertColumn {
    pub path: Vec<InsertStep>,
    pub name: String,
    pub position: Option<usize>,
}

impl From<String> for InsertColumn {
    fn from(name: String) -> Self {
        Self {
            name,
            path: Vec::new(),
            position: None,
        }
    }
}

#[cfg(test)]
impl From<&str> for InsertColumn {
    fn from(name: &str) -> Self {
        name.to_owned().into()
    }
}

#[derive(Clone, Debug)]
pub enum StorageStrategy {
    Compression(String, bool),
    Plain,
    Main,
    External,
    Extended,
}

#[derive(Clone, Debug)]
pub struct RoutineTarget {
    pub name: RelationName,
    pub inputs: Option<Vec<Type>>,
    pub include_outputs: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutineKind {
    Function,
    Procedure,
    Routine,
}

impl RoutineKind {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Function => "function",
            Self::Procedure => "procedure",
            Self::Routine => "routine",
        }
    }
    pub(super) fn drop_tag(self) -> &'static str {
        match self {
            Self::Function => "DROP FUNCTION",
            Self::Procedure => "DROP PROCEDURE",
            Self::Routine => "DROP ROUTINE",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExplainMode {
    LockRows,
    AnalyzeJson,
    Costs,
    Plan,
    Analyze,
}

#[derive(Clone, Debug)]
pub enum IndexColumnAction {
    Statistics { position: i64, target: i64 },
    SetOptions,
}
#[derive(Clone, Debug)]
pub enum ReindexScope {
    Schema(String),
    Database(Option<String>),
    System(Option<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatisticsKind {
    FieldNull(String, bool),
    Default,
    Mcv,
    Concat,
}

#[derive(Clone, Debug)]
pub enum Statement {
    ReindexScope(ReindexScope, bool),
    InsertCte(Box<Statement>, Vec<String>, Box<Statement>),
    Prepared(Box<SqlPrepared>),
    Cursor(Box<CursorCommand>),
    AddEnumValue(AddEnumValue),
    ChangeEnum(RelationName, EnumChange),
    CreateTablespace(String, String),
    DropTablespace(String),
    SchemaGrant(String, u8, bool),
    GrantSelect(RelationName, Vec<String>, bool, bool, String),
    LoginEvent(login::Command, String),
    ReindexTable(RelationName, bool, bool),
    ReindexIndex(RelationName),
    Rewrite(RelationName, Option<String>),
    HashMaintenance(RelationName, Option<u8>),
    GinOptions(RelationName, Vec<(String, String)>),
    DetachPartition(RelationName, RelationName),
    AttachPartition(RelationName, RelationName, PartitionBound),
    AttachIndex(RelationName, RelationName),
    IndexColumn(RelationName, IndexColumnAction),
    LockTable(RelationName, &'static str, bool),
    Truncate(Vec<RelationName>, Box<TruncateOptions>),
    Checkpoint,
    Vacuum(Option<RelationName>, bool, Option<u16>),
    Analyze(Option<RelationName>),
    Do(String),
    CreateTrigger(String, RelationName, String, TriggerWhen, RelationName),
    Collation(String, Option<super::collation::Locale>),
    WriteRule(
        String,
        RelationName,
        Option<Box<super::engine::rules::Rule>>,
    ),
    DropTrigger(String, RelationName),
    CreateSchema(String),
    Administration(Administration, String),
    Statistics(
        RelationName,
        Option<Box<(RelationName, Vec<String>, StatisticsKind)>>,
    ),
    CreateHashClass(RelationName, Type, RelationName, Option<String>),
    CreateFunction(RelationName, super::routines::Body, bool),
    AggregateDdl(Box<aggregate::Ddl>),
    Call(RelationName, Vec<Expr>, Vec<Option<String>>),
    DropRoutine(RoutineKind, Vec<RoutineTarget>),
    CreateView(RelationName, Select, Vec<String>, bool, ViewOptions),
    DropView(RelationName, bool),
    Materialized(RelationName, Materialize),
    CommentView(RelationName, Option<String>),
    CommentIndex(RelationName, Option<String>),
    CommentConstraint(RelationName, String, Option<String>),
    CommentStatistics(RelationName, Option<String>),
    CreateExtension(String, Option<String>, bool),
    CommentExtension(String, Option<String>),
    CommentRelation(RelationName, Option<String>, Option<String>),
    Setting(super::settings::SettingsCommand),
    Load(String),
    Notify(super::notify::Command),
    Begin(Isolation, bool, &'static str),
    Savepoint(String),
    Release(String),
    RollbackTo(String),
    Commit,
    PrepareTransaction,
    Rollback,
    Empty,
    LockRows(Box<Select>),
    Select(Select),
    Explain(Select, bool, ExplainMode),
    ExplainInsert(Box<Statement>, bool),
    Create(
        RelationName,
        Vec<ColumnDefinition>,
        Vec<CheckDefinition>,
        Box<CreateOptions>,
    ),
    CreateAs(
        RelationName,
        Vec<String>,
        Box<Select>,
        Ctas,
        Vec<(Type, Value)>,
    ),
    NullConstraint(RelationName, String, Option<String>),
    SetPersistence(RelationName, bool),
    ClusterMark(RelationName, Option<String>),
    ReplicaIdentity(RelationName, super::engine::replica::Identity),
    AlterNotNull(RelationName, String, bool, bool),
    AlterDefault(RelationName, String, Option<Expr>),
    AddCheck(RelationName, Option<String>, String, bool),
    AddPrimaryKey(RelationName, Option<String>, Vec<String>, bool),
    AddKey(RelationName, Box<TableKey>),
    AddForeignKey(
        RelationName,
        Option<String>,
        String,
        RelationName,
        Option<String>,
        DeleteAction,
    ),
    CreateIndex(
        Option<String>,
        RelationName,
        Vec<String>,
        IndexKind,
        bool,
        bool,
    ),
    DropIndex(Vec<RelationName>, bool),
    DropConstraint(RelationName, Vec<String>),
    CatalogOptions(Box<(Expr, Expr)>),
    DatabaseAcl(Box<(Expr, Expr)>),
    ColumnStorage(RelationName, String, StorageStrategy),
    SetAccessMethod(RelationName, Vec<Option<String>>, bool),
    StorageOptions(RelationName, Vec<(String, String)>, bool),
    ChangeColumn(
        RelationName,
        Vec<String>,
        Option<(Type, Option<Box<Expr>>)>,
        bool,
        Option<Box<(String, Type)>>,
    ),
    AlterSequenceOwner(RelationName, Option<(RelationName, String)>),
    CreateSequence(RelationName, super::sequence::Options),
    CastDdl(Box<super::base::Ddl>),
    CreateEnum(RelationName, Vec<String>),
    CreateRange(RelationName, RangeSpec),
    Mutation(
        RelationName,
        Option<Vec<(String, Expr)>>,
        Option<Expr>,
        Box<MutationScope>,
        Vec<Select>,
    ),
    InsertSelect(
        RelationName,
        Option<Vec<InsertColumn>>,
        Box<Select>,
        Vec<InsertReturn>,
        Option<Box<Conflict>>,
    ),
    Insert(
        RelationName,
        Option<Vec<InsertColumn>>,
        Vec<Vec<Expr>>,
        Vec<InsertReturn>,
        Option<Box<Conflict>>,
        Vec<Select>,
    ),
    UnresolvedDrop(Box<SqlError>),
    ConditionalDrop(Box<Statement>, &'static str),
    Drop(Vec<RelationName>, bool, bool),
    DropSequence(RelationName),
    CopyFrom(
        RelationName,
        Option<Vec<String>>,
        Option<String>,
        Box<CopyOptions>,
    ),
}

// The outer option marks NOT NULL; its inner option holds an explicit name.
pub type ColumnDefinition = (String, Type, Option<Option<String>>, Option<Expr>);
type Assignments = Vec<(String, Expr)>;
#[derive(Clone, Debug)]
enum TokenKind {
    Parameter(usize),
    Word(String),
    Quoted(String),
    String(String),
    Number(String),
    Decimal(String),
    Symbol(String),
}
#[derive(Clone, Debug)]
struct Token {
    kind: TokenKind,
    position: usize,
    // Exclusive character offset in the original SQL, before normalization.
    end: usize,
}

fn tokenize(sql: &str) -> Result<Vec<Token>> {
    tokenize_mode(sql, false, None)
}

pub(super) fn scan_legacy(sql: &str, warnings: &mut Vec<SqlError>) -> Result<()> {
    tokenize_mode(sql, true, Some(warnings)).map(drop)
}

fn tokenize_mode(
    sql: &str,
    legacy: bool,
    mut warnings: Option<&mut Vec<SqlError>>,
) -> Result<Vec<Token>> {
    let chars: Vec<char> = sql.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    let mut byte_offset = 0;
    let mut previous_i = 0;
    let mut has_unicode = false;
    while i < chars.len() {
        byte_offset += chars[previous_i..i]
            .iter()
            .map(|c| c.len_utf8())
            .sum::<usize>();
        previous_i = i;
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        if chars[i..].starts_with(&['-', '-']) {
            while i < chars.len() && !matches!(chars[i], '\n' | '\r') {
                i += 1;
            }
            continue;
        }
        if chars[i..].starts_with(&['/', '*']) {
            let mut depth = 1;
            i += 2;
            while i < chars.len() && depth > 0 {
                if chars[i..].starts_with(&['/', '*']) {
                    depth += 1;
                    i += 2;
                } else if chars[i..].starts_with(&['*', '/']) {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if depth != 0 {
                return Err(SqlError::new("42601", "unterminated comment"));
            }
            continue;
        }
        let position = i + 1;
        if escape::unicode_prefix(&chars[i..]) {
            if legacy && chars[i + 2] == '\'' {
                return Err(SqlError::new("0A000", "unsafe use of string constant with Unicode escapes")
                    .detail(r#"String constants with Unicode escapes cannot be used when "standard_conforming_strings" is off."#)
                    .at(position));
            }
            has_unicode = true;
            i += 2;
        }
        let kind = if matches!(chars[i], 'e' | 'E') && chars.get(i + 1) == Some(&'\'') {
            i += 2;
            TokenKind::String(escape::parse(&chars, &mut i)?)
        } else if legacy
            && chars[i] == '\''
            && !matches!(tokens.last(), Some(Token {
            kind: TokenKind::Word(w), end, ..
        }) if *end == i && matches!(w.as_str(),"b"|"x"))
        {
            i += 1;
            TokenKind::String(escape::decode(
                &chars,
                &mut i,
                position - 1,
                warnings.as_deref_mut(),
            )?)
        } else if chars[i] == '\'' || chars[i] == '"' {
            let quote = chars[i];
            i += 1;
            let mut value = String::new();
            loop {
                if i == chars.len() {
                    let reason = if quote == '"' {
                        "unterminated quoted identifier"
                    } else {
                        "unterminated quoted string"
                    };
                    return Err(escape::syntax(reason, &chars[position - 1..], position - 1));
                }
                if chars[i] == quote {
                    i += 1;
                    if i < chars.len() && chars[i] == quote {
                        value.push(quote);
                        i += 1;
                    } else if quote == '\'' && escape::continuation(&chars, &mut i) {
                        continue;
                    } else {
                        break;
                    }
                } else {
                    value.push(chars[i]);
                    i += 1;
                }
            }
            if quote == '\'' {
                TokenKind::String(value)
            } else if value.is_empty() {
                return Err(escape::syntax(
                    "zero-length delimited identifier",
                    &chars[position - 1..i],
                    position - 1,
                ));
            } else {
                TokenKind::Quoted(value)
            }
        } else if let Some((body, consumed)) = dollar_string(&sql[byte_offset..], position)? {
            i += consumed;
            TokenKind::String(body)
        } else if chars[i] == '$' && chars.get(i + 1).is_some_and(char::is_ascii_digit) {
            i += 1;
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if chars.get(i).is_some_and(|c| c.is_alphabetic() || *c == '_') {
                return Err(number::junk(&chars, start - 1, i, "parameter"));
            }
            let number: String = chars[start..i].iter().collect();
            let index = number.parse::<i32>().map_err(|_| {
                SqlError::new(
                    "42601",
                    format!("parameter number too large at or near \"${number}\""),
                )
                .at(position)
            })? as usize;
            if index > super::parameters::MAX_PARAMETERS {
                return Err(SqlError::new("54000", "parameter index limit exceeded").at(position));
            }
            TokenKind::Parameter(index)
        } else if chars[i] == '0'
            && matches!(chars.get(i + 1), Some('x' | 'X' | 'o' | 'O' | 'b' | 'B'))
        {
            TokenKind::Number(number::radix(&chars, &mut i)?)
        } else if chars[i].is_ascii_digit()
            || chars[i] == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit)
        {
            // SQL digit separators occur only between decimal digits.
            let digits = |i: &mut usize| {
                while chars.get(*i).is_some_and(char::is_ascii_digit) {
                    *i += 1;
                    if chars.get(*i) == Some(&'_')
                        && chars.get(*i + 1).is_some_and(char::is_ascii_digit)
                    {
                        *i += 1;
                    }
                }
            };
            let start = i;
            digits(&mut i);
            let mut decimal = false;
            if chars.get(i) == Some(&'.') && chars.get(i + 1) != Some(&'.') {
                decimal = true;
                i += 1;
                digits(&mut i);
            }
            if matches!(chars.get(i), Some('e' | 'E')) {
                decimal = true;
                i += 1;
                if matches!(chars.get(i), Some('+' | '-')) {
                    i += 1;
                }
                let exponent = i;
                digits(&mut i);
                if exponent == i {
                    let token = if matches!(chars[i - 1], '+' | '-') {
                        &chars[..i]
                    } else {
                        &chars[..]
                    };
                    return Err(number::junk(token, start, i, "numeric literal"));
                }
            }
            if chars.get(i).is_some_and(|c| c.is_alphabetic() || *c == '_') {
                return Err(number::junk(&chars, start, i, "numeric literal"));
            }
            let value = chars[start..i].iter().filter(|c| **c != '_').collect();
            if decimal {
                TokenKind::Decimal(value)
            } else {
                TokenKind::Number(value)
            }
        } else if chars[i].is_alphabetic() || chars[i] == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || ['_', '$'].contains(&chars[i]))
            {
                i += 1;
            }
            TokenKind::Word(chars[start..i].iter().collect::<String>().to_lowercase())
        } else {
            let mut symbol = chars[i].to_string();
            i += 1;
            if symbol == "&" && chars.get(i..i + 2) == Some(&['<', '|']) {
                symbol.push_str("<|");
                i += 2;
            } else if symbol == "|" && chars.get(i..i + 2) == Some(&['&', '>']) {
                symbol.push_str("&>");
                i += 2;
            } else if symbol == "|" && chars.get(i..i + 2) == Some(&['>', '>']) {
                symbol.push_str(">>");
                i += 2;
            } else if symbol == "<" && chars.get(i..i + 2) == Some(&['<', '|']) {
                symbol.push_str("<|");
                i += 2;
            } else if symbol == ">" && chars.get(i..i + 2) == Some(&['>', '=']) {
                symbol.push_str(">=");
                i += 2;
            } else if symbol == "<" && chars.get(i..i + 2) == Some(&['<', '=']) {
                symbol.push_str("<=");
                i += 2;
            } else if symbol == "-" && chars.get(i..i + 2) == Some(&['|', '-']) {
                symbol.push_str("|-");
                i += 2;
            } else if symbol == "<" && chars.get(i..i + 2) == Some(&['-', '>']) {
                symbol.push_str("->");
                i += 2;
            } else if i < chars.len()
                && [
                    "..", "::", "<=", ">=", "<<", ">>", "<>", "!=", "->", "@@", "@>", "<@", "||",
                    "~~", "!~", "~=", "&&", "&<", "&>", "^+", "^-",
                ]
                .contains(&format!("{symbol}{}", chars[i]).as_str())
            {
                symbol.push(chars[i]);
                i += 1;
            }
            if matches!(symbol.as_str(), "|" | "||") && chars.get(i) == Some(&'/') {
                symbol.push('/');
                i += 1;
            }
            if matches!(symbol.as_str(), "~" | "!~") && chars.get(i) == Some(&'*') {
                symbol.push('*');
                i += 1;
            }
            if symbol == "->" && chars.get(i) == Some(&'>') {
                symbol.push('>');
                i += 1;
            }
            TokenKind::Symbol(symbol)
        };
        tokens.push(Token {
            kind,
            position,
            end: i,
        });
        if tokens.len() > 10000 {
            return Err(SqlError::new("54000", "too many SQL tokens"));
        }
    }
    if has_unicode {
        escape::decode_tokens(&chars, tokens)
    } else {
        Ok(tokens)
    }
}

fn dollar_string(input: &str, position: usize) -> Result<Option<(String, usize)>> {
    if !input.starts_with('$') {
        return Ok(None);
    }
    let mut delimiter_end = None;
    for (offset, c) in input[1..].char_indices() {
        if c == '$' {
            delimiter_end = Some(offset + 2);
            break;
        }
        // PostgreSQL's scanner accepts any high-bit byte in an identifier tag.
        if !(c == '_'
            || c.is_ascii_alphabetic()
            || !c.is_ascii()
            || offset > 0 && c.is_ascii_digit())
        {
            return Ok(None);
        }
    }
    let Some(end) = delimiter_end else {
        return Ok(None);
    };
    let delimiter = &input[..end];
    let remainder = &input[end..];
    let Some(close) = remainder.find(delimiter) else {
        return Err(SqlError::new("42601", "unterminated dollar-quoted string").at(position));
    };
    let consumed = input[..end + close + end].chars().count();
    Ok(Some((remainder[..close].to_owned(), consumed)))
}

#[cfg(test)]
mod dollar_tests {
    use super::*;

    #[test]
    fn bodies_are_opaque_and_tags_are_exact() {
        for tag in ["", "a", "_9", "é", "。", "Case"] {
            let body = "BEGIN; '$1' \"quoted\" -- /* comment */ \\n\n$other$x$other$; END";
            let sql = format!("${tag}${body}${tag}$");
            let tokens = tokenize(&sql).unwrap();
            assert_eq!(tokens.len(), 1);
            assert!(matches!(&tokens[0].kind, TokenKind::String(s) if s == body));
        }
        assert!(matches!(&tokenize("$a$x$A$y$a$").unwrap()[0].kind,
            TokenKind::String(s) if s == "x$A$y"));
        assert!(matches!(&tokenize("name$tag$").unwrap()[0].kind,
            TokenKind::Word(s) if s == "name$tag$"));
    }

    #[test]
    fn unicode_offsets_and_parameters_survive() {
        let tokens = tokenize("/*é*/ $$。$$ $1").unwrap();
        assert_eq!(tokens[0].position, 7);
        assert_eq!(tokens[1].position, 13);
        assert!(matches!(tokens[1].kind, TokenKind::Parameter(1)));
        let err = tokenize("/*é*/ $tag$unclosed").unwrap_err();
        assert_eq!(err.code, "42601");
        assert_eq!(err.position, Some(7));
        for sql in ["SELECT $1bad", "SELECT $0tag$x$0tag$", "SELECT $a$x$A$"] {
            assert_eq!(parse(sql).unwrap_err().code, "42601");
        }
    }

    #[test]
    fn long_delimiters_and_many_false_closers() {
        let tag = "a".repeat(1000);
        let body = "$almost$".repeat(10000);
        let sql = format!("${tag}${body}${tag}$");
        assert!(matches!(&tokenize(&sql).unwrap()[0].kind,
            TokenKind::String(s) if s == &body));
    }
}

#[derive(Clone, Debug)]
pub struct RangeSpec {
    pub companion: Option<RelationName>,
    pub definition: super::ranges::Definition,
    pub difference: Option<RelationName>,
}

struct Parser<'a> {
    warnings: Vec<SqlError>,
    search_path: super::SearchPath,
    enums: Option<&'a super::enums::Registry>,
    source: Vec<char>,
    tokens: Vec<Token>,
    cursor: usize,
    depth: usize,
    subquery_count: usize,
    subquery_depth: usize,
    allow_row_cast: bool,
    memberships: Option<Vec<Select>>,
}
impl Parser<'_> {
    fn is(&self, value: &str) -> bool {
        self.tokens.get(self.cursor).is_some_and(|t| match &t.kind {
            TokenKind::Word(s) | TokenKind::Symbol(s) => s == value,
            _ => false,
        })
    }
    fn eat(&mut self, value: &str) -> bool {
        if self.is(value) {
            self.cursor += 1;
            true
        } else {
            false
        }
    }
    fn fail(&self, message: &str) -> SqlError {
        SqlError::new("42601", message).at(self.tokens.get(self.cursor).map_or(1, |t| t.position))
    }
    fn syntax_at(&self, index: usize) -> SqlError {
        let Some(token) = self.tokens.get(index) else {
            return SqlError::new("42601", "syntax error at end of input")
                .at(self.source.len() + 1);
        };
        let text: String = self.source[token.position - 1..token.end].iter().collect();
        SqlError::new("42601", format!(r#"syntax error at or near "{text}""#)).at(token.position)
    }
    fn syntax(&self) -> SqlError {
        self.syntax_at(self.cursor)
    }
    fn expect(&mut self, value: &str) -> Result<()> {
        if self.eat(value) {
            Ok(())
        } else {
            Err(self.syntax())
        }
    }
    fn string_literal(&mut self) -> Result<String> {
        let Some(Token {
            kind: TokenKind::String(label),
            ..
        }) = self.tokens.get(self.cursor)
        else {
            return Err(self.fail("expected string literal"));
        };
        self.cursor += 1;
        Ok(label.clone())
    }
    fn at_identifier(&self) -> bool {
        matches!(
            self.tokens.get(self.cursor).map(|t| &t.kind),
            Some(TokenKind::Word(_) | TokenKind::Quoted(_))
        )
    }
    fn identifier(&mut self) -> Result<String> {
        match self.tokens.get(self.cursor).map(|t| &t.kind) {
            Some(TokenKind::Word(value) | TokenKind::Quoted(value)) => {
                if value.starts_with('\u{1f}') {
                    return Err(self.fail("reserved internal relation name"));
                }
                let value = value.clone();
                self.cursor += 1;
                Ok(value)
            }
            _ => Err(self.syntax()),
        }
    }
    fn interval_precision(&mut self) -> Result<i32> {
        if !self.eat("(") {
            return Ok(0xffff);
        }
        let Some(TokenKind::Number(n)) = self.tokens.get(self.cursor).map(|t| &t.kind) else {
            return Err(self.fail("expected interval precision"));
        };
        let p = n
            .parse::<i32>()
            .ok()
            .filter(|p| (0..=6).contains(p))
            .ok_or_else(|| {
                SqlError::new("0A000", "interval precision outside 0..6 is not supported")
            })?;
        self.cursor += 1;
        self.expect(")")?;
        Ok(p)
    }

    fn interval_type(&mut self, leading_precision: i32) -> Result<Type> {
        let mask = if self.eat("year") {
            if self.eat("to") {
                self.expect("month")?;
                0x0006
            } else {
                0x0004
            }
        } else if self.eat("month") {
            0x0002
        } else if self.eat("day") {
            if !self.eat("to") {
                0x0008
            } else if self.eat("hour") {
                0x0408
            } else if self.eat("minute") {
                0x0c08
            } else {
                self.expect("second")?;
                0x1c08
            }
        } else if self.eat("hour") {
            if !self.eat("to") {
                0x0400
            } else if self.eat("minute") {
                0x0c00
            } else {
                self.expect("second")?;
                0x1c00
            }
        } else if self.eat("minute") {
            if self.eat("to") {
                self.expect("second")?;
                0x1800
            } else {
                0x0800
            }
        } else if self.eat("second") {
            0x1000
        } else {
            0x7fff
        };
        if leading_precision != 0xffff && mask != 0x7fff {
            return Err(self.fail("interval precision specified before field qualifier"));
        }
        let precision = if mask != 0x7fff && mask & 0x1000 != 0 {
            self.interval_precision()?
        } else {
            leading_precision
        };
        if mask == 0x7fff && precision == 0xffff {
            Ok(super::clock_types::INTERVAL)
        } else {
            Ok(Type::IntervalModified((mask << 16) | precision))
        }
    }

    fn datatype(&mut self) -> Result<Type> {
        let scalar = self.scalar_datatype()?;
        if !self.is("[") {
            return Ok(scalar);
        }
        let element = match scalar {
            Type::Enum(oid) => self.enums.and_then(|r| r.array_element(oid)),
            _ => super::array::Element::resolve(scalar, self.enums),
        }
        .ok_or_else(|| {
            SqlError::new(
                "0A000",
                format!("arrays of {} are not supported", scalar.display_name()),
            )
        })?;
        while self.eat("[") {
            if matches!(
                self.tokens.get(self.cursor).map(|token| &token.kind),
                Some(TokenKind::Number(_))
            ) {
                return Err(SqlError::new(
                    "0A000",
                    "array type dimension declarations are not supported",
                ));
            }
            self.expect("]")?;
        }
        Ok(Type::Array(element))
    }
    fn cast_expression(&mut self, position: usize) -> Result<ExprKind> {
        let value = self.expr(0)?;
        self.expect("as")?;
        let (ty, label) = self.cast_datatype()?;
        self.expect(")")?;
        Ok(ExprKind::Cast(
            Box::new(value),
            ty,
            Some(position),
            Some(label),
        ))
    }

    fn case_expression(&mut self, position: usize) -> Result<ExprKind> {
        let test = if self.is("when") {
            None
        } else {
            Some(Box::new(self.expr(0)?))
        };
        let mut branches = Vec::new();
        loop {
            self.expect("when")?;
            let condition = self.expr(0)?;
            self.expect("then")?;
            let result = self.expr(0)?;
            branches.push((condition, result));
            if !self.is("when") {
                break;
            }
        }
        let fallback = if self.eat("else") {
            self.expr(0)?
        } else {
            Expr {
                kind: ExprKind::Literal(Value::Null, Type::Unknown),
                position,
            }
        };
        self.expect("end")?;
        if let Some(pos) = test
            .as_deref()
            .into_iter()
            .chain(branches.iter().flat_map(|(c, v)| [c, v]))
            .chain([&fallback])
            .rev()
            .find_map(Expr::set_position)
        {
            return Err(Expr::set_error(
                "set-returning functions are not allowed in CASE",
                pos,
            ));
        }
        Ok(ExprKind::Case(branches, Box::new(fallback), test))
    }

    fn cast_datatype(&mut self) -> Result<(Type, String)> {
        let start = self.cursor;
        let ty = self.argument_type(self.allow_row_cast, false)?;
        let name_position = if matches!(self.tokens.get(start + 1).map(|token| &token.kind), Some(TokenKind::Symbol(symbol)) if symbol==".")
        {
            start + 2
        } else {
            start
        };
        let internal_name = matches!(self.tokens.get(name_position).map(|token| &token.kind),
            Some(TokenKind::Word(name) | TokenKind::Quoted(name)) if name.starts_with('_'));
        let label = match ty {
            Type::Base(_)
            | Type::Enum(_)
            | Type::Domain(
                super::domains::Domain::UserEnum(..)
                | super::domains::Domain::UserComposite(..)
                | super::domains::Domain::UserVarchar(_)
                | super::domains::Domain::UserText(_)
                | super::domains::Domain::UserInt4(_)
                | super::domains::Domain::UserInt4Range(_)
                | super::domains::Domain::UserInt4MultiRange(_)
                | super::domains::Domain::UserTsVector(_)
                | super::domains::Domain::UserUuid(_)
                | super::domains::Domain::UserIntArray(_),
            )
            | Type::Range(super::ranges::Kind::User(..))
            | Type::MultiRange(
                super::ranges::multirange::MultiKind::Text(_)
                | super::ranges::multirange::MultiKind::User(..),
            ) => match &self.tokens[self.cursor - 1].kind {
                TokenKind::Word(name) | TokenKind::Quoted(name) => name.clone(),
                _ => unreachable!("user datatype ends with its identifier"),
            },
            Type::Array(super::array::Element::Composite(oid, _)) if !internal_name => {
                self.enums.unwrap().definitions[&oid].name.clone()
            }
            Type::Array(super::array::Element::Enum(oid, _)) if !internal_name => self
                .enums
                .and_then(|r| r.definition(oid))
                .expect("resolved enum")
                .name
                .clone(),
            Type::Array(super::array::Element::UserMultiRange(kind, _)) if !internal_name => {
                self.enums.unwrap().definitions[&(kind.range().oid() as u32)].companion_name()
            }
            Type::Array(element) if !internal_name => element.ty().name().into(),
            _ => ty.name().into(),
        };
        Ok((ty, label))
    }
    fn named_datatype(&self, schema: Option<&str>, name: &str, quoted: bool) -> Result<Type> {
        if schema == Some("information_schema") {
            for domain in super::domains::ALL {
                if domain.name() == name {
                    return Ok(Type::Domain(domain));
                }
                if domain.array_name() == name {
                    return Ok(Type::Array(super::array::Element::Domain(domain)));
                }
            }
            return Err(SqlError::new(
                "42704",
                format!("type information_schema.{name} does not exist"),
            ));
        }
        if self.search_path.public_visible(schema)
            && let Some((_, oid)) = self.enums.and_then(|types| types.base.row_types.get(name))
        {
            return Ok(Type::Composite(*oid));
        }
        if name == "vector" && self.search_path.public_visible(schema) {
            if let Some(installation) = self
                .enums
                .and_then(|registry| registry.vector.installation())
            {
                return Ok(Type::Vector(super::vector_type::VectorType {
                    oid: installation.vector_oid,
                    dimensions: None,
                }));
            }
        }
        if name == "hstore" && self.search_path.public_visible(schema) {
            if let Some(oid) = self.enums.and_then(|registry| registry.hstore_oid()) {
                return Ok(Type::Hstore(oid));
            }
        }
        if let Some(schema) = schema.filter(|s| !matches!(*s, "public" | "pg_catalog")) {
            if let Some(types) = self.enums {
                if types.denied_schemas.contains(schema) {
                    return Err(SqlError::new(
                        "42501",
                        format!("permission denied for schema {schema}"),
                    ));
                }
                if let Some(id) = types.resolve(Some(schema), name) {
                    return Ok(types.domain(id).map_or(Type::Composite(id), Type::Domain));
                }
                if let Some(element) = types.definitions.iter().find_map(|(&oid, def)| {
                    (def.array_schema().map(String::as_str) == Some(schema)
                        && def.array_name() == name)
                        .then(|| types.array_element(oid))?
                }) {
                    return Ok(Type::Array(element));
                }
                if let Some(kind) = types.multirange_in(Some(schema), name) {
                    return Ok(Type::MultiRange(kind));
                }
            }
            return Err(SqlError::new(
                "3F000",
                format!("schema \"{schema}\" does not exist"),
            ));
        }
        if name == "halfvec" && self.search_path.public_visible(schema) {
            if let Some(oid) = self
                .enums
                .and_then(|r| r.vector.type_oid(super::vector_catalog::Kind::Half))
            {
                return Ok(Type::Halfvec(super::halfvec_type::HalfvecType {
                    oid,
                    dimensions: None,
                }));
            }
        }
        if name.starts_with('_') && self.search_path.public_visible(schema) {
            if let Some(element) = self.enums.and_then(|r| {
                r.definitions.iter().find_map(|(&oid, def)| {
                    if def.array_schema().is_none() && def.array_name() == name {
                        r.array_element(oid)
                    } else {
                        None
                    }
                })
            }) {
                return Ok(Type::Array(element));
            }
        }
        let internal_char = name == "char" && (quoted || schema == Some("pg_catalog"));
        let builtin = if internal_char {
            Ok(Type::Char)
        } else {
            Type::named(name)
        };
        if schema.is_none() {
            if let Ok(ty) = builtin {
                return Ok(ty);
            }
        } else if schema == Some("pg_catalog") {
            if let Ok(ty) = builtin {
                if ty.name() == name {
                    return Ok(ty);
                }
            }
        }
        if let Some(kind) = self
            .enums
            .filter(|_| self.search_path.public_visible(schema))
            .and_then(|r| r.multirange_named(name))
        {
            return Ok(Type::MultiRange(kind));
        }
        if let Some(oid) = self
            .enums
            .filter(|_| self.search_path.public_visible(schema))
            .and_then(|enums| enums.resolve(schema, name))
        {
            if self
                .enums
                .is_some_and(|r| r.base.composites.contains_key(&oid))
            {
                return Ok(Type::Composite(oid));
            }
            if self.enums.is_some_and(|r| r.base.types.contains_key(&oid)) {
                return Ok(Type::Base(oid));
            }
            if let Some(domain) = self.enums.and_then(|r| r.domain(oid)) {
                return Ok(Type::Domain(domain));
            }
            return Ok(self
                .enums
                .and_then(|r| r.range(oid))
                .map_or(Type::Enum(oid), Type::Range));
        }
        if self.search_path.public_visible(schema)
            && let Some((_, ty)) = self.enums.and_then(|types| types.base.row_types.get(name))
        {
            return Ok(Type::Composite(*ty));
        }
        let name = schema.map_or_else(|| name.to_owned(), |schema| format!("{schema}.{name}"));
        Err(SqlError::new(
            "42704",
            format!("type \"{name}\" does not exist"),
        ))
    }
    fn numeric_modifier(&mut self) -> Result<Type> {
        let mut modifiers = Vec::new();
        loop {
            let negative = self.eat("-");
            if !negative {
                self.eat("+");
            }
            let token = self
                .tokens
                .get(self.cursor)
                .cloned()
                .ok_or_else(|| self.fail("expected numeric type modifier"))?;
            let TokenKind::Number(value) = token.kind else {
                return Err(self.fail("expected numeric type modifier"));
            };
            self.cursor += 1;
            let signed = format!("{}{value}", if negative { "-" } else { "" });
            modifiers.push(
                signed
                    .parse::<i32>()
                    .map_err(|_| self.fail("numeric type modifier must be a signed integer"))?,
            );
            if !self.eat(",") {
                break;
            }
        }
        self.expect(")")?;
        let (precision, scale) = match modifiers.as_slice() {
            [precision] => (*precision, 0),
            [precision, scale] => (*precision, *scale),
            _ => return Err(SqlError::new("22023", "invalid NUMERIC type modifier")),
        };
        super::numeric::modifier(precision, scale)
    }
    fn scalar_datatype(&mut self) -> Result<Type> {
        let type_position = self
            .tokens
            .get(self.cursor)
            .map_or(1, |token| token.position);
        let quoted = matches!(
            self.tokens.get(self.cursor).map(|t| &t.kind),
            Some(TokenKind::Quoted(_))
        );
        let first = self.identifier()?;
        let (schema, mut name, quoted) = if self.eat(".") {
            let quoted = matches!(
                self.tokens.get(self.cursor).map(|t| &t.kind),
                Some(TokenKind::Quoted(_))
            );
            (Some(first), self.identifier()?, quoted)
        } else {
            (None, first, quoted)
        };
        if self.is(".") {
            return Err(SqlError::new(
                "0A000",
                "database-qualified type names are not supported",
            ));
        }
        if schema.is_none() && !quoted {
            if name == "bit" && self.eat("varying") {
                name = "varbit".into();
            } else if name == "float" {
                name = "float8".into();
            } else if name == "double" {
                self.expect("precision")?;
                name = "float8".into();
            } else if name == "character" || name == "char" {
                if !self.eat("varying") {
                    return self
                        .character_length(type_position, true)
                        .map(|n| Type::Character(n.unwrap_or(1)));
                }
                name = "varchar".into();
            }
        }
        let ty = self.named_datatype(schema.as_deref(), &name, quoted)?;
        if ty == super::clock_types::INTERVAL {
            let precision = self.interval_precision()?;
            return self.interval_type(precision);
        }
        if matches!(ty, Type::Halfvec(_) | Type::Vector(_)) && self.eat("(") {
            let mut modifiers = Vec::new();
            loop {
                let negative = self.eat("-");
                if !negative {
                    self.eat("+");
                }
                let token =
                    self.tokens.get(self.cursor).cloned().ok_or_else(|| {
                        self.fail(&format!("expected {} type modifier", ty.name()))
                    })?;
                let TokenKind::Number(value) = token.kind else {
                    return Err(self.fail(&format!("expected {} type modifier", ty.name())));
                };
                self.cursor += 1;
                let signed = format!("{}{value}", if negative { "-" } else { "" });
                let modifier = signed.parse::<i32>().map_err(|_| {
                    SqlError::new(
                        "22003",
                        format!("value \"{signed}\" is out of range for type integer"),
                    )
                })?;
                modifiers.push(modifier);
                if !self.eat(",") {
                    break;
                }
            }
            self.expect(")")?;
            let [dimension] = modifiers.as_slice() else {
                return Err(SqlError::new("22023", "invalid type modifier"));
            };
            if *dimension < 1 {
                return Err(SqlError::new(
                    "22023",
                    format!("dimensions for type {} must be at least 1", ty.name()),
                ));
            }
            if *dimension > 16000 {
                return Err(SqlError::new(
                    "22023",
                    format!("dimensions for type {} cannot exceed 16000", ty.name()),
                ));
            }
            let dimensions = Some(*dimension as u16);
            return Ok(match ty {
                Type::Halfvec(identity) => Type::Halfvec(identity.with_dimensions(dimensions)),
                Type::Vector(identity) => Type::Vector(identity.with_dimensions(dimensions)),
                _ => unreachable!("checked dimensioned type"),
            });
        }
        if matches!(
            ty,
            Type::Enum(_)
                | Type::Range(super::ranges::Kind::User(..))
                | Type::MultiRange(
                    super::ranges::multirange::MultiKind::Text(_)
                        | super::ranges::multirange::MultiKind::User(..)
                )
        ) && self.is("(")
        {
            return Err(SqlError::new(
                "0A000",
                "user type modifiers are not supported",
            ));
        }
        if ty == Type::Numeric && self.eat("(") {
            return self.numeric_modifier();
        }
        if matches!(
            ty,
            Type::Timestamp(_)
                | Type::Timestamptz(_)
                | Type::Timetz(_)
                | Type::Scalar(super::discovery::Kind::Time)
        ) {
            let precision = if self.eat("(") {
                let token = self
                    .tokens
                    .get(self.cursor)
                    .cloned()
                    .ok_or_else(|| self.fail("expected precision"))?;
                let TokenKind::Number(value) = token.kind else {
                    return Err(self.fail("expected precision"));
                };
                self.cursor += 1;
                self.expect(")")?;
                let precision = value
                    .parse::<u8>()
                    .ok()
                    .filter(|&p| p <= 6)
                    .ok_or_else(|| {
                        let kind = if matches!(
                            ty,
                            Type::Scalar(super::discovery::Kind::Time) | Type::Timetz(_)
                        ) {
                            "time"
                        } else {
                            "timestamp"
                        };
                        SqlError::new(
                            "0A000",
                            format!("{kind} precision outside 0..6 is not supported"),
                        )
                    })?;
                Some(precision)
            } else {
                None
            };
            let mut with_timezone = matches!(ty, Type::Timestamptz(_) | Type::Timetz(_));
            if self.eat("without") {
                self.expect("time")?;
                self.expect("zone")?;
                if with_timezone {
                    return Err(
                        self.fail(&format!("{} cannot specify WITHOUT TIME ZONE", ty.name()))
                    );
                }
            } else if self.eat("with") {
                self.expect("time")?;
                self.expect("zone")?;
                with_timezone = true;
            }
            if matches!(
                ty,
                Type::Scalar(super::discovery::Kind::Time) | Type::Timetz(_)
            ) {
                if with_timezone {
                    return Ok(Type::Timetz(precision));
                }
                return Ok(precision.map_or(ty, Type::TimeModified));
            }
            return Ok(if with_timezone {
                Type::Timestamptz(precision)
            } else {
                Type::Timestamp(precision)
            });
        }
        if ty.is_bits() {
            let n = if self.eat("(") {
                let Some(TokenKind::Number(n)) = self.tokens.get(self.cursor).map(|t| &t.kind)
                else {
                    return Err(self.fail("expected bit length"));
                };
                let n = n
                    .parse::<u32>()
                    .map_err(|_| SqlError::new("22023", "invalid bit length"))?;
                self.cursor += 1;
                self.expect(")")?;
                if n == 0 {
                    return Err(SqlError::new("22023", "bit length must be at least 1"));
                }
                if n > super::bits::MAX {
                    return Err(SqlError::new("54000", "bit string too long"));
                }
                Some(n)
            } else {
                (schema.is_none() && !quoted && name == "bit").then_some(1)
            };
            return Ok(if name == "bit" {
                Type::Bit(n)
            } else {
                Type::Varbit(n)
            });
        }
        if matches!(
            ty,
            Type::Varchar(_) | Type::Scalar(super::discovery::Kind::Bpchar)
        ) {
            let fixed = matches!(ty, Type::Scalar(_));
            if let Some(length) = self.character_length(type_position, fixed)? {
                return Ok(if fixed {
                    Type::Character(length)
                } else {
                    Type::Varchar(Some(length))
                });
            }
        }
        Ok(ty)
    }

    fn character_length(&mut self, type_position: usize, fixed: bool) -> Result<Option<u32>> {
        let name = if fixed { "char" } else { "varchar" };
        if self.eat("(") {
            if self.is("-") {
                return Err(SqlError::new("42601", "syntax error at or near \"-\"")
                    .at(self.tokens[self.cursor].position));
            }
            let token = self
                .tokens
                .get(self.cursor)
                .cloned()
                .ok_or_else(|| self.fail("expected type modifier"))?;
            let TokenKind::Number(value) = token.kind else {
                return Err(self.fail("expected type modifier"));
            };
            self.cursor += 1;
            self.expect(")")?;
            let length: u32 = value.parse().map_err(|_| {
                SqlError::new("22023", "invalid character varying length").at(token.position)
            })?;
            if length == 0 {
                return Err(SqlError::new(
                    "22023",
                    format!("length for type {name} must be at least 1"),
                )
                .at(type_position));
            }
            if length > super::varchar::MAX_LENGTH {
                return Err(SqlError::new(
                    "22023",
                    format!(
                        "length for type {name} cannot exceed {}",
                        super::varchar::MAX_LENGTH
                    ),
                )
                .at(type_position));
            }
            return Ok(Some(length));
        }
        Ok(None)
    }
    fn expr(&mut self, minimum: u8) -> Result<Expr> {
        self.depth += 1;
        if self.depth > 64 {
            return Err(SqlError::new("54000", "expression nesting limit exceeded"));
        }
        let left = self.expression_atom()?;
        let result = self.expression_tail(left, minimum);
        self.depth -= 1;
        result
    }

    fn quoted_expression(&mut self, s: String) -> Result<ExprKind> {
        Ok(
            if matches!(
                self.tokens.get(self.cursor).map(|t| &t.kind),
                Some(TokenKind::String(_))
            ) {
                let ty = self.named_datatype(None, &s, true)?;
                let value = self.expr(11)?;
                ExprKind::Cast(Box::new(value), ty, None, Some(s))
            } else if self.eat("(") {
                self.function_call(s)?
            } else if self.eat(".") {
                self.qualified_expression(s)?
            } else {
                ExprKind::Column(None, s)
            },
        )
    }

    fn timestamp_expression(&mut self, name: String, position: usize) -> Result<ExprKind> {
        let precision = if self.eat("(") {
            let Some(Token {
                kind: TokenKind::Number(number),
                ..
            }) = self.tokens.get(self.cursor)
            else {
                return Err(self.fail("expected integer timestamp precision"));
            };
            let precision = number.parse::<i32>().map_err(|_| self.syntax())?;
            self.cursor += 1;
            self.expect(")")?;
            if precision > 6 {
                let ty = if name.ends_with("stamp") {
                    "TIMESTAMP"
                } else {
                    "TIME"
                };
                let zone = if name.starts_with("current") {
                    " WITH TIME ZONE"
                } else {
                    ""
                };
                self.warnings.push(SqlError::new(
                    "22023",
                    format!("{ty}({precision}){zone} precision reduced to maximum allowed, 6"),
                ));
            }
            Some(precision.min(6) as u8)
        } else {
            None
        };
        let ty = match name.as_str() {
            "current_timestamp" => return Ok(ExprKind::CurrentTimestamp(precision)),
            "current_time" => Type::Timetz(precision),
            "localtimestamp" => Type::Timestamp(precision),
            "localtime" => precision.map_or(
                Type::Scalar(super::discovery::Kind::Time),
                Type::TimeModified,
            ),
            _ => unreachable!(),
        };
        Ok(ExprKind::Cast(
            Box::new(Expr {
                kind: ExprKind::CurrentTimestamp(None),
                position,
            }),
            ty,
            None,
            Some(name),
        ))
    }

    fn signed_expression(&mut self, s: &str) -> Result<ExprKind> {
        Ok(
            // Bare negative constants must include the int8 minimum. A
            // following cast belongs to the operand instead of the sign.
            if s == "-"
                && matches!(
                    self.tokens.get(self.cursor).map(|t| &t.kind),
                    Some(TokenKind::Number(_))
                )
                && !matches!(self.tokens.get(self.cursor + 1).map(|t| &t.kind), Some(TokenKind::Symbol(op)) if op == "::")
            {
                let TokenKind::Number(number) = &self.tokens[self.cursor].kind else {
                    unreachable!()
                };
                let literal = Self::integer(&format!("-{number}"))?;
                self.cursor += 1;
                literal
            } else {
                let inner = self.expr(10)?;
                if s == "+" {
                    ExprKind::UnaryPlus(Box::new(inner))
                } else if let ExprKind::Literal(Value::Integer(number), _) = inner.kind {
                    Self::integer(&(-(number as i128)).to_string())?
                } else {
                    ExprKind::UnaryMinus(Box::new(inner))
                }
            },
        )
    }

    fn array_prefix(&mut self) -> Result<Option<ExprKind>> {
        let start = self.cursor;
        // Look ahead only at the immediate ARRAY source. Leave all other
        // SELECTs to the ordinary subquery binder without consuming tokens.
        let mut nesting = 0usize;
        while self.cursor < self.tokens.len() {
            if self.is("(") {
                nesting += 1;
            } else if self.is(")") {
                if nesting == 0 {
                    break;
                }
                nesting -= 1;
            } else if nesting == 0 && self.eat("from") {
                if self.eat("pg_catalog") {
                    self.expect(".")?;
                }
                if self.is("pg_options_to_table") {
                    self.cursor = start;
                    let projection = self.expr(0)?;
                    self.expect("from")?;
                    if self.eat("pg_catalog") {
                        self.expect(".")?;
                    }
                    self.expect("pg_options_to_table")?;
                    self.expect("(")?;
                    let input = self.expr(0)?;
                    self.expect(")")?;
                    self.expect(")")?;
                    return Ok(Some(ExprKind::Call(
                        "\0option_array".into(),
                        vec![input, projection],
                    )));
                }
                break;
            }
            self.cursor += 1;
        }
        self.cursor = start;
        if let Some(Token {
            kind: TokenKind::String(prefix),
            position,
            ..
        }) = self.tokens.get(start).cloned()
        {
            self.cursor += 1;
            if self.eat("||") && self.at_identifier() {
                let column = self.identifier()?;
                if self.eat("from") {
                    if self.eat("pg_catalog") {
                        self.expect(".")?;
                    }
                    if self.eat("unnest") {
                        self.expect("(")?;
                        let array = self.expr(0)?;
                        self.expect(")")?;
                        self.eat("as");
                        let alias = self.identifier()?;
                        if column != alias {
                            return Err(SqlError::new(
                                "42703",
                                format!("column \"{column}\" does not exist"),
                            ));
                        }
                        self.expect(")")?;
                        return Ok(Some(ExprKind::Binary(
                            "unnest_prefix".into(),
                            Box::new(Expr {
                                kind: ExprKind::Literal(Value::Text(prefix), Type::Text),
                                position,
                            }),
                            Box::new(array),
                        )));
                    }
                }
            }
            self.cursor = start;
        }
        Ok(None)
    }

    fn nested_array_probe(&mut self) -> Result<ExprKind> {
        self.expect("select")?;

        if let Some(projection) = self.array_prefix()? {
            return Ok(projection);
        }
        let query = self.nested_select()?;
        self.expect(")")?;
        if let Some(rows) = Self::array_rows(&query) {
            return Ok(rows);
        }
        self.array_probe(query)
    }

    fn array_rows(query: &Select) -> Option<ExprKind> {
        let simple = |q: &Select| {
            !q.distinct
                && q.distinct_on.is_empty()
                && q.unions.is_empty()
                && q.memberships.is_empty()
                && q.group_by.is_empty()
                && q.having.is_none()
                && q.order.is_empty()
                && q.limit.is_none()
                && q.offset.is_none()
        };
        if !simple(query) {
            return None;
        }
        let [Item::Expr(projection, _)] = query.items.as_slice() else {
            return None;
        };
        match query.sources.as_slice() {
            [Source::TableFunction(TableFunction::Unnest, args, name, labels)]
                if name == "unnest"
                    && labels.is_empty()
                    && args.len() == 1
                    && query.filter.is_none()
                    && matches!(&projection.kind,ExprKind::Column(None,column) if column=="unnest") =>
            {
                Some(ExprKind::ArrayRows(None, args.clone()))
            }
            // A column alias list wraps the series scan in SELECT *.
            [Source::Derived(inner, Some(alias), DerivedMode::Table, labels)]
                if simple(inner)
                    && inner.filter.is_none()
                    && matches!(inner.items.as_slice(), [Item::Star(None)]) =>
            {
                let ([Source::Series(_, bounds)], [column]) =
                    (inner.sources.as_slice(), labels.as_slice())
                else {
                    return None;
                };
                if !(2..=3).contains(&bounds.len()) {
                    return None;
                }
                let mut args = bounds.clone();
                let position = projection.position;
                if args.len() == 2 {
                    args.push(Expr {
                        kind: ExprKind::Literal(Value::Integer(1), Type::Int4),
                        position,
                    });
                }
                args.push(query.filter.clone().unwrap_or(Expr {
                    kind: ExprKind::Literal(Value::Bool(true), Type::Bool),
                    position,
                }));
                args.push(projection.clone());
                Some(ExprKind::ArrayRows(
                    Some(Box::new((alias.clone(), column.clone()))),
                    args,
                ))
            }
            _ => None,
        }
    }

    // Project both columns once, so each outer array can select from
    // the ordered inner rows without repeating or reordering matches.
    fn array_probe(&mut self, mut query: Select) -> Result<ExprKind> {
        let unsupported = || {
            SqlError::new(
                "0A000",
                "expected an ARRAY subquery with key = ANY(outer.array)",
            )
        };
        let [Source::Table(name, alias)] = query.sources.as_slice() else {
            return Err(unsupported());
        };
        if query.distinct
            || !query.unions.is_empty()
            || query.having.is_some()
            || !query.group_by.is_empty()
            || query.limit.is_some()
            || query.offset.is_some()
            || !matches!(query.items.as_slice(), [Item::Expr(..)])
            || !query.order.iter().all(|(e, _)| {
                matches!(
                    e.kind,
                    ExprKind::Column(..) | ExprKind::Literal(Value::Integer(1), _)
                )
            })
        {
            return Err(unsupported());
        }
        let local = alias.as_ref().unwrap_or(&name.name);
        let mut condition = query.filter.take().ok_or_else(unsupported)?;
        // Keep restrictions on the local relation inside its ordered scan.
        while let ExprKind::Binary(op, left, right) = condition.kind {
            if op != "and" {
                condition.kind = ExprKind::Binary(op, left, right);
                break;
            }
            query.filter = Some(match query.filter.take() {
                Some(previous) => Expr {
                    position: right.position,
                    kind: ExprKind::Binary("and".into(), right, Box::new(previous)),
                },
                None => *right,
            });
            condition = *left;
        }
        let (key, outer) = match condition.kind {
            ExprKind::ScalarArray(op, key, outer, false)
                if op == "="
                    && matches!(&outer.kind,ExprKind::Column(q,_) if q.as_ref().is_none_or(|v| v!=local)) =>
            {
                (key, outer)
            }
            ExprKind::Binary(op, key, outer)
                if op == "=" && matches!(&outer.kind,ExprKind::Column(Some(q),_) if q!=local) =>
            {
                (
                    key,
                    Box::new(Expr {
                        position: outer.position,
                        kind: ExprKind::Array(vec![*outer], None),
                    }),
                )
            }
            _ => return Err(unsupported()),
        };
        if !matches!(&key.kind,ExprKind::Column(q,_) if q.as_ref().is_none_or(|v|v==local)) {
            return Err(unsupported());
        }
        query.items.push(Item::Expr(*key, None));
        query.array_probe = true;
        let plans = self.memberships.as_mut().ok_or_else(unsupported)?;
        let slot = plans.len();
        plans.push(query);
        Ok(ExprKind::ArrayProbe(outer, slot))
    }

    fn subquery_expression(&mut self, exists: bool) -> Result<ExprKind> {
        let mut query = self.nested_select()?;
        self.expect(")")?;
        let plans = self
            .memberships
            .as_mut()
            .ok_or_else(|| SqlError::new("0A000", "scalar subquery outside query scope"))?;
        let slot = plans.len();
        let kind = if exists {
            ExprKind::Exists(slot, exists::keys(&mut query)?)
        } else {
            ExprKind::ScalarSelect(slot)
        };
        plans.push(query);
        Ok(kind)
    }

    fn parenthesized(&mut self, position: usize) -> Result<Expr> {
        let mut e = self.expr(0)?;
        if self.eat(",") {
            let mut fields = vec![e];
            loop {
                fields.push(self.expr(0)?);
                super::record::check_width(fields.len())?;
                if !self.eat(",") {
                    break;
                }
            }
            e = Expr {
                kind: ExprKind::Row(fields),
                position,
            };
        }
        self.expect(")")?;
        if self.is(".") {
            let position = e.position;
            let mut count = 0;
            while self.eat(".") {
                count += 1;
                if count > 64 {
                    return Err(SqlError::new("54000", "expression nesting limit exceeded"));
                }
                e = Expr {
                    kind: ExprKind::Field(Box::new(e), self.identifier()?),
                    position,
                };
            }
            return Ok(e);
        }
        e.position = position;
        Ok(e)
    }

    fn expression_atom(&mut self) -> Result<Expr> {
        let token = self
            .tokens
            .get(self.cursor)
            .cloned()
            .ok_or_else(|| self.fail("expected expression"))?;
        self.cursor += 1;
        let position = token.position;
        if !matches!(token.kind, TokenKind::Word(_)) {
            return self.nonword_atom(token);
        }
        let kind = match token.kind {
            TokenKind::Word(s)
                if matches!(s.as_str(), "b" | "x")
                    && self.tokens.get(self.cursor).is_some_and(|t| {
                        t.position == position + 1 && matches!(t.kind, TokenKind::String(_))
                    }) =>
            {
                let TokenKind::String(digits) = &self.tokens[self.cursor].kind else {
                    unreachable!()
                };
                self.cursor += 1;
                let value = super::bits::input(&format!("{s}{digits}"), Type::Bit(None), false)
                    .map_err(|e| e.at(position))?;
                ExprKind::Literal(value, Type::Bit(None))
            }
            TokenKind::Word(s) if s == "exists" => {
                self.expect("(")?;
                self.expect("select")?;
                self.subquery_expression(true)?
            }
            TokenKind::Word(s) if s == "not" => ExprKind::Not(Box::new(self.expr(3)?)),
            TokenKind::Word(s) if s == "true" || s == "false" => {
                ExprKind::Literal(Value::Bool(s == "true"), Type::Bool)
            }
            TokenKind::Word(s) if s == "null" => ExprKind::Literal(Value::Null, Type::Unknown),
            TokenKind::Word(s) if s == "default" => ExprKind::Default,
            TokenKind::Word(s) if s == "array" => {
                if self.eat("(") {
                    self.nested_array_probe()?
                } else {
                    ExprKind::Array(self.array_elements(0)?, None)
                }
            }
            TokenKind::Word(s)
                if matches!(s.as_str(), "user" | "current_user" | "current_role") =>
            {
                ExprKind::Call(format!("\0{s}"), vec![])
            }
            TokenKind::Word(s) if s == "current_date" => ExprKind::Cast(
                Box::new(Expr {
                    kind: ExprKind::CurrentTimestamp(None),
                    position,
                }),
                Type::Date,
                None,
                Some("current_date".into()),
            ),
            TokenKind::Word(s)
                if s == "current_catalog" || (s == "current_schema" && !self.is("(")) =>
            {
                if self.is("(") {
                    return Err(self.syntax());
                }
                ExprKind::Call(s, vec![])
            }
            TokenKind::Word(s)
                if matches!(
                    s.as_str(),
                    "current_time" | "current_timestamp" | "localtime" | "localtimestamp"
                ) =>
            {
                self.timestamp_expression(s, position)?
            }
            TokenKind::Word(s) if s == "cast" && self.eat("(") => self.cast_expression(position)?,
            TokenKind::Word(s) if s == "case" => self.case_expression(position)?,
            TokenKind::Word(s) if s == "coalesce" && self.is("(") => {
                self.expect("(")?;
                if self.is(")") {
                    return Err(self.fail("syntax error at or near \")\""));
                }
                let args = self.arguments()?;
                if let Some(pos) = args.iter().rev().find_map(Expr::set_position) {
                    return Err(Expr::set_error(
                        "set-returning functions are not allowed in COALESCE",
                        pos,
                    ));
                }
                ExprKind::Coalesce(args)
            }
            TokenKind::Word(s)
                if ["nullif", "greatest", "least"].contains(&s.as_str()) && self.is("(") =>
            {
                self.expect("(")?;
                if self.is(")") {
                    return Err(self.fail("syntax error at or near \")\""));
                }
                let args = self.arguments()?;
                if s == "nullif" {
                    if args.len() != 2 {
                        return Err(self.fail("NULLIF requires two arguments"));
                    }
                    ExprKind::NullIf(args)
                } else {
                    ExprKind::MinMax(s == "greatest", args)
                }
            }
            TokenKind::Word(s)
                if s == "interval"
                    && (self.is("(")
                        || matches!(
                            self.tokens.get(self.cursor).map(|token| &token.kind),
                            Some(TokenKind::String(_))
                        )) =>
            {
                let precision = self.interval_precision()?;
                if !matches!(
                    self.tokens.get(self.cursor).map(|token| &token.kind),
                    Some(TokenKind::String(_))
                ) {
                    return Err(self.fail("expected interval literal"));
                }
                let value = self.expr(11)?;
                let ty = self.interval_type(precision)?;
                ExprKind::Cast(Box::new(value), ty, None, Some(s))
            }
            // Unlike a column declaration or ::char, a bare typed literal has no width.
            TokenKind::Word(s)
                if matches!(s.as_str(), "char" | "character")
                    && matches!(
                        self.tokens.get(self.cursor).map(|t| &t.kind),
                        Some(TokenKind::String(_))
                    ) =>
            {
                let ty = Type::Scalar(super::discovery::Kind::Bpchar);
                ExprKind::Cast(Box::new(self.expr(11)?), ty, None, Some(ty.name().into()))
            }
            TokenKind::Word(s)
                if (s == "double" && self.is("precision"))
                    || ((s == "character" || s == "char")
                        && (self.is("varying") || self.is("(")))
                    || (matches!(s.as_str(), "varchar" | "bit" | "varbit") && self.is("("))
                    || (s == "bit"
                        && (self.is("varying")
                            || matches!(
                                self.tokens.get(self.cursor).map(|t| &t.kind),
                                Some(TokenKind::String(_))
                            )))
                    || (matches!(s.as_str(), "time" | "timetz" | "timestamp" | "timestamptz")
                        && ((self.is("(")
                            && (s != "timestamptz"
                                || matches!(
                                    self.tokens.get(self.cursor + 1).map(|t| &t.kind),
                                    Some(TokenKind::Number(_))
                                )))
                            || self.is("without")
                            || self.is("with"))) =>
            {
                self.cursor -= 1;
                let (ty, label) = self.cast_datatype()?;
                if !matches!(
                    self.tokens.get(self.cursor).map(|token| &token.kind),
                    Some(TokenKind::String(_))
                ) {
                    return Err(self.fail("expected string literal after type declaration"));
                }
                let value = self.expr(11)?;
                ExprKind::Cast(Box::new(value), ty, None, Some(label))
            }
            TokenKind::Word(s) => {
                if self.eat("(") {
                    self.unquoted_call(s)?
                } else if matches!(
                    self.tokens.get(self.cursor).map(|t| &t.kind),
                    Some(TokenKind::String(_))
                ) && s != "char"
                    && (s == "halfvec"
                        || s == "vector"
                        || (s == "hstore" && self.enums.is_some_and(|r| r.hstore_oid().is_some()))
                        || Type::named(&s).is_ok()
                        || self.enums.is_some_and(|r| r.multirange_named(&s).is_some())
                        || self
                            .enums
                            .and_then(|enums| enums.resolve(None, &s))
                            .is_some())
                {
                    let ty = self.named_datatype(None, &s, false)?;
                    let value = self.expr(11)?;
                    let label = matches!(
                        ty,
                        Type::Enum(_)
                            | Type::Range(super::ranges::Kind::User(..))
                            | Type::MultiRange(
                                super::ranges::multirange::MultiKind::Text(_)
                                    | super::ranges::multirange::MultiKind::User(..)
                            )
                    )
                    .then_some(s);
                    ExprKind::Cast(Box::new(value), ty, None, label)
                } else if self.eat(".") {
                    self.qualified_expression(s)?
                } else {
                    ExprKind::Column(None, s)
                }
            }
            _ => unreachable!(),
        };
        Ok(Expr { kind, position })
    }

    fn nonword_atom(&mut self, token: Token) -> Result<Expr> {
        let position = token.position;
        if matches!(&token.kind,TokenKind::Symbol(sym) if sym.chars().all(|c|"<>=!|#@~%^&?".contains(c)))
        {
            let after = self.cursor;
            self.cursor -= 1;
            let op = self.operator_name()?;
            if self.cursor > after || op == "!" {
                return Ok(Expr {
                    position,
                    kind: ExprKind::Call(format!("\0prefix.{op}"), vec![self.expr(7)?]),
                });
            }
        }
        let kind = match token.kind {
            TokenKind::Quoted(s) => self.quoted_expression(s)?,
            TokenKind::String(s) => ExprKind::Literal(Value::Text(s), Type::Unknown),
            TokenKind::Number(s) => Self::integer(&s)?,
            TokenKind::Decimal(s) => {
                ExprKind::Literal(Value::Numeric(super::numeric::input(&s)?), Type::Numeric)
            }
            TokenKind::Parameter(index) if self.eat(".") => ExprKind::Field(
                Box::new(Expr {
                    kind: ExprKind::Parameter(index, None),
                    position,
                }),
                self.identifier()?,
            ),
            TokenKind::Parameter(index) => ExprKind::Parameter(index, None),
            TokenKind::Symbol(s) if s == "|/" || s == "||/" => {
                ExprKind::Call(s, vec![self.expr(7)?])
            }
            TokenKind::Symbol(s) if s == "#" => ExprKind::Call("#".into(), vec![self.expr(7)?]),
            TokenKind::Symbol(s) if s == "@@" => ExprKind::Call("@@".into(), vec![self.expr(7)?]),
            TokenKind::Symbol(s) if s == "@" => ExprKind::Call("abs".into(), vec![self.expr(7)?]),
            TokenKind::Symbol(s) if s == "~" => ExprKind::BitNot(Box::new(self.expr(7)?)),
            TokenKind::Symbol(s) if s == "-" || s == "+" => self.signed_expression(&s)?,
            TokenKind::Symbol(s) if s == "(" && self.eat("select") => {
                self.subquery_expression(false)?
            }
            TokenKind::Symbol(s) if s == "(" => return self.parenthesized(position),
            TokenKind::Symbol(s) if s == ";" => {
                return Err(SqlError::new("42601", "syntax error at or near \";\"").at(position));
            }
            _ => return Err(self.fail("unsupported expression").at(position)),
        };
        Ok(Expr { kind, position })
    }

    fn slice_call(&mut self, s: String) -> Result<ExprKind> {
        let mut args = vec![self.expr(0)?];
        if self.is(",") {
            while self.eat(",") {
                args.push(self.expr(0)?)
            }
        } else {
            if s == "substring" && self.eat("for") {
                let count = self.expr(0)?;
                if self.eat("from") {
                    args.push(self.expr(0)?);
                    args.push(count);
                } else {
                    // FOR alone specifies an integer count, including when
                    // the literal or parameter has no declared type.
                    let position = count.position;
                    args.push(Expr {
                        position,
                        kind: ExprKind::Literal(Value::Integer(1), Type::Int4),
                    });
                    args.push(Expr {
                        position,
                        kind: ExprKind::Cast(Box::new(count), Type::Int4, None, None),
                    });
                }
                self.expect(")")?;
                return Ok(ExprKind::Call(s, args));
            }
            if s == "substring" && self.eat("similar") {
                args.push(self.expr(0)?);
                self.expect("escape")?;
                args.push(self.expr(0)?);
                self.expect(")")?;
                return Ok(ExprKind::Call(s, args));
            }
            if s == "overlay" {
                self.expect("placing")?;
                args.push(self.expr(0)?)
            }
            self.expect("from")?;
            args.push(self.expr(0)?);
            if self.eat("for") {
                args.push(self.expr(0)?)
            }
        }
        self.expect(")")?;
        Ok(ExprKind::Call(s, args))
    }

    fn unquoted_call(&mut self, s: String) -> Result<ExprKind> {
        if s == "row" {
            let fields = self.arguments()?;
            if self.is(".") {
                return Err(self.fail("syntax error at or near \".\""));
            }
            return Ok(ExprKind::Row(fields));
        }
        Ok(match s.as_str() {
            "substring" | "overlay" => return self.slice_call(s),
            "trim" => {
                let function = if self.eat("leading") {
                    "ltrim"
                } else if self.eat("trailing") {
                    "rtrim"
                } else {
                    self.eat("both");
                    "btrim"
                };
                let args = if self.eat("from") {
                    self.arguments()?
                } else {
                    let first = self.expr(0)?;
                    let args = if self.eat("from") {
                        vec![self.expr(0)?, first]
                    } else if self.eat(",") {
                        vec![first, self.expr(0)?]
                    } else {
                        vec![first]
                    };
                    self.expect(")")?;
                    args
                };
                ExprKind::Call(function.into(), args)
            }
            "normalize" => {
                let value = self.expr(0)?;
                let explicit = self.eat(",");
                let form = self.normal_form(explicit)?;
                self.expect(")")?;
                ExprKind::Call(s, vec![value, form])
            }
            "position" => {
                // Stop above IN precedence. The underlying function takes the haystack first.
                let needle = self.expr(6)?;
                self.expect("in")?;
                let haystack = self.expr(6)?;
                self.expect(")")?;
                ExprKind::Call(s, vec![haystack, needle])
            }
            "extract" => {
                let Some(token) = self.tokens.get(self.cursor) else {
                    return Err(self.fail("expected extract field"));
                };
                let position = token.position;
                let field = match &token.kind {
                    TokenKind::String(v) => {
                        self.cursor += 1;
                        v.clone()
                    }
                    _ => self.identifier()?,
                };
                self.expect("from")?;
                let input = self.expr(0)?;
                self.expect(")")?;
                if field.eq_ignore_ascii_case("epoch") {
                    ExprKind::ExtractEpoch(Box::new(input))
                } else {
                    ExprKind::Call(
                        s,
                        vec![
                            Expr {
                                position,
                                kind: ExprKind::Literal(Value::Text(field), Type::Text),
                            },
                            input,
                        ],
                    )
                }
            }
            _ => return self.function_call(s),
        })
    }

    fn normal_form(&mut self, explicit: bool) -> Result<Expr> {
        let position = self.tokens.get(self.cursor).map_or(1, |t| t.position);
        let name = if explicit {
            ["nfc", "nfd", "nfkc", "nfkd"]
                .into_iter()
                .find(|s| self.eat(s))
                .ok_or_else(|| self.fail("expected normalization form"))?
        } else {
            "nfc"
        };
        Ok(Expr {
            position,
            kind: ExprKind::Literal(Value::Text(name.into()), Type::Text),
        })
    }

    fn between(&mut self, left: Expr, position: usize, negated: bool) -> Result<Expr> {
        let symmetric = self.eat("symmetric");
        if !symmetric {
            self.eat("asymmetric");
        }
        let lo = self.expr(6)?;
        self.expect("and")?;
        let hi = self.expr(6)?;
        let part = |op: &str, a, b| Expr {
            position,
            kind: ExprKind::Binary(op.into(), Box::new(a), Box::new(b)),
        };
        let (join, low, high, outer) = if negated {
            ("or", "<", ">", "and")
        } else {
            ("and", ">=", "<=", "or")
        };
        let bounds = |a, b| {
            part(
                join,
                part(low, left.clone(), a),
                part(high, left.clone(), b),
            )
        };
        if symmetric {
            // Keep the duplicated operands small when expanding both orders.
            if ![&lo, &hi].iter().all(|e| {
                matches!(
                    e.kind,
                    ExprKind::Literal(..) | ExprKind::Column(..) | ExprKind::Parameter(..)
                )
            }) {
                return Err(SqlError::new(
                    "0A000",
                    "symmetric bounds require literals, columns or parameters",
                ));
            }
            Ok(part(outer, bounds(lo.clone(), hi.clone()), bounds(hi, lo)))
        } else {
            Ok(bounds(lo, hi))
        }
    }
    fn in_subquery(&mut self, left: Expr, operator_position: usize, negated: bool) -> Result<Expr> {
        let query = if self.eat("values") {
            self.values_query(false)?
        } else {
            self.expect("select")?;
            self.nested_select()?
        };
        self.expect(")")?;
        let plans = self
            .memberships
            .as_mut()
            .ok_or_else(|| SqlError::new("0A000", "IN subqueries require a SELECT expression"))?;
        let slot = plans.len();
        plans.push(query);
        Ok(Expr {
            position: operator_position,
            kind: ExprKind::InSelect(Box::new(left), slot, negated),
        })
    }

    fn is_predicate(&mut self, left: Expr, position: usize) -> Result<Expr> {
        let is_position = self.tokens[self.cursor].position;
        self.cursor += 1;
        let negate = self.eat("not");
        if ["normalized", "nfc", "nfd", "nfkc", "nfkd"]
            .iter()
            .any(|s| self.is(s))
        {
            let form = self.normal_form(!self.is("normalized"))?;
            self.expect("normalized")?;
            let mut left = Expr {
                position,
                kind: ExprKind::Call("is_normalized".into(), vec![left, form]),
            };
            if negate {
                left = Expr {
                    position,
                    kind: ExprKind::Not(Box::new(left)),
                };
            }
            return Ok(left);
        }
        if self.eat("distinct") {
            self.expect("from")?;
            let right = self.expr(4)?;
            let position = if matches!(left.kind, ExprKind::Row(_))
                || matches!(right.kind, ExprKind::Row(_))
            {
                is_position
            } else {
                position
            };
            // A bare NULL needs no equality operator on the other type.
            let kind = if matches!(right.kind, ExprKind::Literal(Value::Null, Type::Unknown)) {
                ExprKind::Is(Box::new(left), None, !negate, true)
            } else if matches!(left.kind, ExprKind::Literal(Value::Null, Type::Unknown)) {
                ExprKind::Is(Box::new(right), None, !negate, true)
            } else {
                let op = if negate {
                    "is not distinct from"
                } else {
                    "is distinct from"
                };
                ExprKind::Binary(op.into(), Box::new(left), Box::new(right))
            };
            return Ok(Expr { position, kind });
        }
        let null_test = self.is("null");
        let target = if self.eat("true") {
            Some(true)
        } else if self.eat("false") {
            Some(false)
        } else if self.eat("unknown") || self.eat("null") {
            None
        } else {
            return Err(self.fail("expected boolean test"));
        };
        Ok(Expr {
            position,
            kind: ExprKind::Is(Box::new(left), target, negate, null_test),
        })
    }

    fn expression_tail(&mut self, mut left: Expr, minimum: u8) -> Result<Expr> {
        let position = left.position;
        let mut in_or_like_seen = false;
        loop {
            if self.eat("[") {
                let index = self.expr(0)?;
                if self.eat(":") {
                    let end = self.expr(0)?;
                    self.expect("]")?;
                    left = Expr {
                        position,
                        kind: ExprKind::Call("\0array_slice".into(), vec![left, index, end]),
                    };
                    continue;
                }
                self.expect("]")?;
                left = Expr {
                    position,
                    kind: ExprKind::Binary("[]".into(), Box::new(left), Box::new(index)),
                };
                continue;
            }
            // A postfix cast belongs to the zone operand. Chained ATs associate left.
            if minimum <= 9
                && self.is("at")
                && matches!(self.tokens.get(self.cursor+1).map(|t| &t.kind),Some(TokenKind::Word(w)) if matches!(w.as_str(),"local"|"time"))
            {
                let at = self.tokens[self.cursor].position;
                self.cursor += 1;
                let mut args = vec![left];
                if !self.eat("local") {
                    self.expect("time")?;
                    self.expect("zone")?;
                    args.push(self.expr(10)?);
                }
                left = Expr {
                    position: at,
                    kind: ExprKind::AtZone(args),
                };
                continue;
            }
            let not_between = self.is("not")
                && matches!(self.tokens.get(self.cursor+1).map(|t|&t.kind),Some(TokenKind::Word(w)) if w=="between");
            if minimum <= 5 && (not_between || self.is("between")) {
                self.cursor += if not_between { 2 } else { 1 };
                if in_or_like_seen
                    || !(matches!(left.kind, ExprKind::Literal(..) | ExprKind::Column(..))
                        || matches!(&left.kind, ExprKind::Binary(op,a,b) if op=="[]" && matches!(a.kind,ExprKind::Column(..))&&matches!(b.kind,ExprKind::Literal(..))))
                {
                    return Err(self.fail("BETWEEN requires a literal or column"));
                }
                in_or_like_seen = true;
                left = self.between(left, position, not_between)?;
                continue;
            }
            let negated = self.is("not")
                && matches!(self.tokens.get(self.cursor + 1).map(|t| &t.kind),
                    Some(TokenKind::Word(word)) if matches!(word.as_str(), "in" | "like" | "ilike" | "similar"));
            // A bare SIMILAR also separates arguments in SUBSTRING.
            let similar = self.is("similar")
                && matches!(self.tokens.get(self.cursor + 1).map(|t| &t.kind), Some(TokenKind::Word(w)) if w=="to");
            if minimum <= 5
                && (self.is("in") || self.is("like") || self.is("ilike") || negated || similar)
            {
                if in_or_like_seen {
                    return Err(self.fail("chained IN, LIKE or ILIKE requires parentheses"));
                }
                in_or_like_seen = true;
                let operator_position = self.tokens[self.cursor].position;
                if negated {
                    self.cursor += 1;
                }
                if self.eat("similar") {
                    self.expect("to")?;
                    let pattern = self.expr(6)?;
                    let escape = if self.eat("escape") {
                        self.expr(6)?
                    } else {
                        Expr {
                            kind: ExprKind::Literal(Value::Text("\\".into()), Type::Text),
                            position,
                        }
                    };
                    left = Expr {
                        position,
                        kind: ExprKind::Call("\0similar".into(), vec![left, pattern, escape]),
                    };
                    if negated {
                        left = Expr {
                            position,
                            kind: ExprKind::Not(Box::new(left)),
                        };
                    }
                    continue;
                }
                let insensitive = self.eat("ilike");
                if insensitive || self.eat("like") {
                    let op = if insensitive { "~~*" } else { "~~" };
                    let mut right = self.expr(6)?;
                    if self.eat("escape") {
                        right = Expr {
                            position: right.position,
                            kind: ExprKind::Call(
                                "pg_catalog.like_escape".into(),
                                vec![right, self.expr(6)?],
                            ),
                        };
                    }
                    left = Expr {
                        position,
                        kind: ExprKind::Binary(op.into(), Box::new(left), Box::new(right)),
                    };
                    if negated {
                        left = Expr {
                            position,
                            kind: ExprKind::Not(Box::new(left)),
                        };
                    }
                    continue;
                }
                self.expect("in")?;
                self.expect("(")?;
                if self.is("select") || self.is("values") {
                    left = self.in_subquery(left, operator_position, negated)?;
                    continue;
                }
                let mut args = Vec::new();
                loop {
                    if args.len() == 128 {
                        return Err(SqlError::new("54000", "IN list limit exceeded"));
                    }
                    args.push(self.expr(0)?);
                    if !self.eat(",") {
                        break;
                    }
                }
                self.expect(")")?;
                left = Expr {
                    position: operator_position,
                    kind: ExprKind::In(Box::new(left), args, negated),
                };
                continue;
            }
            if self.is("::") && minimum <= 10 {
                let cast_position = self.tokens[self.cursor].position;
                self.cursor += 1;
                let (ty, label) = self.cast_datatype()?;
                left = Expr {
                    position,
                    kind: ExprKind::Cast(Box::new(left), ty, Some(cast_position), Some(label)),
                };
                continue;
            }
            if minimum <= 9 && self.eat("collate") {
                let collate_position = self.tokens[self.cursor - 1].position;
                // Text comparisons already use C ordering.
                let unsupported = || {
                    SqlError::new(
                        "0A000",
                        "only C or default collation on text literals is supported",
                    )
                };
                let collation = self.relation_name()?;
                let locale = super::collation::Locale::builtin(&collation.name)
                    .filter(|_| collation.catalog_visible())
                    .or_else(|| {
                        if !self.search_path.public_visible(collation.schema.as_deref()) {
                            return None;
                        }
                        self.enums?.collations.get(&collation.name).copied()
                    })
                    .ok_or_else(unsupported)?;
                if locale == super::collation::Locale::C
                    && matches!(
                        left.kind,
                        ExprKind::Column(..)
                            | ExprKind::Case(..)
                            | ExprKind::Cast(_, Type::Text, ..)
                    )
                {
                    left = Expr {
                        position,
                        kind: ExprKind::Call("\0collate_c".into(), vec![left]),
                    };
                    continue;
                }
                let ExprKind::Literal(_, ty @ (Type::Unknown | Type::Text)) = &mut left.kind else {
                    if let Ok(bound) = super::bind::bind(&left, &[])
                        && matches!(bound.ty, Type::Int2 | Type::Int4 | Type::Int8 | Type::Bool)
                    {
                        return Err(SqlError::new(
                            "42804",
                            format!(
                                "collations are not supported by type {}",
                                bound.ty.display_name()
                            ),
                        )
                        .at(collate_position));
                    }
                    return Err(unsupported());
                };
                *ty = if locale == super::collation::Locale::C {
                    Type::Text
                } else {
                    Type::Collated(locale)
                };
                continue;
            }
            if minimum <= 3 && (self.is("isnull") || self.is("notnull")) {
                let negate = self.is("notnull");
                self.cursor += 1;
                left = Expr {
                    position,
                    kind: ExprKind::Is(Box::new(left), None, negate, true),
                };
                continue;
            }
            if self.is("is") && minimum <= 3 {
                left = self.is_predicate(left, position)?;
                continue;
            }
            let qualified = self.is("operator");
            if qualified && minimum > 6 {
                break;
            }
            let Some(token) = self.tokens.get(self.cursor) else {
                break;
            };
            let operator_position = token.position;
            if qualified {
                self.cursor += 1;
                self.expect("(")?;
                let local = self.eat("pg_temp");
                if local || self.eat("public") {
                    self.expect(".")?;
                    if self.is("+") || self.is("-") || self.is("/") || self.is("*") {
                        return Err(SqlError::new(
                            "0A000",
                            "public arithmetic operators are unsupported",
                        )
                        .at(operator_position));
                    }
                    let op = self.operator_name()?;
                    self.expect(")")?;
                    left = Expr {
                        position,
                        kind: ExprKind::Binary(
                            if local {
                                format!("pg_temp.{op}")
                            } else {
                                format!("public.{op}")
                            },
                            Box::new(left),
                            Box::new(self.expr(7)?),
                        ),
                    };
                    continue;
                }
                if self.identifier()? != "pg_catalog" {
                    return Err(SqlError::new(
                        "0A000",
                        "only pg_catalog and public operators are supported",
                    )
                    .at(operator_position));
                }
                self.expect(".")?;
            }
            if !qualified
                && matches!(&self.tokens[self.cursor].kind,TokenKind::Symbol(sym) if sym.chars().all(|c|"<>=!|#@~%^&?".contains(c)))
            {
                let start = self.cursor;
                let op = self.operator_name()?;
                if self.cursor > start + 1 || op == "!" || op == "@" {
                    if minimum > 6 {
                        self.cursor = start;
                        break;
                    }
                    if self.is(";") {
                        return Err(SqlError::new("42601", "syntax error at or near \";\"")
                            .at(self.tokens[self.cursor].position));
                    }
                    left = Expr {
                        position,
                        kind: ExprKind::Binary(op, Box::new(left), Box::new(self.expr(7)?)),
                    };
                    continue;
                }
                self.cursor = start;
            }
            let operator = [
                "overlaps", "or", "and", "=", "<>", "!=", "<", ">", "<=", ">=", "->", "->>", "?",
                "@@", "@>", "<@", "-|-", "<->", "<<|", "|>>", "~=", "&&", "&<", "&>", "&<|", "|&>",
                "&", "|", "#", "||", "~~", "~", "!~", "~*", "!~*", ">>=", "<<=", "<<", ">>", "+",
                "-", "/", "%", "*", "^",
            ]
            .iter()
            .find(|op| self.is(op))
            .copied();
            let Some(operator) = operator.filter(|op| !qualified || !matches!(*op, "or" | "and"))
            else {
                if qualified {
                    return Err(self.fail("expected binary operator"));
                }
                break;
            };
            let precedence = match operator {
                _ if qualified => 6,
                "+" | "-" => 7,
                "/" | "%" | "*" => 8,
                "^" => 9,
                "or" => 1,
                "and" => 2,
                "overlaps" => 5,
                "<->" | "->" | "->>" | "?" | "@@" | "&" | "|" | "@>" | "<@" | "||" | "~~" | "~"
                | "!~" | "~*" | "!~*" | ">>=" | "<<=" | "<<" | ">>" | "#" | "<<|" | "|>>"
                | "~=" | "&&" | "&<" | "&>" | "&<|" | "|&>" | "-|-" => 6,
                _ => 4,
            };
            if precedence < minimum {
                break;
            }
            self.cursor += 1;
            if qualified {
                self.expect(")")?;
            }
            if matches!(operator, "=" | "<>" | "!=" | "<" | ">" | "<=" | ">=")
                && (self.is("any") || self.is("some") || self.is("all"))
            {
                let all = self.is("all");
                self.cursor += 1;
                self.expect("(")?;
                if self.is("select") || self.is("values") {
                    // Equality ANY (including SOME) is IN. Inequality ALL
                    // negates membership, preserving UNKNOWN and empty sets.
                    if !qualified && matches!((operator, all), ("=", false) | ("<>" | "!=", true)) {
                        left = self.in_subquery(left, position, all)?;
                        continue;
                    }
                    return Err(SqlError::new(
                        "0A000",
                        "quantified operator is not supported for subqueries",
                    ));
                }
                let right = self.expr(0)?;
                self.expect(")")?;
                left = Expr {
                    position,
                    kind: ExprKind::ScalarArray(
                        operator.into(),
                        Box::new(left),
                        Box::new(right),
                        all,
                    ),
                };
                continue;
            }
            let right = self.expr(precedence + 1)?;
            left = Expr {
                position: if (operator == "-"
                    && matches!(left.kind, ExprKind::Cast(_, Type::Date, ..)))
                    || matches!(
                        operator,
                        "+" | "#" | "~" | "!~" | "||" | "<" | ">" | "<=" | ">="
                    )
                    || matches!(left.kind, ExprKind::Row(_))
                    || matches!(right.kind, ExprKind::Row(_))
                {
                    operator_position
                } else {
                    position
                },
                kind: ExprKind::Binary(operator.into(), Box::new(left), Box::new(right)),
            };
        }
        Ok(left)
    }
    fn array_elements(&mut self, nesting: usize) -> Result<Vec<Expr>> {
        if nesting > 64 {
            return Err(SqlError::new(
                "54000",
                "array expression nesting limit exceeded",
            ));
        }
        self.expect("[")?;
        let mut values = Vec::new();
        if !self.eat("]") {
            loop {
                if values.len() == 10_000 {
                    return Err(SqlError::new(
                        "54000",
                        "array expression element limit exceeded",
                    ));
                }
                let value = if self.is("[") {
                    self.depth += 1;
                    if self.depth > 64 {
                        return Err(SqlError::new("54000", "expression nesting limit exceeded"));
                    }
                    let position = self.tokens[self.cursor].position;
                    let children = self.array_elements(nesting + 1)?;
                    self.depth -= 1;
                    Expr {
                        position,
                        kind: ExprKind::Array(children, None),
                    }
                } else {
                    self.expr(0)?
                };
                values.push(value);
                if self.eat("]") {
                    break;
                }
                self.expect(",")?;
            }
        }
        Ok(values)
    }

    fn qualified_expression(&mut self, schema: String) -> Result<ExprKind> {
        if self.eat("*") {
            return Ok(ExprKind::WholeRow(schema));
        }
        let quoted = matches!(
            self.tokens.get(self.cursor).map(|t| &t.kind),
            Some(TokenKind::Quoted(_))
        );
        let name = self.identifier()?;
        if matches!(
            self.tokens.get(self.cursor).map(|t| &t.kind),
            Some(TokenKind::String(_))
        ) {
            let ty = self.named_datatype(Some(&schema), &name, quoted)?;
            let value = self.expr(11)?;
            Ok(ExprKind::Cast(Box::new(value), ty, None, Some(name)))
        } else if self.eat("(") {
            if schema != "pg_catalog" && schema != "public" {
                if self
                    .enums
                    .is_some_and(|types| types.denied_schemas.contains(&schema))
                {
                    return Err(SqlError::new(
                        "42501",
                        format!("permission denied for schema {schema}"),
                    ));
                }
                return Ok(ExprKind::RoutineCall(
                    RelationName::new(Some(schema), name),
                    self.arguments()?,
                ));
            }
            if schema == "pg_catalog" && super::vector_functions::named(&name).is_some() {
                return Err(SqlError::new(
                    "42883",
                    format!("function {schema}.{name} does not exist"),
                ));
            }
            if super::extensions::HSTORE_FUNCTIONS.contains(&name.as_str())
                || super::extensions::TRIGRAM_FUNCTIONS.contains(&name.as_str())
                || name == "unaccent"
                || super::vector_functions::named(&name).is_some()
            {
                return Ok(ExprKind::Call(
                    format!("{schema}.{name}"),
                    self.arguments()?,
                ));
            }
            if schema == "pg_catalog"
                && (matches!(name.as_str(), "unnest" | "pg_get_viewdef")
                    || super::ranges::multirange::builtin(&name).is_some())
            {
                return self.function_call(name);
            }
            if schema != "pg_catalog" || !super::routines::conflicts_with_public_function(&name) {
                return Ok(ExprKind::RoutineCall(
                    RelationName::new(Some(schema), name),
                    self.arguments()?,
                ));
            }
            self.function_call(name)
        } else if self.eat(".") {
            let position = self.tokens[self.cursor - 1].position;
            let inner = Expr {
                kind: ExprKind::Column(Some(schema), name),
                position,
            };
            Ok(ExprKind::Field(Box::new(inner), self.identifier()?))
        } else {
            Ok(ExprKind::Column(Some(schema), name))
        }
    }

    fn integer(s: &str) -> Result<ExprKind> {
        let Ok(value) = s.parse::<i64>() else {
            return Ok(ExprKind::Literal(
                Value::Numeric(super::numeric::input(s)?),
                Type::Numeric,
            ));
        };
        Ok(ExprKind::Literal(
            Value::Integer(value),
            if i32::try_from(value).is_ok() {
                Type::Int4
            } else {
                Type::Int8
            },
        ))
    }
    fn coalesce_index_key(&mut self) -> Result<(String, i32)> {
        let unsupported = || {
            SqlError::new(
                "0A000",
                "COALESCE index keys require an integer column and int4 literal",
            )
        };
        self.expect("(")?;
        let column = self.identifier()?;
        self.expect(",")?;
        let fallback = match self.expr(0)?.kind {
            ExprKind::Literal(Value::Integer(value), Type::Int4) => value,
            ExprKind::Cast(inner, Type::Int4, ..) => match inner.kind {
                ExprKind::Literal(Value::Text(text), Type::Unknown) => {
                    super::integer::input(&text, Type::Int4)?
                }
                ExprKind::Literal(Value::Integer(value), Type::Int4) => value,
                _ => return Err(unsupported()),
            },
            _ => return Err(unsupported()),
        };
        self.expect(")")?;
        Ok((column, i32::try_from(fallback).map_err(|_| unsupported())?))
    }

    fn function_call(&mut self, name: String) -> Result<ExprKind> {
        let mut result = self.call_arguments(name)?;
        if let ExprKind::Call(name, args) = &mut result {
            if matches!(name.as_str(), "rank" | "percentile_disc") && self.eat("within") {
                self.expect("group")?;
                self.expect("(")?;
                self.expect("order")?;
                self.expect("by")?;
                let direct = args.len();
                loop {
                    args.push(self.expr(0)?);
                    self.eat("asc");
                    if self.eat("nulls") {
                        self.expect("last")?;
                    }
                    if !self.eat(",") {
                        break;
                    }
                }
                self.expect(")")?;
                if direct == 0
                    || direct * 2 != args.len()
                    || (name == "percentile_disc" && direct != 1)
                {
                    return Err(SqlError::new(
                        "42883",
                        "incorrect number of arguments for ordered-set aggregate",
                    ));
                }
                name.insert(0, '\0');
            }
        }
        if let ExprKind::Call(name, args) = &result {
            if self.is("over") || aggregate::builtin_name(name) {
                if let Some(pos) = args.iter().find_map(Expr::set_position) {
                    let message = if self.is("over") {
                        "window function calls cannot contain set-returning function calls"
                    } else {
                        "aggregate function calls cannot contain set-returning function calls"
                    };
                    return Err(Expr::set_error(message, pos));
                }
            }
        }
        // An empty window needs no ordering plan. Parse it before the
        // infix tail so it can itself be an arithmetic operand.
        if matches!(&result,ExprKind::Call(name,args) if name=="row_number" && args.is_empty())
            && self.is("over")
            && matches!(self.tokens.get(self.cursor+1..self.cursor+3),
                Some([Token {kind:TokenKind::Symbol(a),..},Token {kind:TokenKind::Symbol(b),..}]) if a=="(" && b==")")
        {
            self.cursor += 3;
            return Ok(ExprKind::Call("\0row_number".into(), Vec::new()));
        }
        if !self.is("filter")
            || !matches!(self.tokens.get(self.cursor+1).map(|t|&t.kind),Some(TokenKind::Symbol(s)) if s=="(")
        {
            return Ok(result);
        }
        let position = self.tokens[self.cursor].position;
        let ExprKind::Call(name, mut args) = result else {
            return Err(SqlError::new("0A000", "unsupported FILTER expression").at(position));
        };
        if !aggregate::builtin_name(&name)
            && name != "\0distinct_count"
            && !name.starts_with("\0array_")
        {
            return Err(SqlError::new(
                "42809",
                format!("FILTER specified, but {name} is not an aggregate function"),
            )
            .at(position));
        }
        self.cursor += 1;
        self.expect("(")?;
        self.expect("where")?;
        args.push(self.expr(0)?);
        self.expect(")")?;
        Ok(ExprKind::Call(format!("\0filtered.{name}"), args))
    }

    // Other SQL and procedural parsers consume these symbols separately.
    fn named_argument_marker(&self) -> bool {
        let Some([left, right]) = self.tokens.get(self.cursor + 1..self.cursor + 3) else {
            return false;
        };
        left.end + 1 == right.position
            && matches!((&left.kind, &right.kind),
            (TokenKind::Symbol(a), TokenKind::Symbol(b))
                if matches!((a.as_str(), b.as_str()), (":", "=") | ("=", ">")))
    }

    fn named_arguments(&mut self, name: String) -> Result<ExprKind> {
        let names_by_slot: &[&str] = match name.as_str() {
            "random_normal" => &["mean", "stddev"],
            "random" => &["min", "max"],
            "pg_clear_relation_stats" => &["schemaname", "relname"],
            "pg_clear_attribute_stats" => &["schemaname", "relname", "attname", "inherited"],
            _ => &["years", "months", "weeks", "days", "hours", "mins", "secs"],
        };
        let position = self.tokens[self.cursor - 2].position;
        let mut fields = vec![None; names_by_slot.len()];
        let mut supplied = Vec::new();
        let mut names = std::collections::BTreeSet::new();
        if !self.eat(")") {
            loop {
                let key = if self.at_identifier() && self.named_argument_marker() {
                    let key = self.identifier()?;
                    if !names.insert(key.clone()) {
                        return Err(SqlError::new(
                            "42601",
                            format!("argument name \"{key}\" used more than once"),
                        )
                        .at(self.tokens[self.cursor - 1].position));
                    }
                    self.cursor += 2;
                    Some(key)
                } else {
                    if !names.is_empty() {
                        return Err(self.fail("positional argument cannot follow named argument"));
                    }
                    None
                };
                supplied.push((key, self.expr(0)?));
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        let mut indices = Vec::new();
        for (i, (key, _)) in supplied.iter().enumerate() {
            let index = match key {
                Some(key) => names_by_slot.iter().position(|&n| n == key),
                None => (i < fields.len()).then_some(i),
            };
            let Some(index) = index.filter(|n| !indices.contains(n)) else {
                let signature = supplied
                    .iter()
                    .map(|(key, arg)| {
                        let ty = match arg.kind {
                            ExprKind::Literal(_, ty) | ExprKind::Cast(_, ty, ..) => {
                                ty.display_name()
                            }
                            _ => "unknown",
                        };
                        match key {
                            Some(key) => format!("{key} => {ty}"),
                            None => ty.to_string(),
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(SqlError::new("42883", format!("function {name}({signature}) does not exist"))
                    .at(position).hint("No function matches the given name and argument types. You might need to add explicit type casts."));
            };
            indices.push(index);
        }
        for (index, (_, arg)) in indices.into_iter().zip(supplied) {
            fields[index] = Some(arg);
        }
        if matches!(
            name.as_str(),
            "pg_clear_relation_stats" | "pg_clear_attribute_stats"
        ) && fields.iter().any(Option::is_none)
        {
            return Err(
                SqlError::new("42883", format!("{name} requires all named arguments")).at(position),
            );
        }
        if name == "random" {
            if fields.iter().all(Option::is_none) {
                return Ok(ExprKind::Call(name, vec![]));
            }
            if fields.iter().any(Option::is_none) {
                return Err(SqlError::new("42883", "random requires both min and max").at(position));
            }
        }
        let args = fields
            .into_iter()
            .enumerate()
            .map(|(i, arg)| {
                arg.unwrap_or(Expr {
                    kind: ExprKind::Literal(
                        Value::Integer(i64::from(name == "random_normal" && i == 1)),
                        Type::Int4,
                    ),
                    position,
                })
            })
            .collect();
        Ok(ExprKind::Call(name, args))
    }

    fn call_arguments(&mut self, name: String) -> Result<ExprKind> {
        if matches!(
            name.as_str(),
            "make_interval"
                | "random_normal"
                | "random"
                | "pg_clear_relation_stats"
                | "pg_clear_attribute_stats"
        ) {
            return self.named_arguments(name);
        }
        if self.is("variadic") && super::ranges::multirange::builtin(&name).is_some() {
            self.cursor += 1;
            let array = self.expr(0)?;
            self.expect(")")?;
            return Ok(ExprKind::Call(format!("\0variadic.{name}"), vec![array]));
        }
        // These internal names contain NUL and cannot be SQL identifiers.
        if matches!(
            name.as_str(),
            "format" | "concat" | "concat_ws" | "satisfies_hash_partition"
        ) && !self.is(")")
        {
            let mut args = Vec::new();
            loop {
                let variadic = self.eat("variadic");
                args.push(self.expr(0)?);
                if variadic {
                    self.expect(")")?;
                    return Ok(ExprKind::Call(format!("\0variadic.{name}"), args));
                }
                if self.eat(")") {
                    return Ok(ExprKind::Call(name, args));
                }
                self.expect(",")?;
            }
        }
        if name == "array_agg" {
            let value = self.expr(0)?;
            if self.eat("order") {
                self.expect("by")?;
                let key = self.expr(0)?;
                let desc = self.eat("desc");
                if !desc {
                    self.eat("asc");
                }
                let first = if self.eat("nulls") {
                    if self.eat("first") {
                        true
                    } else {
                        self.expect("last")?;
                        false
                    }
                } else {
                    desc
                };
                self.expect(")")?;
                let mode = match (desc, first) {
                    (false, false) => "\0array_asc_last",
                    (false, true) => "\0array_asc_first",
                    (true, false) => "\0array_desc_last",
                    (true, true) => "\0array_desc_first",
                };
                return Ok(ExprKind::Call(mode.into(), vec![value, key]));
            }
            self.expect(")")?;
            return Ok(ExprKind::Call(name, vec![value]));
        }
        if name == "count" {
            if self.eat("distinct") {
                let value = self.expr(0)?;
                self.expect(")")?;
                return Ok(ExprKind::Call("\0distinct_count".into(), vec![value]));
            }
            // Reserve the zero-argument aggregate for COUNT(*).
            if self.eat("*") {
                self.expect(")")?;
                return Ok(ExprKind::Call(name, Vec::new()));
            }
            if self.is(")") {
                return Err(SqlError::new(
                    "42809",
                    "count(*) must be used to call a parameterless aggregate",
                ));
            }
        }
        if name == "parse_ident" && !self.is(")") {
            let mut args = vec![self.expr(0)?];
            if self.eat(",") {
                if self.is("strict")
                    && self
                        .tokens
                        .get(self.cursor + 1)
                        .is_some_and(|t| matches!(&t.kind, TokenKind::Symbol(s) if s == "="))
                {
                    self.cursor += 1;
                    self.expect("=")?;
                    self.expect(">")?;
                }
                args.push(self.expr(0)?);
            }
            self.expect(")")?;
            return Ok(ExprKind::Call(name, args));
        }
        let mut explicit = false;
        let args = self.arguments_with_variadic(&mut explicit)?;
        let label = if explicit {
            format!("\0variadic.{name}")
        } else {
            name
        };
        Ok(ExprKind::Call(label, args))
    }

    fn arguments(&mut self) -> Result<Vec<Expr>> {
        let mut explicit = false;
        let args = self.arguments_with_variadic(&mut explicit)?;
        if explicit {
            return Err(self.fail("unexpected VARIADIC argument"));
        }
        Ok(args)
    }

    fn arguments_with_variadic(&mut self, explicit: &mut bool) -> Result<Vec<Expr>> {
        let mut values = Vec::new();
        if self.eat(")") {
            return Ok(values);
        }
        loop {
            *explicit = self.eat("variadic");
            values.push(self.expr(0)?);
            if self.eat(")") {
                break;
            }
            if *explicit {
                return Err(self.fail("VARIADIC argument must be last"));
            }
            self.expect(",")?;
        }
        Ok(values)
    }
    fn optional_relation_alias(&mut self) -> Result<Option<String>> {
        if self.eat("as") {
            return self.identifier().map(Some);
        }
        let implicit = match self.tokens.get(self.cursor).map(|token| &token.kind) {
            Some(TokenKind::Quoted(_)) => true,
            Some(TokenKind::Word(word)) => {
                !super::keywords::COL_ID_FORBIDDEN.contains(&word.as_str())
            }
            _ => false,
        };
        if implicit {
            self.identifier().map(Some)
        } else {
            Ok(None)
        }
    }

    // Reuse the bounded UNION ALL executor for constant VALUES tables.
    fn values_query(&mut self, lateral: bool) -> Result<Select> {
        let mut rows = Vec::new();
        let mut types = Vec::new();
        loop {
            if rows.len() == 512 {
                return Err(SqlError::new("54000", "VALUES row limit exceeded"));
            }
            self.expect("(")?;
            let (args, memberships) = if lateral {
                (self.arguments()?, Vec::new())
            } else {
                // Each VALUES row is its own query arm, so a scalar subquery
                // belongs to the arm rather than the surrounding SELECT.
                let outer = self.memberships.replace(Vec::new());
                let args = self.arguments()?;
                let nested = std::mem::replace(&mut self.memberships, outer).unwrap();
                (args, nested)
            };
            if args.is_empty() || !rows.is_empty() && args.len() != types.len() {
                return Err(self.fail("VALUES lists must all be the same length"));
            }
            let mut items = Vec::new();
            for (i, arg) in args.into_iter().enumerate() {
                arg.require_scalar("VALUES")?;
                let inferred;
                let mut inner = &arg;
                let mut cast = None;
                let ty = loop {
                    // A lateral row can reference preceding FROM columns.
                    // Its types and coercions are resolved together at bind time.
                    if lateral {
                        break &Type::Unknown;
                    }
                    match &inner.kind {
                        ExprKind::Cast(expr, ty, ..) => {
                            cast.get_or_insert(ty);
                            inner = expr;
                        }
                        ExprKind::UnaryPlus(expr) | ExprKind::UnaryMinus(expr) => inner = expr,
                        ExprKind::Literal(_, literal) => break cast.unwrap_or(literal),
                        ExprKind::Call(name, args)
                            if name == "point"
                                && args.len() == 2
                                && args.iter().all(|e| matches!(e.kind, ExprKind::Literal(..))) =>
                        {
                            break cast.unwrap_or(&super::geometry::spatial::POINT);
                        }
                        ExprKind::Call(name, args)
                            if name == "int4range"
                                && args.len() == 2
                                && args.iter().all(|e| matches!(e.kind, ExprKind::Literal(..))) =>
                        {
                            break cast.unwrap_or(&Type::Int4Range);
                        }
                        ExprKind::Row(_) => break cast.unwrap_or(&Type::Record),
                        ExprKind::ScalarSelect(_) => break cast.unwrap_or(&Type::Unknown),
                        _ => {
                            let bound = super::bind::bind_with_context(
                                inner,
                                &[],
                                BindingContext {
                                    enums: self.enums,
                                    search_path: self.search_path,
                                    ..Default::default()
                                },
                            )?;
                            if super::bind::volatile(&bound) {
                                return Err(SqlError::new(
                                    "0A000",
                                    "volatile VALUES expressions are unsupported",
                                ));
                            }
                            if let ExprKind::Binary(op, a, b) = &inner.kind {
                                if matches!(op.as_str(), "+" | "-" | "*" | "/" | "%")
                                    && matches!(a.kind, ExprKind::Literal(Value::Integer(_), _))
                                    && matches!(b.kind, ExprKind::Literal(Value::Integer(_), _))
                                {
                                    super::bind::evaluate(&bound, &[], &[], Default::default())?;
                                }
                            }
                            inferred = bound.ty;
                            break cast.unwrap_or(&inferred);
                        }
                    }
                };
                if rows.is_empty() {
                    types.push(*ty);
                } else if types[i] == Type::Unknown {
                    types[i] = *ty;
                } else if matches!(
                    types[i],
                    Type::Int2 | Type::Int4 | Type::Int8 | Type::Numeric
                ) && matches!(ty, Type::Int2 | Type::Int4 | Type::Int8 | Type::Numeric)
                    && (types[i] == Type::Numeric || *ty == Type::Numeric)
                {
                    types[i] = Type::Numeric;
                } else if (types[i] == Type::Float8 || *ty == Type::Float8)
                    && [types[i], *ty].iter().all(|t| {
                        matches!(
                            t,
                            Type::Float4
                                | Type::Float8
                                | Type::Numeric
                                | Type::Int2
                                | Type::Int4
                                | Type::Int8
                        )
                    })
                {
                    types[i] = Type::Float8;
                } else if types[i] != *ty && *ty != Type::Unknown {
                    return Err(SqlError::new(
                        "0A000",
                        "mixed VALUES types are not supported",
                    ));
                }
                items.push(Item::Expr(arg, Some(format!("column{}", i + 1))));
            }
            rows.push(Select {
                distinct_on: Default::default(),
                distinct: false,
                unions: vec![],
                exists_keys: None,
                array_probe: false,
                memberships,
                items,
                sources: vec![],
                filter: None,
                group_by: vec![],
                having: None,
                order: vec![],
                limit: None,
                with_ties: false,
                offset: None,
            });
            if !self.eat(",") {
                break;
            }
        }
        // VALUES resolves each column across all rows before folding UNION ALL.
        for row in &mut rows {
            for (item, ty) in row.items.iter_mut().zip(&types) {
                let Item::Expr(expr, _) = item else {
                    unreachable!()
                };
                if *ty == Type::Float8
                    || *ty != Type::Unknown
                        && matches!(expr.kind, ExprKind::Literal(_, Type::Unknown))
                    || *ty == Type::Numeric
                        && matches!(
                            expr.kind,
                            ExprKind::Literal(_, Type::Int2 | Type::Int4 | Type::Int8)
                        )
                {
                    expr.kind = ExprKind::Cast(Box::new(expr.clone()), *ty, None, None);
                }
            }
        }
        let mut rows = rows.into_iter();
        let mut query = rows.next().unwrap();
        query.unions = rows.map(|row| (SetOp::Union(true), row)).collect();
        Ok(query)
    }

    fn column_aliases(&mut self, has_alias: bool) -> Result<Vec<String>> {
        let mut labels = Vec::new();
        if has_alias && self.eat("(") {
            loop {
                labels.push(self.identifier()?);
                if !self.eat(",") {
                    break;
                }
            }
            self.expect(")")?;
        }
        Ok(labels)
    }

    fn derived_source(&mut self, query: Select, alias: Option<String>) -> Result<Source> {
        let labels = self.column_aliases(alias.is_some())?;
        Ok(Source::Derived(
            Box::new(query),
            alias,
            DerivedMode::Table,
            labels,
        ))
    }

    fn table_arguments(&mut self) -> Result<Vec<Expr>> {
        let args = self.arguments()?;
        if let Some(pos) = args.iter().find_map(Expr::set_position) {
            return Err(SqlError::new(
                "0A000",
                "set-returning functions must appear at top level of FROM",
            )
            .at(pos));
        }
        Ok(args)
    }
    fn source_atom(&mut self, nesting: usize) -> Result<Source> {
        if self.eat("(") {
            if self.is("values") || self.is("table") || self.is("select") {
                return self.subquery_source(false);
            }
            let source = self.joined_source(nesting + 1)?;
            self.expect(")")?;
            if !matches!(source, Source::Join(..) | Source::Using(..)) {
                return Err(self.fail("expected joined table"));
            }
            if self.optional_relation_alias()?.is_some() {
                return Err(SqlError::new(
                    "0A000",
                    "aliases on joined table groups are not supported",
                ));
            }
            return Ok(source);
        }
        self.named_source()
    }

    fn subquery_source(&mut self, lateral: bool) -> Result<Source> {
        let values = self.eat("values");
        let query = if values && lateral {
            let outer = self.memberships.take();
            let rows = self.values_query(true)?;
            self.memberships = outer;
            rows
        } else if values {
            self.values_query(false)?
        } else if self.eat("table") {
            Self::all_columns(self.table_scan()?)
        } else {
            self.expect("select")?;
            self.nested_select()?
        };
        self.expect(")")?;
        let alias = self.optional_relation_alias()?;
        let mut derived = self.derived_source(query, alias)?;
        if self.is("tablesample") {
            return Err(self.syntax());
        }
        if lateral {
            let Source::Derived(_, _, mode, _) = &mut derived else {
                unreachable!()
            };
            *mode = if values {
                DerivedMode::LateralValues
            } else {
                DerivedMode::Lateral
            };
        }
        Ok(derived)
    }

    fn query_relation(&mut self) -> Result<RelationName> {
        let index = self.cursor;
        let mut name = self.relation_name()?;
        name.position = Some(self.tokens[index].position);
        Ok(name)
    }

    fn only_relation(&mut self) -> Result<RelationName> {
        let wrapped = self.eat("(");
        let name = self.query_relation()?;
        if wrapped {
            self.expect(")")?;
        }
        if self.is("*") {
            return Err(self.fail("syntax error at or near \"*\""));
        }
        Ok(name)
    }

    // A trailing star explicitly requests the default scan of the
    // relation and its descendants. ONLY uses a distinct source.
    fn inheritance_marker(&mut self) -> Result<()> {
        if self.eat("*") && self.is("*") {
            return Err(self.fail("syntax error at or near \"*\""));
        }
        Ok(())
    }

    fn table_scan(&mut self) -> Result<Source> {
        if self.eat("only") {
            return Ok(Source::Only(self.only_relation()?, None));
        }
        let name = self.query_relation()?;
        self.inheritance_marker()?;
        Ok(Source::Table(name, None))
    }

    fn named_source(&mut self) -> Result<Source> {
        if self.eat("only") {
            return Ok(Source::Only(
                self.only_relation()?,
                self.optional_relation_alias()?,
            ));
        }
        let lateral = self.eat("lateral");
        let name = self.query_relation()?;
        if self.eat("(") {
            if name.catalog_visible() {
                let function = match name.name.as_str() {
                    "pg_input_error_info" => Some(TableFunction::InputErrorInfo),
                    "pg_get_catalog_foreign_keys" => Some(TableFunction::CatalogForeignKeys),
                    "pg_restore_attribute_stats" if lateral => {
                        Some(TableFunction::RestoreAttributeStats)
                    }
                    other => TableFunction::single_column(other),
                };
                if let Some(mut function) = function {
                    let args = self.table_arguments()?;
                    if matches!(function, TableFunction::Unnest) && self.eat("with") {
                        self.expect("ordinality")?;
                        function = TableFunction::UnnestOrdinality;
                    }
                    let alias = self.optional_relation_alias()?;
                    let labels = self.column_aliases(alias.is_some())?;
                    return Ok(Source::TableFunction(
                        function,
                        args,
                        alias.unwrap_or(name.name),
                        labels,
                    ));
                }
            }
            if lateral && name.name != "generate_series" && name.schema.is_none() {
                let args = self.table_arguments()?;
                let alias = self.optional_relation_alias()?;
                let labels = self.column_aliases(alias.is_some())?;
                return Ok(Source::TableFunction(
                    TableFunction::Routine(name.name.clone()),
                    args,
                    alias.unwrap_or(name.name),
                    labels,
                ));
            }
            if name.catalog_visible()
                && super::functions::named(&name.name)
                    == Some(super::functions::Function::ShmemAllocationsNuma)
            {
                if !self.table_arguments()?.is_empty() {
                    return Err(SqlError::new(
                        "42883",
                        format!("{} requires no arguments", name.name),
                    ));
                }
                let alias = self.optional_relation_alias()?.unwrap_or(name.name);
                return Ok(Source::Table(
                    RelationName::new(Some("pg_catalog".into()), super::regclass::NUMA_VIEW.into()),
                    Some(alias),
                ));
            }
            if name.catalog_visible()
                && matches!(
                    name.name.as_str(),
                    "pg_partition_ancestors" | "pg_partition_tree"
                )
            {
                let args = self.table_arguments()?;
                if self.eat("with") {
                    self.expect("ordinality")?;
                    let alias = self.optional_relation_alias()?;
                    let labels = self.column_aliases(alias.is_some())?;
                    return Ok(Source::PartitionOrdinal(
                        name.name.clone(),
                        args,
                        alias.unwrap_or(name.name),
                        labels,
                    ));
                }
                let source = Source::Function(name.name, args);
                if let Some(alias) = self.optional_relation_alias()? {
                    return self.derived_source(Self::all_columns(source), Some(alias));
                }
                return Ok(source);
            }
            if name.catalog_visible() && name.name == "generate_series" {
                let args = self.table_arguments()?;
                let alias = self.optional_relation_alias()?;
                let source = Source::Series(alias.clone().unwrap_or(name.name), args);
                if alias.is_some() && self.is("(") {
                    return self.derived_source(Self::all_columns(source), alias);
                }
                return Ok(source);
            }
            if name.schema.is_some() {
                return Err(SqlError::new(
                    "0A000",
                    "qualified function names are not supported",
                ));
            }
            if name.name == "parse_ident" {
                // A scalar function in FROM supplies a single row under its alias.
                let position = self.tokens[self.cursor - 1].position;
                let expr = Expr {
                    position,
                    kind: self.function_call(name.name.clone())?,
                };
                let alias = self.optional_relation_alias()?.unwrap_or(name.name);
                return Ok(Source::Derived(
                    Box::new(Select {
                        distinct_on: Default::default(),
                        distinct: false,
                        unions: Vec::new(),
                        exists_keys: None,
                        array_probe: false,
                        memberships: Vec::new(),
                        items: vec![Item::Expr(expr, Some(alias.clone()))],
                        sources: Vec::new(),
                        filter: None,
                        group_by: Vec::new(),
                        having: None,
                        order: Vec::new(),
                        limit: None,
                        with_ties: false,
                        offset: None,
                    }),
                    Some(alias),
                    DerivedMode::Table,
                    Vec::new(),
                ));
            }
            let args = self.table_arguments()?;
            if name.name == "generate_subscripts" {
                let alias = self.optional_relation_alias()?;
                let labels = self.column_aliases(alias.is_some())?;
                if labels.len() > 1 {
                    return Err(self.fail("generate_subscripts has one column"));
                }
                return Ok(Source::Subscripts(
                    labels.into_iter().next().or(alias).unwrap_or(name.name),
                    args,
                ));
            }
            if !args.is_empty() {
                let alias = self.optional_relation_alias()?;
                let labels = self.column_aliases(alias.is_some())?;
                return Ok(Source::TableFunction(
                    TableFunction::Routine(name.name.clone()),
                    args,
                    alias.unwrap_or(name.name),
                    labels,
                ));
            }
            Ok(Source::Function(name.name, args))
        } else if lateral {
            Err(self.fail("expected a lateral function call"))
        } else {
            self.inheritance_marker()?;
            let alias = self.optional_relation_alias()?;
            if alias.is_some() && self.is("(") {
                return self.derived_source(Self::all_columns(Source::Table(name, None)), alias);
            }
            if self.eat("tablesample") {
                let index = self.cursor;
                let method = self.identifier()?;
                let method = match method.as_str() {
                    "system" => SampleMethod::System,
                    "bernoulli" => SampleMethod::Bernoulli,
                    _ => {
                        return Err(SqlError::new(
                            "42704",
                            format!("tablesample method {method} does not exist"),
                        )
                        .at(self.tokens[index].position));
                    }
                };
                self.expect("(")?;
                let mut args = vec![self.expr(0)?];
                self.expect(")")?;
                if self.eat("repeatable") {
                    self.expect("(")?;
                    args.push(self.expr(0)?);
                    self.expect(")")?;
                }
                return Ok(Source::Sample(name, alias, method, args));
            }
            Ok(Source::Table(name, alias))
        }
    }

    fn joined_source(&mut self, nesting: usize) -> Result<Source> {
        fn join_depth(source: &Source) -> usize {
            match source {
                Source::Join(left, right, ..) | Source::Using(left, right, ..) => {
                    1 + join_depth(left).max(join_depth(right))
                }
                _ => 0,
            }
        }
        if nesting > 64 {
            return Err(SqlError::new("54000", "join nesting limit exceeded"));
        }
        let mut source = self.source_atom(nesting)?;
        let mut depth = join_depth(&source);
        while self.is("join")
            || self.is("cross")
            || self.is("natural")
            || self.is("inner")
            || self.is("left")
            || self.is("full")
        {
            if self.is("cross") && nesting == 0 {
                let checkpoint = self.cursor;
                self.cursor += 1;
                if self.eat("join") && self.eat("lateral") && self.is("(") {
                    self.cursor = checkpoint;
                    break;
                }
                self.cursor = checkpoint;
            }
            let position = self.tokens[self.cursor].position;
            let cross = self.eat("cross");
            let natural = !cross && self.eat("natural");
            let join_type = if cross {
                JoinType::Cross
            } else if self.eat("full") {
                self.eat("outer");
                JoinType::Full
            } else if self.eat("left") {
                self.eat("outer");
                JoinType::Left
            } else {
                self.eat("inner");
                JoinType::Inner
            };
            self.expect("join")?;
            let right = self.source_atom(nesting)?;
            depth = 1 + depth.max(join_depth(&right));
            if depth > 64 {
                return Err(SqlError::new("54000", "join nesting limit exceeded"));
            }
            source = if cross {
                if self.is("on") || self.is("using") {
                    return Err(self.syntax_at(self.cursor));
                }
                let on = Expr {
                    position,
                    kind: ExprKind::Literal(Value::Bool(true), Type::Bool),
                };
                Source::Join(Box::new(source), Box::new(right), on, join_type)
            } else if natural || self.eat("using") {
                let keys = if natural {
                    None
                } else {
                    self.expect("(")?;
                    let mut keys = vec![self.identifier()?];
                    while self.eat(",") {
                        keys.push(self.identifier()?);
                    }
                    self.expect(")")?;
                    Some(keys)
                };
                Source::Using(Box::new(source), Box::new(right), keys, join_type)
            } else {
                self.expect("on")?;
                Source::Join(Box::new(source), Box::new(right), self.expr(0)?, join_type)
            };
        }
        Ok(source)
    }

    fn expand_values_cte(
        outer: &mut Select,
        name: String,
        labels: Vec<String>,
        values: Select,
    ) -> Result<()> {
        // Copy only literal rows with signs and built-in casts. Calls would
        // require a shared materialization to ensure once-only evaluation.
        fn literal(expr: &Expr) -> bool {
            match &expr.kind {
                ExprKind::Literal(..) => true,
                ExprKind::UnaryPlus(inner)
                | ExprKind::UnaryMinus(inner)
                | ExprKind::Cast(
                    inner,
                    Type::Int2
                    | Type::Int4
                    | Type::Int8
                    | Type::Numeric
                    | Type::NumericModified { .. }
                    | Type::Float4
                    | Type::Float8
                    | Type::Text
                    | Type::Bool,
                    ..,
                ) => literal(inner),
                _ => false,
            }
        }
        fn sources(query: &mut Select) -> Result<&mut [Source]> {
            if query.sources.is_empty()
                || !query.unions.is_empty()
                || !query.memberships.is_empty()
                || query.exists_keys.is_some()
            {
                return Err(SqlError::new("0A000", "expected direct VALUES scans"));
            }
            Ok(&mut query.sources)
        }
        let mut pending: Vec<_> = sources(outer)?.iter_mut().collect();
        let mut scans = Vec::new();
        while let Some(source) = pending.pop() {
            match source {
                // Column alias lists use a SELECT * wrapper. Keep it so
                // partial aliases inherit the remaining CTE labels.
                Source::Derived(inner, _, DerivedMode::Table, _) => pending.extend(sources(inner)?),
                Source::Join(left, right, ..) | Source::Using(left, right, ..) => {
                    pending.push(left);
                    pending.push(right);
                }
                Source::Table(table, _) if table.schema.is_none() && table.name == name => {
                    if scans.len() == 8 {
                        return Err(SqlError::new("54000", "VALUES scan limit exceeded"));
                    }
                    scans.push(source);
                }
                _ => return Err(SqlError::new("0A000", "expected direct VALUES scans")),
            }
        }
        let first = scans.pop().unwrap();
        if !scans.is_empty()
            && !std::iter::once(&values)
                .chain(values.unions.iter().map(|(_, row)| row))
                .flat_map(|row| &row.items)
                .all(|item| matches!(item, Item::Expr(expr, _) if literal(expr)))
        {
            return Err(SqlError::new(
                "0A000",
                "repeated VALUES scans require literals",
            ));
        }
        let replace = |source: &mut Source, query| {
            let Source::Table(_, alias) = source else {
                unreachable!()
            };
            *source = Source::Derived(
                Box::new(query),
                Some(alias.take().unwrap_or_else(|| name.clone())),
                DerivedMode::Table,
                labels.clone(),
            );
        };
        for source in scans {
            replace(source, values.clone());
        }
        replace(first, values);
        Ok(())
    }

    // A chain of single consumers can be lowered to derived scans without
    // copying or evaluating any volatile CTE more than once.
    fn cte_chain(mut inputs: Vec<Source>, mut outer: Select) -> Result<Select> {
        let invalid = || {
            SqlError::new(
                "0A000",
                "expected a single direct scan of the previous WITH query",
            )
        };
        if inputs.len() > 6 {
            return Err(SqlError::new("54000", "WITH scan nesting limit exceeded"));
        }
        if !outer.unions.is_empty() || !outer.memberships.is_empty() {
            return Err(invalid());
        }
        let mut consumer = &mut outer;
        while let Some(input) = inputs.pop() {
            let Source::Derived(query, Some(name), ..) = input else {
                unreachable!()
            };
            let [Source::Table(table, alias)] = consumer.sources.as_mut_slice() else {
                return Err(invalid());
            };
            if table.schema.is_some() || table.name != name {
                return Err(invalid());
            }
            let alias = alias.take().unwrap_or(name);
            consumer.sources[0] =
                Source::Derived(query, Some(alias), DerivedMode::Table, Vec::new());
            let Source::Derived(next, ..) = &mut consumer.sources[0] else {
                unreachable!()
            };
            consumer = next;
        }
        Ok(outer)
    }

    fn nonrecursive_ctes(&mut self) -> Result<Statement> {
        let mut names = std::collections::BTreeSet::new();
        let mut sources = Vec::new();
        let mut independent = true;
        loop {
            let name = self.identifier()?;
            if !names.insert(name.clone()) {
                return Err(SqlError::new("42712", "duplicate WITH query name"));
            }
            let mut labels = Vec::new();
            if sources.is_empty() && self.eat("(") {
                loop {
                    labels.push(self.identifier()?);
                    if !self.eat(",") {
                        break;
                    }
                }
                self.expect(")")?;
            }
            self.expect("as")?;
            self.expect("(")?;
            if sources.is_empty() && self.is("insert") {
                let write = self.statement()?;
                let returning = match &write {
                    Statement::Insert(_, _, _, r, ..) | Statement::InsertSelect(_, _, _, r, _) => r,
                    _ => return Err(SqlError::new("0A000", "expected INSERT in WITH query")),
                };
                if returning.is_empty() {
                    return Err(SqlError::new(
                        "0A000",
                        format!(r#"WITH query "{name}" does not have a RETURNING clause"#),
                    ));
                }
                self.expect(")")?;
                let mut consumer = if self.is("insert") {
                    self.statement()?
                } else {
                    self.expect("select")?;
                    Statement::Select(self.select()?)
                };
                let invalid =
                    || SqlError::new("0A000", "expected one direct SELECT from the INSERT result");
                let outer = match &mut consumer {
                    Statement::Select(select) => select,
                    Statement::InsertSelect(_, _, select, _, None) => select.as_mut(),
                    _ => return Err(invalid()),
                };
                let [Source::Table(table, alias)] = outer.sources.as_mut_slice() else {
                    return Err(invalid());
                };
                if table.schema.is_some()
                    || table.name != name
                    || !outer.memberships.is_empty()
                    || !outer.unions.is_empty()
                    || outer.exists_keys.is_some()
                {
                    return Err(invalid());
                }
                outer.sources[0] = Source::Working(alias.take().unwrap_or(name));
                return Ok(Statement::InsertCte(
                    Box::new(write),
                    labels,
                    Box::new(consumer),
                ));
            }
            if !labels.is_empty() {
                self.expect("values")?;
                let values = self.values_query(false)?;
                self.expect(")")?;
                self.expect("select")?;
                let mut outer = self.select()?;
                Self::expand_values_cte(&mut outer, name, labels, values)?;
                return Ok(Statement::Select(outer));
            }
            self.expect("select")?;
            let query = self.nested_select()?;
            self.expect(")")?;
            let direct = self.is("select")
                && !self
                    .tokens
                    .get(self.cursor + 1)
                    .is_some_and(|token| matches!(&token.kind,TokenKind::Symbol(op) if op=="("));
            if sources.is_empty() && (direct || self.is("insert")) {
                let mut statement = if self.eat("select") {
                    Statement::Select(self.select()?)
                } else {
                    self.statement()?
                };
                let outer = match &mut statement {
                    Statement::Select(select) => select,
                    Statement::InsertSelect(_, _, select, _, None) => select.as_mut(),
                    _ => {
                        return Err(SqlError::new(
                            "0A000",
                            "expected INSERT SELECT from WITH query",
                        ));
                    }
                };
                for source in &outer.sources {
                    if let Source::Sample(table, ..) = source {
                        if table.schema.is_none() && table.name == name {
                            return Err(SqlError::new("0A000","TABLESAMPLE clause can only be applied to tables and materialized views").at(table.position.unwrap_or(1)));
                        }
                    }
                }
                let unsupported = || SqlError::new("0A000", "expected a single direct WITH scan");
                if !outer.unions.is_empty() || outer.sources.is_empty() || !outer.sources.iter().all(|source| {
                    matches!(source, Source::Table(table,_) if table.schema.is_none() && table.name == name)
                }) {
                    return Err(unsupported());
                }
                let sources = std::mem::take(&mut outer.sources);
                // A nested reference to this CTE must not fall through to a physical table.
                let mut names = std::collections::BTreeSet::new();
                super::engine::collect_query_sources(outer, &mut names)?;
                if names
                    .iter()
                    .any(|relation| relation.schema.is_none() && relation.name == name)
                {
                    return Err(unsupported());
                }
                if let [Source::Table(_, alias)] = sources.as_slice() {
                    outer.sources.push(Source::Derived(
                        Box::new(query),
                        Some(alias.clone().unwrap_or_else(|| name.clone())),
                        DerivedMode::Table,
                        Vec::new(),
                    ));
                } else {
                    // Reading the same catalog snapshot through aliases avoids
                    // cloning or re-running an arbitrary WITH body.
                    let source = query.projected_catalog().ok_or_else(unsupported)?;
                    for reference in sources {
                        let Source::Table(_, alias) = reference else {
                            unreachable!()
                        };
                        outer.sources.push(Source::Table(
                            source.clone(),
                            Some(alias.unwrap_or_else(|| name.clone())),
                        ));
                    }
                }
                return Ok(statement);
            }
            independent &= query.sources.iter().all(|source| match source {
                Source::Table(table, _) => table.schema.is_some() || !names.contains(&table.name),
                _ => false,
            });
            if !query.unions.is_empty() || !query.memberships.is_empty() {
                return Err(SqlError::new("0A000", "expected independent WITH inputs"));
            }
            sources.push(Source::Derived(
                Box::new(query),
                Some(name),
                DerivedMode::Scalar,
                Vec::new(),
            ));
            if !self.eat(",") {
                break;
            }
        }
        self.expect("select")?;
        if !self.is("(")
            || !self
                .tokens
                .get(self.cursor + 1)
                .is_some_and(|t| matches!(&t.kind,TokenKind::Word(w) if w=="select"))
        {
            let outer = self.select()?;
            return Self::cte_chain(sources, outer).map(Statement::Select);
        }
        if !independent {
            return Err(SqlError::new("0A000", "expected independent WITH inputs"));
        }
        let mut items = Vec::new();
        let mut used = std::collections::BTreeSet::new();
        loop {
            self.expect("(")?;
            self.expect("select")?;
            let position = self.tokens.get(self.cursor).map_or(1, |t| t.position);
            let field = self.identifier()?;
            self.expect("from")?;
            let name = self.identifier()?;
            if !names.contains(&name) {
                return Err(SqlError::new("0A000", "expected a WITH reference"));
            }
            used.insert(name.clone());
            self.expect(")")?;
            let expr = Expr {
                position,
                kind: ExprKind::Column(Some(name), field),
            };
            items.push(Item::Expr(expr, self.optional_relation_alias()?));
            if !self.eat(",") {
                break;
            }
        }
        if used != names {
            return Err(SqlError::new(
                "0A000",
                "unused WITH inputs are not supported",
            ));
        }
        Ok(Statement::Select(Select {
            distinct_on: Default::default(),
            distinct: false,
            unions: vec![],
            exists_keys: None,
            array_probe: false,
            memberships: vec![],
            items,
            sources,
            filter: None,
            group_by: vec![],
            having: None,
            order: vec![],
            limit: None,
            with_ties: false,
            offset: None,
        }))
    }

    fn recursive_select(&mut self) -> Result<Select> {
        let name = self.identifier()?;
        let mut labels = Vec::new();
        if self.eat("(") {
            loop {
                labels.push(self.identifier()?);
                if !self.eat(",") {
                    break;
                }
            }
            self.expect(")")?;
        }
        self.expect("as")?;
        self.expect("(")?;
        self.expect("select")?;
        let mut query = self.nested_select()?;
        self.expect(")")?;
        self.expect("select")?;
        let mut outer = self.select()?;
        let unsupported = || {
            SqlError::new(
                "0A000",
                "expected one recursive UNION and one direct CTE scan",
            )
        };
        if query.unions.len() != 1
            || !query.order.is_empty()
            || query.limit.is_some()
            || query.offset.is_some()
            || !query.memberships.is_empty()
            || !outer.memberships.is_empty()
            || !outer.unions.is_empty()
        {
            return Err(unsupported());
        }
        let [Source::Table(table, alias)] = outer.sources.as_slice() else {
            return Err(unsupported());
        };
        if table.schema.is_some() || table.name != name {
            return Err(unsupported());
        }
        let qualifier = alias.clone().unwrap_or_else(|| name.clone());
        fn mark(source: &mut Source, name: &str, depth: usize) -> Result<usize> {
            if depth > 64 {
                return Err(SqlError::new("54000", "join nesting limit exceeded"));
            }
            match source {
                Source::Table(table, alias) if table.schema.is_none() && table.name == name => {
                    *source = Source::Working(alias.take().unwrap_or_else(|| name.to_owned()));
                    Ok(1)
                }
                Source::Table(..) | Source::Only(..) => Ok(0),
                Source::Join(a, b, _, JoinType::Inner) => {
                    Ok(mark(a, name, depth + 1)? + mark(b, name, depth + 1)?)
                }
                _ => Err(SqlError::new(
                    "0A000",
                    "recursive terms require tables and inner joins",
                )),
            }
        }
        for source in &mut query.sources {
            if mark(source, &name, 0)? != 0 {
                return Err(SqlError::new(
                    "42P19",
                    "recursive reference in non-recursive term",
                ));
            }
        }
        let step = &mut query.unions[0].1;
        if !step.memberships.is_empty() {
            return Err(unsupported());
        }
        let mut references = 0;
        for source in &mut step.sources {
            references += mark(source, &name, 0)?;
        }
        if references > 1 {
            return Err(SqlError::new("42P19", "multiple recursive references"));
        }
        if references == 0 {
            return Err(unsupported());
        }
        outer.sources = vec![Source::Recursive(Box::new(query), labels, qualifier)];
        Ok(outer)
    }

    fn nested_select(&mut self) -> Result<Select> {
        if self.subquery_depth >= 6 || self.subquery_count >= 16 {
            return Err(SqlError::new("54000", "subquery limit exceeded"));
        }
        self.subquery_count += 1;
        self.subquery_depth += 1;
        let query = self.select();
        self.subquery_depth -= 1;
        query
    }

    fn window_order(&mut self) -> Result<Option<Box<WindowOrder>>> {
        let unsupported = || {
            SqlError::new(
                "0A000",
                "expected an empty window or a single ORDER BY column",
            )
        };
        if !self.eat("(") {
            return Err(unsupported());
        }
        if self.eat(")") {
            return Ok(None);
        }
        if !self.eat("order") {
            return Err(unsupported());
        }
        self.expect("by")?;
        let key = self.expr(0)?;
        if !matches!(key.kind, ExprKind::Column(..) | ExprKind::Binary(..)) {
            return Err(unsupported());
        }
        let descending = self.eat("desc");
        if !descending {
            self.eat("asc");
        }
        let nulls_first = if self.eat("nulls") {
            if self.eat("first") {
                true
            } else {
                self.expect("last")?;
                false
            }
        } else {
            descending
        };
        if !self.eat(")") {
            return Err(unsupported());
        }
        Ok(Some(Box::new(WindowOrder {
            rank: false,
            key,
            descending,
            nulls_first,
        })))
    }

    fn select_arm(&mut self) -> Result<Select> {
        self.project(None)
    }
    fn project(&mut self, into: Option<&mut Option<RelationName>>) -> Result<Select> {
        let outer = self.memberships.replace(Vec::new());
        let distinct = self.eat("distinct");
        let distinct_on = if distinct && self.eat("on") {
            self.expect("(")?;
            let keys = self.arguments()?;
            if keys.is_empty() {
                return Err(self.fail("expected DISTINCT ON expression"));
            }
            keys.into_boxed_slice()
        } else {
            if !distinct {
                self.eat("all");
            }
            Box::default()
        };
        let mut items = Vec::new();
        loop {
            if items.is_empty()
                && (self.cursor == self.tokens.len()
                    || self.is(";")
                    || self.is("from")
                    || (into.is_some() && self.is("into")))
            {
                if distinct {
                    return Err(self.syntax());
                }
                break;
            }
            if self.is("array")
                && self
                    .tokens
                    .get(self.cursor + 1)
                    .is_some_and(|token| matches!(&token.kind, TokenKind::Symbol(op) if op == "("))
            {
                let position = self.tokens[self.cursor].position;
                self.cursor += 2;
                self.expect("select")?;
                if let Some(kind) = self.array_prefix()? {
                    items.push(Item::Expr(
                        Expr { kind, position },
                        self.optional_relation_alias()?,
                    ));
                } else {
                    let query = self.nested_select()?;
                    self.expect(")")?;
                    let alias = self.optional_relation_alias()?;
                    if let Some(kind) = Self::array_rows(&query) {
                        items.push(Item::Expr(Expr { kind, position }, alias));
                    } else if matches!(
                        query.filter.as_ref().map(|e| &e.kind),
                        Some(ExprKind::ScalarArray(..))
                    ) {
                        items.push(Item::Expr(
                            Expr {
                                kind: self.array_probe(query)?,
                                position,
                            },
                            alias,
                        ));
                    } else if matches!(query.sources.as_slice(), [Source::Subscripts(..)]) {
                        items.push(Item::Subscripts(Box::new(query), alias, position));
                    } else {
                        let plans = self.memberships.as_mut().unwrap();
                        items.push(Item::ArraySelect(plans.len(), alias, position));
                        plans.push(query);
                    }
                }
            } else if self.eat("*") {
                items.push(Item::Star(None));
            } else if self
                .tokens
                .get(self.cursor + 1)
                .is_some_and(|t| matches!(&t.kind, TokenKind::Symbol(s) if s == "."))
                && self
                    .tokens
                    .get(self.cursor + 2)
                    .is_some_and(|t| matches!(&t.kind, TokenKind::Symbol(s) if s == "*"))
            {
                let name = self.identifier()?;
                self.cursor += 2;
                items.push(Item::Star(Some(name)));
            } else {
                let expr = self.expr(0)?;
                if matches!(&expr.kind, ExprKind::Call(name, _) if name=="\0row_number") {
                    items.push(Item::RowNumber(
                        self.optional_relation_alias()?,
                        expr.position,
                        None,
                    ));
                } else if matches!(&expr.kind, ExprKind::Call(name, args) if matches!(name.as_str(),"row_number"|"rank") && args.is_empty())
                {
                    let rank = matches!(&expr.kind,ExprKind::Call(name,_) if name=="rank");
                    if !self.eat("over") {
                        return Err(SqlError::new(
                            "42809",
                            format!(
                                "window function {} requires an OVER clause",
                                if rank { "rank" } else { "row_number" }
                            ),
                        )
                        .at(expr.position));
                    }
                    let mut window = self.window_order()?;
                    if rank {
                        window
                            .as_mut()
                            .ok_or_else(|| {
                                SqlError::new("0A000", "rank requires one ordering expression")
                            })?
                            .rank = true;
                    }
                    items.push(Item::RowNumber(
                        self.optional_relation_alias()?,
                        expr.position,
                        window,
                    ));
                } else if matches!(&expr.kind,ExprKind::Call(name,args) if name=="sum" &&
                    matches!(args.as_slice(),[Expr{kind:ExprKind::Call(f,a),..}] if f=="count" && a.is_empty()))
                    && self.eat("over")
                {
                    self.expect("(")?;
                    self.expect("partition")?;
                    self.expect("by")?;
                    let partition = self.expr(0)?;
                    self.expect("order")?;
                    self.expect("by")?;
                    let sort = self.expr(0)?;
                    self.eat("asc");
                    self.expect(")")?;
                    items.push(Item::Expr(
                        Expr {
                            kind: ExprKind::Call(
                                "\0sum_counts".into(),
                                vec![expr, partition, sort],
                            ),
                            position: self.tokens[self.cursor - 1].position,
                        },
                        self.optional_relation_alias()?,
                    ));
                } else if matches!(&expr.kind,ExprKind::Call(name,_) if name=="lag") {
                    if !self.eat("over") {
                        return Err(SqlError::new(
                            "42809",
                            "window function lag requires an OVER clause",
                        )
                        .at(expr.position));
                    }
                    let ExprKind::Call(_, mut args) = expr.kind else {
                        unreachable!()
                    };
                    let Some(arg) = args
                        .pop()
                        .filter(|arg| args.is_empty() && matches!(arg.kind, ExprKind::Column(..)))
                    else {
                        return Err(SqlError::new("0A000", "lag requires one input column"));
                    };
                    let order = self.window_order()?;
                    let alias = self.optional_relation_alias()?;
                    if let Some(order) = order {
                        items.push(Item::Lag(Box::new(arg), alias, expr.position, order));
                    } else {
                        items.push(Item::Expr(
                            Expr {
                                kind: ExprKind::Call("\0lag_plain".into(), vec![arg]),
                                position: expr.position,
                            },
                            alias,
                        ));
                    }
                } else if matches!(&expr.kind,ExprKind::Call(name,args) if name=="count" && args.is_empty())
                    && self.eat("over")
                {
                    self.expect("(")?;
                    self.expect(")")?;
                    items.push(Item::Expr(
                        Expr {
                            kind: ExprKind::Call("\0count_plain".into(), vec![]),
                            position: expr.position,
                        },
                        self.optional_relation_alias()?,
                    ));
                } else {
                    let alias = self.optional_relation_alias()?;
                    items.push(Item::Expr(expr, alias));
                }
            }
            if !self.eat(",") {
                break;
            }
        }
        if let Some(target) = into {
            if self.eat("into") {
                let temp = self.eat("temp") || self.eat("temporary");
                self.eat("table");
                let mut name = self.relation_name()?;
                if temp {
                    if name.schema.is_some() {
                        return Err(SqlError::new(
                            "42P16",
                            "temporary table cannot specify a schema",
                        ));
                    }
                    name.schema = Some("pg_temp".into());
                }
                if self.is("using") {
                    return Err(self.syntax());
                }
                *target = Some(name);
            }
        } else if self.eat("into") {
            self.eat("table");
            return Err(self.fail("SELECT ... INTO is not allowed here"));
        }
        let mut sources = Vec::new();
        if self.eat("from") {
            loop {
                if self.is("lateral")
                    && self
                        .tokens
                        .get(self.cursor + 1)
                        .is_some_and(|t| matches!(&t.kind,TokenKind::Symbol(s) if s=="("))
                {
                    self.cursor += 2;
                    sources.push(self.subquery_source(true)?);
                } else {
                    sources.push(self.joined_source(0)?);
                }
                if self.eat("cross") {
                    self.expect("join")?;
                    if !self.is("lateral") {
                        return Err(self.syntax());
                    }
                    continue;
                }
                if !self.eat(",") {
                    break;
                }
            }
        }
        let filter = if self.eat("where") {
            Some(self.expr(0)?)
        } else {
            None
        };
        // A sole set-returning target projects the rows of its function scan.
        if sources.is_empty() && filter.is_none() {
            if let [
                Item::Expr(
                    Expr {
                        kind: ExprKind::Call(name, args),
                        position,
                    },
                    alias,
                ),
            ] = items.as_mut_slice()
            {
                let table_function = TableFunction::single_column(name);
                if (name == "generate_series" || table_function.is_some())
                    && !args.iter().any(set_target)
                {
                    let args = std::mem::take(args);
                    sources.push(if let Some(function) = table_function {
                        Source::TableFunction(function, args, name.clone(), Vec::new())
                    } else {
                        Source::Series(name.clone(), args)
                    });
                    items[0] = Item::Expr(
                        Expr {
                            kind: ExprKind::Column(None, name.clone()),
                            position: *position,
                        },
                        alias.take(),
                    );
                } else if name == "pg_partition_ancestors" {
                    sources.push(Source::Function(name.clone(), std::mem::take(args)));
                    items[0] = Item::Expr(
                        Expr {
                            kind: ExprKind::Column(None, "relid".into()),
                            position: *position,
                        },
                        Some(alias.take().unwrap_or_else(|| name.clone())),
                    );
                }
            }
        }
        let mut group_by = Vec::new();
        if self.eat("group") {
            self.expect("by")?;
            let saved = self.cursor;
            let sets = self.eat("grouping") && self.eat("sets") && self.eat("(");
            if !sets {
                self.cursor = saved;
            }
            if self.eat("(") && self.eat(")") {
                if sets {
                    self.expect(")")?;
                }
                self.check_group_lock()?;
                return Err(SqlError::new(
                    "0A000",
                    "empty grouping sets are not supported",
                ));
            }
            self.cursor = saved;
            loop {
                if group_by.len() == 128 {
                    return Err(SqlError::new("54000", "group key limit exceeded"));
                }
                group_by.push(self.expr(0)?);
                if !self.eat(",") {
                    break;
                }
            }
        }
        let having = self.eat("having").then(|| self.expr(0)).transpose()?;
        Ok(Select {
            distinct,
            distinct_on,
            unions: Vec::new(),
            exists_keys: None,
            array_probe: false,
            memberships: std::mem::replace(&mut self.memberships, outer).unwrap(),
            items,
            sources,
            filter,
            group_by,
            having,
            order: Vec::new(),
            limit: None,
            with_ties: false,
            offset: None,
        })
    }

    fn for_update(&mut self, select: &Select) -> Result<bool> {
        if !self.eat("for") {
            return Ok(false);
        }
        self.expect("update")?;

        if !matches!(
            select.sources.as_slice(),
            [Source::Table(..) | Source::Only(..)]
        ) || select.distinct
            || !select.unions.is_empty()
            || !select.group_by.is_empty()
            || select.having.is_some()
            || !select.items.iter().all(|i| {
                matches!(
                    i,
                    Item::Star(_)
                        | Item::Expr(
                            Expr {
                                kind: ExprKind::Column(..),
                                ..
                            },
                            _
                        )
                )
            })
        {
            return Err(SqlError::new("0A000", "unsupported locking read"));
        }

        Ok(true)
    }

    fn select(&mut self) -> Result<Select> {
        let query = self.select_arm()?;
        self.select_tail(query)
    }

    fn parenthesized_arm(&mut self) -> Result<Select> {
        self.expect("select")?;
        let query = self.nested_select()?;
        self.expect(")")?;
        if query.unions.is_empty()
            && query.order.is_empty()
            && query.limit.is_none()
            && query.offset.is_none()
        {
            return Ok(query);
        }
        // Keep local ordering and pagination below the enclosing set operation.
        Ok(Self::all_columns(Source::Derived(
            Box::new(query),
            None,
            DerivedMode::Table,
            Vec::new(),
        )))
    }

    // A single VALUES row in INSERT is a projection, including a top-level
    // set-returning target. An internal alias cannot capture a user column.
    fn insert_set_source(row: Vec<Expr>) -> Result<Select> {
        const SLOT: &str = "\0";
        let mut source = None;
        let mut items = Vec::with_capacity(row.len());
        for mut expr in row {
            if expr.returns_set() {
                if source.is_some() {
                    return Err(SqlError::new(
                        "0A000",
                        "multiple set-returning VALUES targets are unsupported",
                    )
                    .at(expr.position));
                }
                let ExprKind::Call(name, args) = expr.kind else {
                    unreachable!()
                };
                source = Some(
                    if let Some(function) = TableFunction::single_column(&name) {
                        Source::TableFunction(function, args, SLOT.into(), vec![SLOT.into()])
                    } else {
                        Source::Series(SLOT.into(), args)
                    },
                );
                expr.kind = ExprKind::Column(None, SLOT.into());
            }
            items.push(Item::Expr(expr, None));
        }
        let mut select = Self::all_columns(source.expect("set-returning VALUES target"));
        select.items = items;
        Ok(select)
    }

    fn all_columns(source: Source) -> Select {
        Select {
            distinct_on: Default::default(),
            distinct: false,
            unions: Vec::new(),
            exists_keys: None,
            array_probe: false,
            memberships: Vec::new(),
            items: vec![Item::Star(None)],
            sources: vec![source],
            filter: None,
            group_by: Vec::new(),
            having: None,
            order: Vec::new(),
            limit: None,
            with_ties: false,
            offset: None,
        }
    }

    fn check_group_lock(&mut self) -> Result<()> {
        let saved = self.cursor;
        if self.eat("for") {
            let strength = if self.eat("update") {
                Some("UPDATE")
            } else if self.eat("share") {
                Some("SHARE")
            } else if self.eat("key") && self.eat("share") {
                Some("KEY SHARE")
            } else if self.eat("no") && self.eat("key") && self.eat("update") {
                Some("NO KEY UPDATE")
            } else {
                None
            };
            if let Some(strength) = strength {
                return Err(SqlError::new(
                    "0A000",
                    format!("FOR {strength} is not allowed with GROUP BY clause"),
                ));
            }
        }
        self.cursor = saved;
        Ok(())
    }
    fn select_tail(&mut self, mut query: Select) -> Result<Select> {
        while self.is("union") || self.is("except") {
            let except = self.eat("except");
            if !except {
                self.expect("union")?;
            }
            if query.unions.len() >= 15 {
                return Err(SqlError::new("54000", "UNION arm limit exceeded"));
            }
            let all = self.eat("all");
            if !all {
                self.eat("distinct");
            }
            let arm = if self.eat("values") {
                let values = self.values_query(false)?;
                if values.unions.is_empty() {
                    values
                } else {
                    Self::all_columns(Source::Derived(
                        Box::new(values),
                        None,
                        DerivedMode::Table,
                        vec![],
                    ))
                }
            } else if self.eat("table") {
                Self::all_columns(self.table_scan()?)
            } else if self.eat("(") {
                self.parenthesized_arm()?
            } else {
                self.expect("select")?;
                self.select_arm()?
            };
            let operation = if except {
                SetOp::Except { all }
            } else {
                SetOp::Union(all)
            };
            query.unions.push((operation, arm));
        }
        let outer = self
            .memberships
            .replace(std::mem::take(&mut query.memberships));
        let mut order = Vec::new();
        if self.eat("order") {
            self.expect("by")?;
            loop {
                let expr = self.expr(0)?;
                let desc = if self.eat("using") {
                    if self.eat(">") {
                        true
                    } else {
                        self.expect("<")?;
                        false
                    }
                } else if self.eat("desc") {
                    true
                } else {
                    self.eat("asc");
                    false
                };
                let expr = if self.eat("nulls") {
                    let first = if self.eat("first") {
                        true
                    } else {
                        self.expect("last")?;
                        false
                    };
                    if first == desc {
                        expr
                    } else {
                        Expr {
                            position: expr.position,
                            kind: ExprKind::ReverseNullOrder(Box::new(expr)),
                        }
                    }
                } else {
                    expr
                };
                order.push((expr, desc));
                if !self.eat(",") {
                    break;
                }
            }
        }
        let mut limit = None;
        let mut offset = None;
        let mut seen_limit = false;
        let mut seen_offset = false;
        loop {
            if !seen_limit && self.eat("limit") {
                seen_limit = true;
                if !self.eat("all") {
                    limit = Some(self.expr(0)?);
                }
            } else if !seen_limit && self.eat("fetch") {
                seen_limit = true;
                if !self.eat("first") {
                    self.expect("next")?;
                }
                let value = if self.is("row") || self.is("rows") {
                    Expr {
                        position: self.tokens[self.cursor].position,
                        kind: ExprKind::Literal(Value::Integer(1), Type::Int4),
                    }
                } else {
                    self.expr(0)?
                };
                if !self.eat("row") {
                    self.expect("rows")?;
                }
                if self.eat("with") {
                    let position = self.tokens[self.cursor - 1].position;
                    self.expect("ties")?;
                    if order.is_empty() {
                        return Err(SqlError::new(
                            "42601",
                            "WITH TIES cannot be specified without ORDER BY clause",
                        )
                        .at(position));
                    }
                    let mark = self.cursor;
                    if self.eat("for")
                        && self.eat("update")
                        && self.eat("skip")
                        && self.eat("locked")
                    {
                        return Err(SqlError::new(
                            "42601",
                            "SKIP LOCKED and WITH TIES options cannot be used together",
                        )
                        .at(position));
                    }
                    self.cursor = mark;
                    if matches!(value.kind, ExprKind::Literal(Value::Null, _)) {
                        return Err(SqlError::new(
                            "2201W",
                            "row count cannot be null in FETCH FIRST ... WITH TIES clause",
                        ));
                    }
                    query.with_ties = true;
                } else {
                    self.expect("only")?;
                }
                limit = Some(value);
            } else if !seen_offset && self.eat("offset") {
                seen_offset = true;
                offset = Some(self.expr(0)?);
                if !self.eat("row") {
                    self.eat("rows");
                }
            } else {
                break;
            }
        }
        if !query.group_by.is_empty() {
            self.check_group_lock()?;
        }
        query.memberships = std::mem::replace(&mut self.memberships, outer).unwrap();
        query.order = order;
        if let Some(n) = &limit {
            n.require_scalar("LIMIT")?;
        }
        if let Some(n) = &offset {
            n.require_scalar("OFFSET")?;
        }
        query.limit = limit;
        query.offset = offset;
        Self::split_window_targets(&mut query);
        Ok(query)
    }

    // Window functions consume the filtered input before target expansion.
    // A private derived column carries each window value through ProjectSet.
    fn split_window_targets(query: &mut Select) {
        let plain = |e: &Expr| matches!(&e.kind,ExprKind::Call(name,_) if matches!(name.as_str(),"\0lag_plain"|"\0count_plain"));
        if query.sources.len() != 1
            || !query.group_by.is_empty()
            || query.having.is_some()
            || !query.unions.is_empty()
            || !query.memberships.is_empty()
            || !query
                .items
                .iter()
                .all(|item| matches!(item, Item::Expr(..)))
            || !query
                .items
                .iter()
                .any(|item| matches!(item,Item::Expr(e,_) if plain(e)))
            || !query
                .items
                .iter()
                .any(|item| matches!(item,Item::Expr(e,_) if set_target(e)))
        {
            return;
        }
        let mut inner = Self::all_columns(query.sources.pop().unwrap());
        inner.filter = query.filter.take();
        for (i, item) in query.items.iter_mut().enumerate() {
            let Item::Expr(expr, alias) = item else {
                unreachable!()
            };
            if !plain(expr) {
                continue;
            }
            let ExprKind::Call(name, _) = &expr.kind else {
                unreachable!()
            };
            let column = format!("\0window_{i}");
            alias.get_or_insert_with(|| {
                if name == "\0lag_plain" {
                    "lag".into()
                } else {
                    "count".into()
                }
            });
            let kind = std::mem::replace(&mut expr.kind, ExprKind::Column(None, column.clone()));
            inner.items.push(Item::Expr(
                Expr {
                    kind,
                    position: expr.position,
                },
                Some(column),
            ));
        }
        query.sources.push(Source::Derived(
            Box::new(inner),
            None,
            DerivedMode::Table,
            Vec::new(),
        ));
    }
    fn foreign_key(
        &mut self,
        table: RelationName,
        constraint: Option<String>,
    ) -> Result<Statement> {
        let name = constraint;
        self.expect("key")?;
        self.expect("(")?;
        let column = self.identifier()?;
        self.expect(")")?;
        self.expect("references")?;
        let parent = self.relation_name()?;
        let referenced = if self.eat("(") {
            let column = self.identifier()?;
            self.expect(")")?;
            Some(column)
        } else {
            None
        };
        let action = self.delete_action()?;
        Ok(Statement::AddForeignKey(
            table, name, column, parent, referenced, action,
        ))
    }

    fn delete_action(&mut self) -> Result<DeleteAction> {
        Ok(if self.eat("on") {
            self.expect("delete")?;
            if self.eat("cascade") {
                DeleteAction::Cascade
            } else if self.eat("set") {
                self.expect("null")?;
                DeleteAction::SetNull
            } else {
                self.expect("no")?;
                self.expect("action")?;
                DeleteAction::NoAction
            }
        } else {
            DeleteAction::NoAction
        })
    }

    fn assignments(&mut self, target: &str, alias: Option<&str>) -> Result<Assignments> {
        let mut assignments = Vec::new();
        loop {
            if assignments.len() == 128 {
                return Err(SqlError::new("54000", "UPDATE assignment limit exceeded"));
            }
            if self.eat("(") {
                let mut columns = vec![self.identifier()?];
                while self.eat(",") {
                    if assignments.len() + columns.len() >= 128 {
                        return Err(SqlError::new("54000", "UPDATE assignment limit exceeded"));
                    }
                    columns.push(self.identifier()?);
                }
                self.expect(")")?;
                self.expect("=")?;
                let row = self.expr(0)?;
                let ExprKind::Row(fields) = row.kind else {
                    return Err(SqlError::new("0A000","source for a multiple-column UPDATE item must be a sub-SELECT or ROW() expression").at(row.position));
                };
                let fields = if let [
                    Expr {
                        kind: ExprKind::WholeRow(source),
                        ..
                    },
                ] = fields.as_slice()
                {
                    (0..columns.len())
                        .map(|i| Expr {
                            kind: ExprKind::ExpandedField(source.clone(), i, columns.len()),
                            position: row.position,
                        })
                        .collect()
                } else if fields
                    .iter()
                    .any(|field| matches!(field.kind, ExprKind::WholeRow(_)))
                {
                    return Err(SqlError::new(
                        "0A000",
                        "mixed star expansion in row assignments is unsupported",
                    )
                    .at(row.position));
                } else {
                    fields
                };
                if fields.len() != columns.len() {
                    return Err(SqlError::new(
                        "42601",
                        "number of columns does not match number of values",
                    )
                    .at(row.position));
                }
                // Mutation preparation binds every RHS to the same old row.
                for (name, value) in columns.into_iter().zip(fields) {
                    value.require_scalar("UPDATE")?;
                    assignments.push((name, value));
                }
            } else {
                let column = self.identifier()?;
                if self.is(".") && column == alias.unwrap_or(target) {
                    return Err(SqlError::new(
                        "42703",
                        format!(r#"column "{column}" of relation "{target}" does not exist"#),
                    )
                    .hint("SET target columns cannot be qualified with the relation name.")
                    .at(self.tokens[self.cursor - 1].position));
                }
                self.expect("=")?;
                let value = self.expr(0)?;
                value.require_scalar("UPDATE")?;
                assignments.push((column, value));
            }
            if !self.eat(",") {
                break;
            }
        }

        Ok(assignments)
    }

    fn mutation_filter(&mut self) -> Result<Option<Expr>> {
        self.eat("where").then(|| self.expr(0)).transpose()
    }

    fn begin_transaction(&mut self, tag: &'static str) -> Result<Statement> {
        let mut mode = Isolation::default();
        let mut read_only = false;
        loop {
            if self.eat("isolation") {
                self.expect("level")?;
                mode = if self.eat("serializable") {
                    Isolation::Serializable
                } else if self.eat("repeatable") {
                    self.expect("read")?;
                    Isolation::RepeatableRead
                } else {
                    self.expect("read")?;
                    if self.eat("committed") {
                        Isolation::ReadCommitted
                    } else {
                        self.expect("uncommitted")?;
                        Isolation::ReadUncommitted
                    }
                };
            } else if self.eat("read") {
                read_only = self.eat("only");
                if !read_only {
                    self.expect("write")?;
                }
            } else {
                break;
            }
            if self.eat(",") && !self.is("isolation") && !self.is("read") {
                return Err(self.syntax());
            }
        }
        Ok(Statement::Begin(mode, read_only, tag))
    }

    fn conflict(&mut self, target: &str, alias: Option<&str>) -> Result<Option<Box<Conflict>>> {
        if !self.eat("on") {
            return Ok(None);
        }
        let position = self.tokens[self.cursor - 1].position;
        self.expect("conflict")?;
        if self.eat("do") {
            if self.is("update") {
                return Err(SqlError::new(
                    "42601",
                    "ON CONFLICT DO UPDATE requires inference specification or constraint name",
                )
                .hint("For example, ON CONFLICT (column_name).")
                .at(position));
            }
            self.expect("nothing")?;
            return Ok(Some(Box::new(Conflict::Nothing(alias.map(str::to_owned)))));
        }
        let keys = if self.eat("on") {
            self.expect("constraint")?;
            ConflictTarget::Constraint(self.identifier()?)
        } else {
            ConflictTarget::Keys(
                self.conflict_keys()?,
                self.mutation_filter()?
                    .map(|predicate| Box::new((predicate, alias.map(str::to_owned)))),
            )
        };
        self.expect("do")?;
        if self.eat("nothing") {
            return Ok(Some(Box::new(Conflict::Ignore(
                keys,
                alias.map(str::to_owned),
            ))));
        }
        self.expect("update")?;
        self.expect("set")?;
        let assignments = self.assignments(target, alias)?;
        let outer = self.memberships.replace(Vec::new());
        let filter = self.mutation_filter()?;
        let queries = std::mem::replace(&mut self.memberships, outer).unwrap();
        if !queries.is_empty()
            && !(queries.len() == 1
                && matches!(
                    filter.as_ref().map(|f| &f.kind),
                    Some(ExprKind::Exists(0, _))
                ))
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported conflict predicate subquery",
            ));
        }
        Ok(Some(Box::new(Conflict::Update(
            keys,
            assignments,
            filter,
            queries,
            alias.map(str::to_owned),
        ))))
    }

    fn conflict_keys(&mut self) -> Result<Vec<ConflictKey>> {
        self.expect("(")?;
        let clause = self.tokens[self.cursor - 1].position;
        let mut keys = Vec::new();
        loop {
            let mut name = self.identifier()?;
            let mut position = clause;
            let expression = if matches!(name.as_str(), "lower" | "upper") && self.eat("(") {
                let upper = name == "upper";
                name = self.identifier()?;
                position = self.tokens[self.cursor - 1].position;
                self.expect(")")?;
                if upper {
                    ConflictExpression::Upper
                } else {
                    ConflictExpression::Lower
                }
            } else if name == "coalesce" && self.is("(") {
                let slot = self.cursor + 1;
                let (column, fallback) = self.coalesce_index_key()?;
                position = self.tokens[slot].position;
                name = column;
                ConflictExpression::Coalesce(fallback)
            } else {
                ConflictExpression::Column
            };
            let c_collation = self.eat("collate");
            if c_collation {
                let locale = self.relation_name()?;
                if !locale.catalog_visible() || locale.name != "C" {
                    return Err(SqlError::new("0A000", "unsupported conflict collation"));
                }
            }
            let pattern = self.eat("text_pattern_ops");
            keys.push(ConflictKey {
                position,
                expression,
                name,
                pattern,
                c_collation,
            });
            if !self.eat(",") {
                break;
            }
        }
        self.expect(")")?;
        Ok(keys)
    }

    fn returning(
        &mut self,
        target: &str,
        alias: Option<&str>,
        conflict: Option<&Conflict>,
    ) -> Result<Vec<InsertReturn>> {
        self.returning_columns(|parser| {
            if parser.eat("*") {
                return Ok(InsertReturn::All);
            }
            if matches!(
                parser.tokens.get(parser.cursor).map(|t| &t.kind),
                Some(TokenKind::Number(_))
            ) || parser.is("-")
                || parser.is("+")
            {
                let value = i32::try_from(parser.sequence_integer()?)
                    .map_err(|_| SqlError::new("0A000", "RETURNING constants must fit int4"))?;
                return Ok(InsertReturn::Integer(value));
            }
            let column = parser.identifier()?;
            let position = parser.tokens[parser.cursor - 1].position;
            if TableFunction::set_name(&column) && parser.is("(") {
                return Err(SqlError::new(
                    "0A000",
                    "set-returning functions are not allowed in RETURNING",
                )
                .at(position));
            }
            let qualified = parser.eat(".");
            let field = if qualified {
                if column != alias.unwrap_or(target) {
                    let error = if column == "excluded" && matches!(conflict,Some(Conflict::Update(..))) {
                        SqlError::new("42P01",r#"invalid reference to FROM-clause entry for table "excluded""#)
                        .detail(r#"There is an entry for table "excluded", but it cannot be referenced from this part of the query."#)
                    } else if column == target {
                        SqlError::new(
                            "42P01",
                            format!(
                                r#"invalid reference to FROM-clause entry for table "{column}""#
                            ),
                        )
                        .hint(format!(
                            r#"Perhaps you meant to reference the table alias "{}"."#,
                            alias.unwrap()
                        ))
                    } else {
                        SqlError::new(
                            "42P01",
                            format!(r#"missing FROM-clause entry for table "{column}""#),
                        )
                    };
                    return Err(error.at(position));
                }
                if parser.eat("*") {
                    return Ok(InsertReturn::All);
                }
                parser.identifier()?
            } else {
                column
            };
            if field == "tableoid" {
                let ty = if parser.eat("::") {
                    parser.expect("regclass")?;
                    Type::Regclass
                } else {
                    Type::Oid
                };
                Ok(InsertReturn::TableOid(ty))
            } else if !qualified && field == alias.unwrap_or(target) && field != "ctid" {
                Ok(InsertReturn::Target(field))
            } else {
                Ok(InsertReturn::Column(field))
            }
        })
    }

    fn mutation_returning(&mut self) -> Result<Vec<(Expr, Option<String>)>> {
        self.returning_columns(|parser| {
            let expr = parser.expr(0)?;
            expr.require_scalar("RETURNING")?;
            Ok((expr, parser.optional_relation_alias()?))
        })
    }

    fn returning_columns<T>(&mut self, column: impl Fn(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        let mut names = Vec::new();
        if self.eat("returning") {
            loop {
                if names.len() >= 128 {
                    return Err(SqlError::new("54000", "RETURNING column limit exceeded"));
                }
                names.push(column(self)?);
                if !self.eat(",") {
                    break;
                }
            }
        }
        Ok(names)
    }

    fn notify_statement(&mut self) -> Result<Statement> {
        use super::notify::Command;
        let kind = self.identifier()?;
        if kind == "unlisten" && self.eat("*") {
            return Ok(Statement::Notify(Command::Unlisten(None)));
        }
        let mut channel = self.identifier()?;
        if channel.is_empty() {
            return Err(self.fail("zero-length delimited identifier"));
        }
        if channel.len() > 63 {
            let mut end = 63;
            while !channel.is_char_boundary(end) {
                end -= 1;
            }
            channel.truncate(end);
            channel.shrink_to_fit();
        }
        let command = match kind.as_str() {
            "listen" => Command::Listen(channel),
            "unlisten" => Command::Unlisten(Some(channel)),
            _ => {
                let payload = if self.eat(",") {
                    let Some(TokenKind::String(payload)) =
                        self.tokens.get(self.cursor).map(|t| &t.kind)
                    else {
                        return Err(self.fail("expected notification payload"));
                    };
                    self.cursor += 1;
                    payload.clone()
                } else {
                    String::new()
                };
                Command::Notify(channel, payload)
            }
        };
        Ok(Statement::Notify(command))
    }

    fn copy_columns(&mut self) -> Result<Vec<String>> {
        let mut columns = vec![self.identifier()?];
        while self.eat(",") {
            columns.push(self.identifier()?);
        }
        Ok(columns)
    }
    fn copy_header(&mut self, modern: bool, from: bool) -> Result<CopyHeader> {
        if !modern || self.is(",") || self.is(")") {
            return Ok(CopyHeader::Skip);
        }
        let invalid = || SqlError::new("42601", r#"header requires a Boolean value or "match""#);
        let header = match self.tokens.get(self.cursor).map(|t| &t.kind) {
            Some(TokenKind::Number(v)) if v == "1" => CopyHeader::Skip,
            Some(TokenKind::Number(v)) if v == "0" => CopyHeader::None,
            Some(TokenKind::Word(v) | TokenKind::String(v) | TokenKind::Quoted(v)) => {
                match v.to_ascii_lowercase().as_str() {
                    "true" | "on" => CopyHeader::Skip,
                    "false" | "off" => CopyHeader::None,
                    "match" if from => CopyHeader::Match,
                    "match" => {
                        return Err(SqlError::new(
                            "0A000",
                            format!(r#"cannot use "{v}" with HEADER in COPY TO"#),
                        ));
                    }
                    _ => return Err(invalid()),
                }
            }
            _ => return Err(invalid()),
        };
        self.cursor += 1;
        Ok(header)
    }
    fn copy_binary_prefix(&mut self) -> bool {
        if !self.eat("binary") {
            return false;
        }
        if self.is("to") || self.is("from") || self.is(".") || self.is("(") {
            self.cursor -= 1;
            return false;
        }
        true
    }

    fn copy_binary_format(&mut self) -> bool {
        let start = self.cursor;
        self.eat("with");
        if self.eat("(") && self.eat("format") && self.eat("binary") && self.eat(")") {
            return true;
        }
        self.cursor = start;
        false
    }

    fn copy_options(&mut self, mut output: Option<&mut ExportOptions>) -> Result<CopyOptions> {
        let mut freeze = None;
        let mut marker = None;
        let mut ignore = None;
        let mut header = None;
        let mut quote = None;
        let mut escape = None;
        let with = self.eat("with");
        let modern = self.eat("(");
        let mut format = None;
        let mut encoding = None;
        loop {
            if (format.is_some() && self.is("format"))
                || (encoding.is_some() && self.is("encoding"))
            {
                return Err(self.fail("conflicting or redundant options"));
            }
            if modern && self.eat("format") {
                let csv = self.eat("csv");
                if !csv && !self.eat("text") {
                    return Err(SqlError::new("0A000", "unsupported COPY format"));
                }
                format = Some(csv);
            } else if !modern && format.is_none() && self.eat("csv") {
                format = Some(true);
            } else if modern && self.eat("freeze") {
                if freeze.is_some() {
                    return Err(self.fail("conflicting or redundant options"));
                }
                let enabled = if self.is(",") || self.is(")") || self.eat("true") || self.eat("on")
                {
                    true
                } else if self.eat("false") || self.eat("off") {
                    false
                } else {
                    return Err(SqlError::new("42601", "freeze requires a Boolean value"));
                };
                if enabled && output.is_some() {
                    return Err(SqlError::new(
                        "22023",
                        "COPY FREEZE cannot be used with COPY TO",
                    ));
                }
                freeze = Some(enabled);
            } else if modern && self.eat("default") {
                if marker.is_some() {
                    return Err(self.fail("conflicting or redundant options"));
                }
                if output.is_some() {
                    return Err(SqlError::new(
                        "0A000",
                        "COPY DEFAULT cannot be used with COPY TO",
                    ));
                }
                marker = Some(self.string_literal()?);
            } else if modern && self.eat("on_error") {
                if ignore.is_some() {
                    return Err(self.fail("conflicting or redundant options"));
                }
                let pos = self.tokens[self.cursor - 1].position;
                if output.is_some() {
                    return Err(SqlError::new(
                        "22023",
                        "COPY ON_ERROR cannot be used with COPY TO",
                    )
                    .at(pos));
                }
                let mode = match self.tokens.get(self.cursor).map(|t| &t.kind) {
                    Some(TokenKind::Word(v) | TokenKind::String(v) | TokenKind::Quoted(v)) => v,
                    _ => return Err(self.fail("expected COPY error mode")),
                };
                ignore = Some(match mode.to_ascii_lowercase().as_str() {
                    "stop" => false,
                    "ignore" => true,
                    _ => {
                        return Err(SqlError::new(
                            "22023",
                            format!(r#"COPY ON_ERROR "{mode}" not recognized"#),
                        )
                        .at(pos));
                    }
                });
                self.cursor += 1;
            } else if self.eat("header") {
                if header.is_some() {
                    return Err(self.fail("conflicting or redundant options"));
                }
                let mode = self.copy_header(modern, output.is_none())?;
                if let Some(opts) = output.as_deref_mut() {
                    opts.header = Some(mode == CopyHeader::Skip);
                }
                header = Some(mode);
            } else if output.is_some()
                && ((modern && self.eat("force_quote")) || (!modern && self.eat("force")))
            {
                let opts = output.as_deref_mut().unwrap();
                if opts.quote.is_some() {
                    return Err(self.fail("conflicting or redundant options"));
                }
                if !modern {
                    self.expect("quote")?;
                }
                opts.quote = Some(if self.eat("*") {
                    ForceQuote::All
                } else {
                    if modern {
                        self.expect("(")?;
                    }
                    let names = self.copy_columns()?;
                    if modern {
                        self.expect(")")?;
                    }
                    ForceQuote::Names(names)
                });
            } else if self.is("quote") || self.is("escape") {
                let option = if self.eat("quote") {
                    &mut quote
                } else {
                    self.expect("escape")?;
                    &mut escape
                };
                if option.is_some() {
                    return Err(self.fail("conflicting or redundant options"));
                }
                if !modern {
                    self.eat("as");
                }
                *option = Some(self.string_literal()?);
            } else if self.eat("encoding") {
                let Some(TokenKind::String(name)) = self.tokens.get(self.cursor).map(|t| &t.kind)
                else {
                    return Err(self.fail("expected COPY encoding string"));
                };
                if name.len() > 63 {
                    return Err(SqlError::new(
                        "22023",
                        "argument to option \"encoding\" must be a valid encoding name",
                    ));
                }
                encoding = Some(name.clone());
                self.cursor += 1;
            } else if modern || (with && format.is_none() && encoding.is_none() && header.is_none())
            {
                return Err(SqlError::new("0A000", "unsupported COPY options"));
            } else {
                break;
            }
            if modern && !self.eat(",") {
                self.expect(")")?;
                break;
            }
        }
        let csv = format.unwrap_or(false);
        let options = CsvOptions::parse(csv, quote, escape)?;
        if let Some(m) = marker.as_deref() {
            if m.contains(['\n', '\r']) {
                return Err(SqlError::new(
                    "22023",
                    "COPY default representation cannot use newline or carriage return",
                ));
            }
            if m.contains(if csv { ',' } else { '\t' }) {
                return Err(SqlError::new(
                    "0A000",
                    "COPY delimiter character must not appear in the DEFAULT specification",
                ));
            }
            if csv && m.as_bytes().contains(&options.quote) {
                return Err(SqlError::new(
                    "0A000",
                    "CSV quote character must not appear in the DEFAULT specification",
                ));
            }
            if m == if csv { "" } else { r"\N" } {
                return Err(SqlError::new(
                    "0A000",
                    "NULL specification and DEFAULT specification cannot be the same",
                ));
            }
        }
        Ok(CopyOptions {
            binary: false,
            csv,
            encoding,
            header: header.unwrap_or(CopyHeader::None),
            dialect: options,
            freeze: freeze.unwrap_or(false),
            marker,
            ignore: ignore.unwrap_or(false),
            filter: None,
        })
    }

    fn execution(&mut self) -> Result<(String, Vec<Expr>)> {
        let name = self.identifier()?;
        let args = if self.eat("(") {
            self.arguments()?
        } else {
            Vec::new()
        };
        Ok((name, args))
    }
    fn update_statement(&mut self, analyze: bool) -> Result<Statement> {
        let name = self.relation_name()?;
        let alias = if self.is("set") {
            None
        } else {
            self.optional_relation_alias()?
        };
        self.expect("set")?;
        self.memberships = Some(Vec::new());
        let assignments = self.assignments(&name.name, alias.as_deref())?;
        let from = self
            .eat("from")
            .then(|| self.joined_source(0))
            .transpose()?;
        let start = self.cursor;
        let mut current = if self.eat("where") && self.eat("current") && self.eat("of") {
            if from.is_some() || alias.is_some() {
                return Err(SqlError::new(
                    "0A000",
                    "positioned update requires a single unaliased table",
                ));
            }
            Some(CurrentOf {
                cursor: self.identifier()?,
                address: None,
                analyze,
                returning_all: false,
            })
        } else {
            self.cursor = start;
            None
        };
        if analyze && current.is_none() {
            return Err(SqlError::new(
                "0A000",
                "analyzed UPDATE requires CURRENT OF",
            ));
        }
        let filter = if current.is_none() {
            self.mutation_filter()?
        } else {
            None
        };
        let start = self.cursor;
        let returning = if let Some(c) = &mut current {
            if self.eat("returning") && self.eat("*") {
                c.returning_all = true;
                Vec::new()
            } else {
                self.cursor = start;
                self.mutation_returning()?
            }
        } else {
            self.mutation_returning()?
        };
        if matches!(name.name.as_str(), "pg_class" | "pg_database")
            && name.catalog_visible()
            && alias.is_none()
            && from.is_none()
            && current.is_none()
            && returning.is_empty()
            && self.memberships.as_ref().is_some_and(Vec::is_empty)
        {
            if let ([(col, value)], Some(predicate)) = (assignments.as_slice(), &filter) {
                if name.name == "pg_database" && col == "datacl" {
                    self.memberships.take();
                    return Ok(Statement::DatabaseAcl(Box::new((
                        value.clone(),
                        predicate.clone(),
                    ))));
                }
                if name.name == "pg_class" && col == "reloptions" {
                    self.memberships.take();
                    return Ok(Statement::CatalogOptions(Box::new((
                        value.clone(),
                        predicate.clone(),
                    ))));
                }
            }
        }
        Ok(Statement::Mutation(
            name,
            Some(assignments),
            filter,
            Box::new(MutationScope {
                alias,
                from,
                returning,
                current,
            }),
            self.memberships.take().unwrap(),
        ))
    }

    fn on_commit(&mut self, name: &RelationName) -> Result<Option<OnCommit>> {
        if self.eat("on") {
            self.expect("commit")?;
            if name.schema.as_deref() != Some("pg_temp") {
                return Err(SqlError::new(
                    "42P16",
                    "ON COMMIT can only be used on temporary tables",
                ));
            }
            return Ok(if self.eat("drop") {
                Some(OnCommit::Drop)
            } else {
                let action = if self.eat("delete") {
                    Some(OnCommit::DeleteRows)
                } else {
                    self.expect("preserve")?;
                    None
                };
                self.expect("rows")?;
                action
            });
        }
        Ok(None)
    }

    fn with_data(&mut self) -> Result<bool> {
        if !self.eat("with") {
            return Ok(true);
        }
        let data = !self.eat("no");
        self.expect("data")?;
        Ok(data)
    }

    fn insert_columns(&mut self) -> Result<Vec<InsertColumn>> {
        let mut cols = Vec::new();
        loop {
            let name = self.identifier()?;
            let position = Some(self.tokens[self.cursor - 1].position);
            let mut path = Vec::new();
            while self.is(".") || self.is("[") {
                if path.len() >= 12 {
                    return Err(SqlError::new(
                        "54000",
                        "INSERT target nesting limit exceeded",
                    ));
                }
                if self.eat(".") {
                    path.push(InsertStep::Field(self.identifier()?));
                } else {
                    self.expect("[")?;
                    path.push(InsertStep::Index(Box::new(self.expr(0)?)));
                    self.expect("]")?;
                }
            }
            cols.push(InsertColumn {
                name,
                position,
                path,
            });
            if self.eat(")") {
                break;
            }
            self.expect(",")?;
        }
        Ok(cols)
    }

    fn statement(&mut self) -> Result<Statement> {
        if self.eat("call") {
            let position = self.tokens.get(self.cursor).map(|t| t.position);
            let mut name = self.relation_name()?;
            name.position = position;
            self.expect("(")?;
            let mut args = Vec::new();
            let mut labels = Vec::new();
            let mut names = std::collections::BTreeSet::new();
            if !self.eat(")") {
                loop {
                    if args.len() >= super::routines::MAX_ARGS {
                        return Err(SqlError::new("54000", "too many procedure arguments"));
                    }
                    let label = if self.at_identifier() && self.named_argument_marker() {
                        let label = self.identifier()?;
                        if !names.insert(label.clone()) {
                            return Err(SqlError::new(
                                "42601",
                                format!("argument name \"{label}\" used more than once"),
                            )
                            .at(self.tokens[self.cursor - 1].position));
                        }
                        self.cursor += 2;
                        Some(label)
                    } else {
                        if !names.is_empty() {
                            return Err(
                                self.fail("positional argument cannot follow named argument")
                            );
                        }
                        None
                    };
                    labels.push(label);
                    args.push(self.expr(0)?);
                    if self.eat(")") {
                        break;
                    }
                    self.expect(",")?;
                }
            }
            return Ok(Statement::Call(name, args, labels));
        }
        if self.eat("prepare") {
            if self.is("transaction")
                && matches!(
                    self.tokens.get(self.cursor + 1).map(|t| &t.kind),
                    Some(TokenKind::String(_))
                )
            {
                // Two-phase storage is disabled. Still parse the GID so the
                // transaction exit follows normal rollback semantics.
                self.cursor += 2;
                return Ok(Statement::PrepareTransaction);
            }
            let name = self.identifier()?;
            let mut types = Vec::new();
            if self.eat("(") {
                loop {
                    let at = self.tokens.get(self.cursor).map_or(1, |t| t.position);
                    types.push(if self.eat("unknown") {
                        Type::Unknown
                    } else {
                        self.datatype().map_err(|e| e.at(at))?.base_type()
                    });
                    if self.eat(")") {
                        break;
                    }
                    self.expect(",")?;
                }
            }
            self.expect("as")?;
            if !["select", "insert", "update", "delete", "values", "with"]
                .iter()
                .any(|word| self.is(word))
            {
                return Err(SqlError::new("0A000", "unsupported SQL prepared statement"));
            }
            let stmt = self.statement()?;
            return Ok(Statement::Prepared(Box::new(SqlPrepared::Prepare(
                name,
                types,
                Box::new(stmt),
            ))));
        }
        if self.eat("execute") {
            let (name, args) = self.execution()?;
            return Ok(Statement::Prepared(Box::new(SqlPrepared::Execute(
                name, args, None,
            ))));
        }
        if self.eat("deallocate") {
            self.eat("prepare");
            let name = if self.eat("all") {
                None
            } else {
                Some(self.identifier()?)
            };
            return Ok(Statement::Prepared(Box::new(SqlPrepared::Deallocate(name))));
        }
        if self.eat("declare") {
            let name = self.identifier()?;
            self.eat("scroll");
            self.expect("cursor")?;
            let hold = if self.eat("with") {
                self.expect("hold")?;
                true
            } else {
                if self.eat("without") {
                    self.expect("hold")?
                }
                false
            };
            self.expect("for")?;
            self.expect("select")?;
            return Ok(Statement::Cursor(Box::new(CursorCommand::Declare(
                name,
                Box::new(self.select()?),
                hold,
            ))));
        }
        let move_only = self.eat("move");
        if move_only || self.eat("fetch") {
            let first = self.eat("first");
            let last = !first && self.eat("last");
            let boundary = first || last;
            let prior = !boundary && self.eat("prior");
            let backward = last || prior || (!first && self.eat("backward"));
            if !backward && !first {
                self.eat("forward");
            }
            let count = if boundary || prior {
                1
            } else if self.eat("all") {
                usize::MAX
            } else if let Some(TokenKind::Number(n)) = self.tokens.get(self.cursor).map(|t| &t.kind)
            {
                let count = n
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| self.fail("expected positive fetch count"))?;
                self.cursor += 1;
                count
            } else {
                self.eat("next");
                1
            };
            if !self.eat("in") {
                self.eat("from");
            }
            return Ok(Statement::Cursor(Box::new(CursorCommand::Fetch {
                name: self.identifier()?,
                count,
                boundary,
                backward,
                move_only,
            })));
        }
        if self.eat("close") {
            let name = if self.eat("all") {
                None
            } else {
                Some(self.identifier()?)
            };
            return Ok(Statement::Cursor(Box::new(CursorCommand::Close(name))));
        }
        if self.eat("load") {
            let Some(TokenKind::String(path)) = self.tokens.get(self.cursor).map(|t| &t.kind)
            else {
                return Err(self.fail("expected library path"));
            };
            self.cursor += 1;
            return Ok(Statement::Load(path.clone()));
        }
        if self.is("listen") || self.is("unlisten") || self.is("notify") {
            return self.notify_statement();
        }
        if self.is("grant") || self.is("revoke") {
            let grant = self.eat("grant");
            if !grant {
                self.expect("revoke")?;
            }
            let start = self.cursor;
            if self.eat("select") && self.eat("on") && self.eat("large") && self.eat("object") {
                let id = self.object_id()?;
                self.expect(if grant { "to" } else { "from" })?;
                self.expect("public")?;
                return Ok(Administration::Large(
                    id,
                    administration::LargeChange::PublicRead(grant),
                )
                .statement());
            }
            self.cursor = start;
            if let Some(stmt) = self.table_grant(grant)? {
                return Ok(stmt);
            }
            if self.at_identifier()
                && !["all", "select", "usage", "execute", "create", "update"]
                    .iter()
                    .any(|p| self.is(p))
            {
                return self.role_grant(grant);
            }
            if self.eat("select") {
                let mut columns = Vec::new();
                if self.eat("(") {
                    loop {
                        columns.push(self.identifier()?);
                        if self.eat(")") {
                            break;
                        }
                        self.expect(",")?;
                    }
                }
                self.expect("on")?;
                self.eat("table");
                let name = self.relation_name()?;
                self.expect(if grant { "to" } else { "from" })?;
                let public = self.eat("public");
                if !public && !self.eat("current_user") {
                    return Err(SqlError::new(
                        "0A000",
                        "only CURRENT_USER and PUBLIC are supported for SELECT grants",
                    ));
                }
                return Ok(Statement::GrantSelect(
                    name,
                    columns,
                    grant,
                    public,
                    "postgres".into(),
                ));
            }
            use super::operator::{Grant, Target};
            if self.eat("update") {
                self.expect("on")?;
                self.eat("table");
                let name = self.relation_name()?;
                self.expect(if grant { "to" } else { "from" })?;
                return Ok(Administration::Grant(Box::new(Grant {
                    grant,
                    object: Target::Update(name),
                    role: self.identifier()?,
                }))
                .statement());
            }
            if self.eat("execute") {
                self.expect("on")?;
                let procedure = self.eat("procedure");
                if !procedure {
                    self.expect("function")?;
                }
                let name = self.relation_name()?;
                let args = self
                    .function_arguments()?
                    .into_iter()
                    .map(|(_, ty)| ty)
                    .collect();
                self.expect(if grant { "to" } else { "from" })?;
                return Ok(Administration::Grant(Box::new(Grant {
                    grant,
                    object: Target::Routine(name, args, procedure),
                    role: self.identifier()?,
                }))
                .statement());
            }
            let mut privileges = 0;
            if self.eat("all") {
                self.eat("privileges");
                privileges = 3;
            } else {
                loop {
                    privileges |= if self.eat("usage") {
                        1
                    } else if self.eat("create") {
                        2
                    } else {
                        return Err(SqlError::new(
                            "0A000",
                            "only schema CREATE and USAGE grants are supported",
                        ));
                    };
                    if !self.eat(",") {
                        break;
                    }
                }
            }
            self.expect("on")?;
            if privileges == 3 && !grant && !self.is("schema") && !self.is("database") {
                self.eat("table");
                let name = self.relation_name()?;
                self.expect("from")?;
                self.expect("public")?;
                return Ok(RoleCommand::RevokeAll(name).statement());
            }
            if privileges == 2 && self.eat("database") {
                let db = self.identifier()?;
                self.expect(if grant { "to" } else { "from" })?;
                let role = self.identifier()?;
                let option = if grant {
                    if self.eat("with") {
                        self.expect("grant")?;
                        self.expect("option")?;
                        true
                    } else {
                        false
                    }
                } else {
                    self.eat("cascade")
                };
                return Ok(RoleCommand::Database(db, role, grant, option).statement());
            }
            if privileges == 1 && self.eat("type") {
                let target = self.datatype()?;
                self.expect(if grant { "to" } else { "from" })?;
                if matches!(
                    target,
                    Type::Range(super::ranges::Kind::User(..)) | Type::MultiRange(_)
                ) {
                    return Ok(
                        Administration::RangeUsage(target, self.identifier()?, grant).statement(),
                    );
                }
                return Ok(Administration::Grant(Box::new(Grant {
                    grant,
                    object: Target::Type(target),
                    role: self.identifier()?,
                }))
                .statement());
            }
            self.expect("schema")?;
            let name = self.identifier()?;
            self.expect(if grant { "to" } else { "from" })?;
            if !self.eat("public") {
                return Ok(Administration::Grant(Box::new(Grant {
                    grant,
                    object: Target::Schema(name, privileges),
                    role: self.identifier()?,
                }))
                .statement());
            }
            return Ok(Statement::SchemaGrant(name, privileges, grant));
        }
        if self.eat("checkpoint") {
            return Ok(Statement::Checkpoint);
        }
        if self.eat("truncate") {
            self.eat("table");
            let mut names = Vec::new();
            let mut only = Vec::new();
            loop {
                let single = self.eat("only");
                names.push(self.relation_name()?);
                only.push(single);
                if !single {
                    self.eat("*");
                }
                if !self.eat(",") {
                    break;
                }
            }
            let restart = self.eat("restart");
            if restart || self.eat("continue") {
                self.expect("identity")?;
            }
            let cascade = self.eat("cascade");
            if !cascade {
                self.eat("restrict");
            }
            return Ok(Statement::Truncate(
                names,
                Box::new(TruncateOptions {
                    only,
                    cascade,
                    restart,
                }),
            ));
        }
        if self.eat("lock") {
            self.eat("table");
            let only = self.eat("only");
            let target = self.relation_name()?;
            if !only {
                self.eat("*");
            }
            let mode = if self.eat("in") {
                let mode = if self.eat("access") {
                    if self.eat("share") {
                        "AccessShareLock"
                    } else {
                        self.expect("exclusive")?;
                        "AccessExclusiveLock"
                    }
                } else if self.eat("row") {
                    if self.eat("share") {
                        "RowShareLock"
                    } else {
                        self.expect("exclusive")?;
                        "RowExclusiveLock"
                    }
                } else if self.eat("share") {
                    if self.eat("update") {
                        self.expect("exclusive")?;
                        "ShareUpdateExclusiveLock"
                    } else if self.eat("row") {
                        self.expect("exclusive")?;
                        "ShareRowExclusiveLock"
                    } else {
                        "ShareLock"
                    }
                } else {
                    self.expect("exclusive")?;
                    "ExclusiveLock"
                };
                self.expect("mode")?;
                mode
            } else {
                "AccessExclusiveLock"
            };
            // BEGIN already holds the database guard, so acquisition cannot block here.
            self.eat("nowait");
            return Ok(Statement::LockTable(target, mode, only));
        }
        if self.eat("cluster") {
            let name = self.relation_name()?;
            self.expect("using")?;
            return Ok(Statement::Rewrite(name, Some(self.identifier()?)));
        }
        if self.eat("reindex") {
            let concurrent = self.eat("(");
            if concurrent {
                if self.eat("verbose") {
                    self.expect(")")?;
                    self.expect("table")?;
                    if self.is("concurrently") {
                        return Err(SqlError::new(
                            "0A000",
                            "verbose concurrent reindex is unsupported",
                        ));
                    }
                    return Ok(Statement::ReindexTable(self.relation_name()?, false, true));
                }
                self.expect("concurrently")?;
                self.expect(")")?;
            }
            if self.eat("schema") {
                let concurrent = self.eat("concurrently") || concurrent;
                return Ok(Statement::ReindexScope(
                    ReindexScope::Schema(self.identifier()?),
                    concurrent,
                ));
            }
            if self.is("system") || self.is("database") {
                let system = self.eat("system");
                if !system {
                    self.expect("database")?;
                }
                let concurrent = self.eat("concurrently") || concurrent;
                let name = if self.cursor == self.tokens.len() || self.is(";") {
                    None
                } else {
                    Some(self.identifier()?)
                };
                let scope = if system {
                    ReindexScope::System(name)
                } else {
                    ReindexScope::Database(name)
                };
                return Ok(Statement::ReindexScope(scope, concurrent));
            }
            if self.eat("index") {
                if self.eat("concurrently") || concurrent {
                    return self.relation_name().map(Statement::ReindexIndex);
                }
                return Ok(Statement::HashMaintenance(self.relation_name()?, None));
            }
            self.expect("table")?;
            let concurrent = self.eat("concurrently") || concurrent;
            return Ok(Statement::ReindexTable(
                self.relation_name()?,
                concurrent,
                false,
            ));
        }
        if self.is("vacuum") || self.is("analyze") || self.is("analyse") {
            let vacuum = self.eat("vacuum");
            let mut parallel = None;
            if vacuum && self.eat("full") {
                return Ok(Statement::Rewrite(self.relation_name()?, None));
            }
            if vacuum && self.eat("(") {
                let mut freeze = false;
                let mut cleanup = false;
                let mut disable_skipping = false;
                loop {
                    if !freeze && self.eat("freeze") {
                        freeze = true;
                    } else if parallel.is_none() && self.eat("parallel") {
                        let n = self.sequence_integer()?;
                        if !(0..=1024).contains(&n) {
                            return Err(SqlError::new(
                                "22023",
                                "invalid number of parallel workers",
                            ));
                        }
                        parallel = Some(n as u16);
                    } else if !disable_skipping && self.eat("disable_page_skipping") {
                        // Native VACUUM already visits every tuple.
                        disable_skipping = true;
                    } else if !cleanup && self.eat("index_cleanup") {
                        self.expect("on")?;
                        cleanup = true;
                    } else {
                        return Err(SqlError::new(
                            "0A000",
                            "unsupported or repeated VACUUM option",
                        ));
                    }
                    if self.eat(")") {
                        break;
                    }
                    self.expect(",")?;
                }
            } else if vacuum {
                self.eat("freeze");
            }
            let analyze = self.eat("analyze") || self.eat("analyse");
            if ["full", "freeze", "verbose", "("]
                .iter()
                .any(|option| self.is(option))
            {
                return Err(SqlError::new("0A000", "VACUUM options are not supported"));
            }
            let table = if self.cursor == self.tokens.len() || self.is(";") {
                None
            } else {
                Some(self.relation_name()?)
            };
            return Ok(if vacuum {
                Statement::Vacuum(table, analyze, parallel)
            } else {
                Statement::Analyze(table)
            });
        }
        if self.eat("do") {
            return anonymous::statement(self);
        }
        if self.eat("security") {
            return self.security_label();
        }
        if self.eat("reassign") {
            self.expect("owned")?;
            self.expect("by")?;
            let old = self.identifier()?;
            self.expect("to")?;
            return Ok(RoleCommand::Reassign(old, self.identifier()?).statement());
        }
        if self.eat("alter") {
            if self.eat("large") {
                self.expect("object")?;
                let id = self.object_id()?;
                self.expect("owner")?;
                self.expect("to")?;
                return Ok(Administration::Large(
                    id,
                    administration::LargeChange::Owner(self.identifier()?),
                )
                .statement());
            }
            if self.eat("materialized") {
                self.expect("view")?;
                let name = self.relation_name()?;
                if self.eat("set") {
                    return self.set_method(name, true);
                }
                self.expect("alter")?;
                self.eat("column");
                let column = self.identifier()?;
                self.expect("set")?;
                self.expect("compression")?;
                return Ok(Statement::ColumnStorage(
                    name,
                    column,
                    StorageStrategy::Compression(self.identifier()?, true),
                ));
            }
            if self.eat("text") {
                self.expect("search")?;
                if self.eat("configuration") {
                    let name = self.relation_name()?;
                    return Ok(Administration::AlterMapping(
                        name,
                        Box::new(self.config_mapping()?),
                    )
                    .statement());
                }
                self.expect("dictionary")?;
                let name = self.relation_name()?;
                return Ok(
                    Administration::AlterDictionary(name, self.dictionary_options()?).statement(),
                );
            }
            if self.is("procedure") || self.is("function") || self.is("routine") {
                return self.alter_routine();
            }
            if self.eat("aggregate") {
                return self.rename_aggregate();
            }
            if self.eat("database") {
                return self.alter_database();
            }
            if self.eat("default") {
                self.expect("privileges")?;
                self.expect("for")?;
                self.expect("role")?;
                let role = self.identifier()?;
                if self.eat("in") {
                    self.expect("schema")?;
                    let schema = self.identifier()?;
                    let grant = self.eat("grant");
                    if !grant {
                        self.expect("revoke")?;
                    }
                    self.expect("all")?;
                    self.eat("privileges");
                    self.expect("on")?;
                    self.expect("tables")?;
                    self.expect(if grant { "to" } else { "from" })?;
                    return Ok(
                        RoleCommand::DefaultGrant(role, schema, self.identifier()?, grant)
                            .statement(),
                    );
                }
                let grant = self.eat("grant");
                if !grant {
                    self.expect("revoke")?;
                }
                self.expect("insert")?;
                self.expect("on")?;
                self.expect("tables")?;
                self.expect(if grant { "to" } else { "from" })?;
                if role != self.identifier()? {
                    return Err(SqlError::new(
                        "0A000",
                        "only owner INSERT defaults are supported",
                    ));
                }
                return Ok(Administration::DefaultInsert(role, grant).statement());
            }
            if self.eat("view") {
                let view = self.relation_name()?;
                self.expect("owner")?;
                self.expect("to")?;
                return Ok(RoleCommand::ViewOwner(view, self.identifier()?).statement());
            }
            if self.eat("schema") {
                let name = self.identifier()?;
                if self.eat("rename") {
                    self.expect("to")?;
                    return Ok(Administration::Schema(Box::new(SchemaCommand::Rename(
                        name,
                        self.identifier()?,
                    )))
                    .statement());
                }
                self.expect("owner")?;
                self.expect("to")?;
                return Ok(RoleCommand::SchemaOwner(name, self.identifier()?, false).statement());
            }
            if self.eat("operator") {
                return self.alter_operator();
            }
            if self.is("role") || self.is("user") || self.is("group") {
                return self.role_statement(true);
            }
            if self.eat("event") {
                return self.login_trigger("alter");
            }
            if self.eat("index") {
                let name = self.relation_name()?;
                if self.eat("attach") {
                    self.expect("partition")?;
                    return Ok(Statement::AttachIndex(name, self.relation_name()?));
                }
                if self.eat("alter") {
                    self.eat("column");
                    if self.at_identifier() {
                        self.identifier()?;
                        self.expect("set")?;
                        self.storage_options(false)?;
                        return Ok(Statement::IndexColumn(name, IndexColumnAction::SetOptions));
                    }
                    let pos = self.sequence_integer()?;
                    self.expect("set")?;
                    self.expect("statistics")?;
                    let target = if self.eat("default") {
                        -1
                    } else {
                        self.sequence_integer()?
                    };
                    return Ok(Statement::IndexColumn(
                        name,
                        IndexColumnAction::Statistics {
                            position: pos,
                            target,
                        },
                    ));
                }
                self.expect("set")?;
                if self.is("(")
                    && matches!(self.tokens.get(self.cursor+1).map(|t|&t.kind), Some(TokenKind::Word(n)) if matches!(n.as_str(),"fastupdate"|"gin_pending_list_limit"))
                {
                    return Ok(Statement::GinOptions(name, self.storage_options(false)?));
                }
                return Ok(Statement::HashMaintenance(
                    name,
                    Some(self.index_fillfactor()?),
                ));
            }
            if self.eat("type") {
                let start = self.cursor;
                let name = self.relation_name()?;
                if self.is("owner") {
                    self.cursor = start;
                    let ty = self.datatype()?;
                    self.expect("owner")?;
                    self.expect("to")?;
                    return Ok(Administration::RangeOwner(ty, self.identifier()?).statement());
                }
                if self.eat("rename") {
                    let change = if self.eat("value") {
                        let old = self.string_literal()?;
                        self.expect("to")?;
                        EnumChange::RenameValue(old, self.string_literal()?)
                    } else {
                        self.expect("to")?;
                        EnumChange::Rename(self.identifier()?)
                    };
                    return Ok(Statement::ChangeEnum(name, change));
                }
                if self.eat("alter") {
                    self.expect("attribute")?;
                    let field = self.identifier()?;
                    if self.eat("set") {
                        self.expect("data")?;
                    }
                    self.expect("type")?;
                    let ty = self.column_datatype(&field)?;
                    // CASCADE can propagate to typed tables. The engine
                    // rejects those dependencies before changing the type.
                    if !self.eat("cascade") {
                        self.eat("restrict");
                    }
                    return Ok(Statement::CastDdl(Box::new(
                        super::base::Ddl::AlterAttribute(name, field, ty),
                    )));
                }
                if self.eat("set") {
                    self.expect("(")?;
                    return self.base_options(name);
                }
                if !self.eat("add") {
                    return Err(SqlError::new("0A000", "unsupported ALTER TYPE operation"));
                }
                if self.eat("attribute") {
                    let field = self.identifier()?;
                    let ty = self.column_datatype(&field)?;
                    let component = match ty {
                        Type::MultiRange(kind) => Type::Range(kind.range()),
                        other => other,
                    };
                    if let Type::Range(super::ranges::Kind::User(
                        _,
                        super::ranges::Definition::Int4Composite(id, _),
                    )) = component
                    {
                        if self
                            .enums
                            .and_then(|r| r.resolve(name.schema.as_deref(), &name.name))
                            == Some(id)
                        {
                            return Err(SqlError::new(
                                "42P16",
                                format!("composite type {name} cannot be made a member of itself"),
                            ));
                        }
                    }
                    return Ok(Statement::CastDdl(Box::new(
                        super::base::Ddl::AddAttribute(name, field, ty),
                    )));
                }
                if !self.eat("value") {
                    return Err(SqlError::new("0A000", "unsupported ALTER TYPE operation"));
                }
                let if_not_exists = self.eat("if");
                if if_not_exists {
                    self.expect("not")?;
                    self.expect("exists")?;
                }
                let label = self.string_literal()?;
                let neighbor = if self.eat("before") {
                    Some((self.string_literal()?, false))
                } else if self.eat("after") {
                    Some((self.string_literal()?, true))
                } else {
                    None
                };
                return Ok(Statement::AddEnumValue(AddEnumValue {
                    name,
                    label,
                    neighbor,
                    if_not_exists,
                }));
            }
            if self.eat("sequence") {
                let name = self.relation_name()?;
                self.expect("owned")?;
                self.expect("by")?;
                let owner = if self.eat("none") {
                    None
                } else {
                    let first = self.identifier()?;
                    self.expect(".")?;
                    let second = self.identifier()?;
                    if self.eat(".") {
                        Some((RelationName::new(Some(first), second), self.identifier()?))
                    } else {
                        Some((RelationName::new(None, first), second))
                    }
                };
                return Ok(Statement::AlterSequenceOwner(name, owner));
            }
            self.expect("table")?;
            let only = self.eat("only");
            let name = self.relation_name()?;
            if self.eat("*") && (only || !(self.is("add") || self.is("rename"))) {
                return Err(self.fail("unsupported recursive ALTER TABLE"));
            }
            self.typed_alter(&name)?;
            if self.eat("rename") {
                if self.eat("to") {
                    return Ok(RoleCommand::RenameTable(name, self.identifier()?).statement());
                }
                self.expect("column")?;
                let old = self.identifier()?;
                self.expect("to")?;
                return Ok(
                    RoleCommand::RenameColumn(name, old, self.identifier()?, only).statement(),
                );
            }
            if self.eat("validate") {
                self.expect("constraint")?;
                return Ok(Statement::NullConstraint(name, self.identifier()?, None));
            }
            if self.eat("detach") {
                self.expect("partition")?;
                return Ok(Statement::DetachPartition(name, self.relation_name()?));
            }
            if self.eat("attach") {
                self.expect("partition")?;
                let child = self.relation_name()?;
                self.expect("for")?;
                self.expect("values")?;
                return Ok(Statement::AttachPartition(
                    name,
                    child,
                    self.partition_bound(None)?,
                ));
            }
            if self.eat("cluster") {
                self.expect("on")?;
                return Ok(Statement::ClusterMark(name, Some(self.identifier()?)));
            }
            let before = self.cursor;
            if self.eat("set") {
                if self.is("access") {
                    return self.set_method(name, false);
                }
                if self.eat("logged") {
                    return Ok(Statement::SetPersistence(name, false));
                }
                if self.eat("unlogged") {
                    return Ok(Statement::SetPersistence(name, true));
                }
                if self.eat("without") && self.eat("cluster") {
                    return Ok(Statement::ClusterMark(name, None));
                }
            }
            self.cursor = before;
            if self.eat("replica") {
                use super::engine::replica::Identity;
                self.expect("identity")?;
                let identity = if self.eat("full") {
                    Identity::Full
                } else if self.eat("nothing") {
                    Identity::Nothing
                } else if self.eat("default") {
                    Identity::Default
                } else {
                    self.expect("using")?;
                    self.expect("index")?;
                    Identity::Index(self.identifier()?)
                };
                return Ok(Statement::ReplicaIdentity(name, identity));
            }
            if self.is("reset")
                || (self.is("set")
                    && matches!(self.tokens.get(self.cursor+1).map(|t| &t.kind),Some(TokenKind::Symbol(s)) if s=="("))
            {
                let reset = self.eat("reset");
                if !reset {
                    self.expect("set")?;
                }
                return Ok(Statement::StorageOptions(
                    name,
                    self.storage_options(reset)?,
                    reset,
                ));
            }
            if self.eat("owner") {
                self.expect("to")?;
                return Ok(Administration::Owner(name, self.identifier()?).statement());
            }
            if self.eat("drop") {
                if self.eat("column") || !self.is("constraint") {
                    let mut columns = vec![self.identifier()?];
                    self.eat("restrict");
                    let mut addition = None;
                    while self.eat(",") {
                        if self.eat("add") {
                            self.eat("column");
                            addition = Some(Box::new((self.identifier()?, self.datatype()?)));
                            break;
                        }
                        self.expect("drop")?;
                        self.eat("column");
                        if columns.len() >= 128 {
                            return Err(SqlError::new("54000", "too many column drops"));
                        }
                        columns.push(self.identifier()?);
                        self.eat("restrict");
                    }
                    return Ok(Statement::ChangeColumn(name, columns, None, only, addition));
                }
                self.expect("constraint")?;
                let constraint = self.identifier()?;
                self.eat("restrict");
                if self.eat(",") {
                    if self.is("drop") {
                        let mut names = vec![constraint];
                        loop {
                            self.expect("drop")?;
                            self.expect("constraint")?;
                            names.push(self.identifier()?);
                            self.eat("restrict");
                            if !self.eat(",") {
                                break;
                            }
                        }
                        return Ok(Statement::DropConstraint(name, names));
                    }
                    self.expect("add")?;
                    let label = if self.eat("constraint") {
                        Some(self.identifier()?)
                    } else {
                        None
                    };
                    let mut spec = self.table_key(label, true)?;
                    if !spec.primary || spec.using_index.is_none() {
                        return Err(SqlError::new("0A000", "unsupported replacement constraint"));
                    }
                    spec.drop_constraint = Some(constraint);
                    return Ok(Statement::AddKey(name, Box::new(spec)));
                }
                return Ok(Statement::DropConstraint(name, vec![constraint]));
            }
            if self.eat("add") {
                if self.eat("column")
                    || ![
                        "constraint",
                        "not",
                        "check",
                        "foreign",
                        "unique",
                        "primary",
                        "exclude",
                    ]
                    .iter()
                    .any(|word| self.is(word))
                {
                    let mut additions = Vec::new();
                    loop {
                        let column = self.identifier()?;
                        let ty = self.datatype()?;
                        let required = self.eat("not");
                        if required {
                            self.expect("null")?;
                        }
                        additions.push((column, ty, required));
                        if !self.eat(",") {
                            break;
                        }
                        self.expect("add")?;
                        self.eat("column");
                    }
                    return Ok(RoleCommand::AddColumn(name, additions, only).statement());
                }
                let constraint = if self.eat("constraint") {
                    Some(self.identifier()?)
                } else {
                    None
                };
                if self.eat("not") {
                    self.expect("null")?;
                    let column = self.identifier()?;
                    self.expect("not")?;
                    self.expect("valid")?;
                    return Ok(Statement::NullConstraint(
                        name,
                        constraint.ok_or_else(|| {
                            SqlError::new("0A000", "expected a named NOT NULL constraint")
                        })?,
                        Some(column),
                    ));
                }
                if self.eat("check") {
                    let sql = self.check_definition()?;
                    let skip = self.eat("not");
                    if skip {
                        self.expect("valid")?;
                    }
                    return Ok(Statement::AddCheck(name, constraint, sql, skip));
                }
                if self.eat("foreign") {
                    return self.foreign_key(name, constraint);
                }
                let spec = self.table_key(constraint, true)?;
                if spec.primary
                    && !spec.deferrable
                    && spec.using_index.is_none()
                    && spec.include.is_empty()
                {
                    return Ok(Statement::AddPrimaryKey(
                        name,
                        spec.name,
                        spec.columns,
                        only,
                    ));
                }
                return Ok(Statement::AddKey(name, Box::new(spec)));
            }
            self.expect("alter")?;
            self.eat("column");
            let column = self.identifier()?;
            if self.eat("type") {
                let ty = self.datatype()?;
                let using = if self.eat("using") {
                    Some(Box::new(self.expr(0)?))
                } else {
                    None
                };
                return Ok(Statement::ChangeColumn(
                    name,
                    vec![column],
                    Some((ty, using)),
                    only,
                    None,
                ));
            }
            let set = self.eat("set");
            if !set {
                self.expect("drop")?;
            }
            if set && self.eat("compression") {
                return Ok(Statement::ColumnStorage(
                    name,
                    column,
                    StorageStrategy::Compression(self.identifier()?, false),
                ));
            }
            if set && self.eat("storage") {
                let strategy = match self.identifier()?.as_str() {
                    "main" => StorageStrategy::Main,
                    "external" => StorageStrategy::External,
                    "plain" => StorageStrategy::Plain,
                    "default" | "extended" => StorageStrategy::Extended,
                    _ => return Err(self.fail("unsupported storage strategy")),
                };
                return Ok(Statement::ColumnStorage(name, column, strategy));
            }
            if self.eat("not") {
                self.expect("null")?;
                return Ok(Statement::AlterNotNull(name, column, set, only));
            }
            self.expect("default")?;
            let default = if set { Some(self.expr(0)?) } else { None };
            return Ok(Statement::AlterDefault(name, column, default));
        }
        if self.eat("set") {
            let local = if self.eat("local") {
                true
            } else {
                if self.eat("session") && self.eat("authorization") {
                    let value = if self.eat("default") {
                        None
                    } else {
                        Some(self.setting_value(false)?)
                    };
                    return Ok(Statement::Setting(super::settings::SettingsCommand::Set {
                        local: false,
                        name: "session_authorization".into(),
                        value,
                    }));
                }
                false
            };
            let time_zone = self.eat("time");
            let name = if time_zone {
                self.expect("zone")?;
                "timezone".to_owned()
            } else {
                self.identifier()?
            };
            if !time_zone && name == "role" {
                if local {
                    return Err(SqlError::new("0A000", "SET LOCAL ROLE is not supported"));
                }
                if !self.eat("to") {
                    self.eat("=");
                }
                let value = if self.eat("none") || self.eat("default") {
                    None
                } else {
                    Some(self.setting_value(false)?)
                };
                return Ok(Statement::Setting(super::settings::SettingsCommand::Set {
                    local,
                    name,
                    value,
                }));
            }
            if !time_zone && !self.eat("to") {
                self.expect("=")?;
            }
            let value = if self.eat("default") {
                None
            } else {
                let quote_identifiers = name.eq_ignore_ascii_case("search_path");
                let mut values = vec![self.setting_value(quote_identifiers)?];
                while self.eat(",") {
                    values.push(self.setting_value(quote_identifiers)?);
                }
                Some(values.join(", "))
            };
            return Ok(Statement::Setting(super::settings::SettingsCommand::Set {
                local,
                name,
                value,
            }));
        }
        if self.eat("show") {
            let name = if self.eat("transaction") {
                self.expect("isolation")?;
                self.expect("level")?;
                "transaction_isolation".into()
            } else if self.eat("time") {
                self.expect("zone")?;
                "timezone".into()
            } else {
                self.identifier()?
            };
            return Ok(Statement::Setting(super::settings::SettingsCommand::Show {
                name,
            }));
        }
        if self.eat("reset") {
            let name = if self.eat("time") {
                self.expect("zone")?;
                Some("timezone".into())
            } else if self.eat("session") {
                self.expect("authorization")?;
                Some("session_authorization".into())
            } else if self.eat("all") {
                None
            } else {
                Some(self.identifier()?)
            };
            return Ok(Statement::Setting(
                super::settings::SettingsCommand::Reset { name },
            ));
        }
        if self.eat("start") {
            self.expect("transaction")?;
            return self.begin_transaction("START TRANSACTION");
        }
        if self.eat("savepoint") {
            return Ok(Statement::Savepoint(self.identifier()?));
        }
        if self.eat("release") {
            self.eat("savepoint");
            return Ok(Statement::Release(self.identifier()?));
        }
        if self.eat("begin") {
            if !self.eat("work") {
                self.eat("transaction");
            }
            return self.begin_transaction("BEGIN");
        }
        let control = if self.eat("commit") || self.eat("end") {
            Some(Statement::Commit)
        } else if self.eat("rollback") || self.eat("abort") {
            Some(Statement::Rollback)
        } else {
            None
        };
        if let Some(control) = control {
            if !self.eat("work") {
                self.eat("transaction");
            }
            if matches!(control, Statement::Rollback) && self.eat("to") {
                self.eat("savepoint");
                return Ok(Statement::RollbackTo(self.identifier()?));
            }
            return Ok(control);
        }
        if self.cursor == self.tokens.len() {
            return Ok(Statement::Empty);
        }
        if self.eat("(") {
            let query = self.parenthesized_arm()?;
            return self.select_tail(query).map(Statement::Select);
        }
        if self.eat("explain") {
            let start = self.cursor;
            if self.eat("(")
                && self.tokens[self.cursor..]
                    .iter()
                    .take_while(|t| !matches!(&t.kind,TokenKind::Symbol(s) if s==")"))
                    .any(|t| matches!(&t.kind,TokenKind::Word(s) if s=="analyze"))
            {
                let mut options = std::collections::BTreeSet::new();
                let mut analyze = false;
                loop {
                    let key = self.identifier()?;
                    if key == "analyze" && !analyze {
                        analyze = true;
                        if !self.eat("on") {
                            self.eat("true");
                        }
                    } else if analyze && options.is_empty() && key == "format" && self.eat("json") {
                        self.expect(")")?;
                        self.expect("select")?;
                        let query = self.project(Some(&mut None))?;
                        return self
                            .select_tail(query)
                            .map(|q| Statement::Explain(q, false, ExplainMode::AnalyzeJson));
                    } else if !matches!(key.as_str(), "costs" | "timing" | "summary" | "buffers")
                        || !options.insert(key)
                        || !(self.eat("off") || self.eat("false"))
                    {
                        return Err(SqlError::new("0A000", "unsupported EXPLAIN ANALYZE option"));
                    }
                    if !self.eat(",") {
                        break;
                    }
                }
                self.expect(")")?;
                if self.is("create")
                    && options.contains("costs")
                    && options.contains("timing")
                    && options.contains("summary")
                {
                    let mut statement = self.statement()?;
                    let ctas = match &mut statement {
                        Statement::CreateAs(_, _, _, ctas, _) => Some(ctas),
                        Statement::Prepared(cmd) => match cmd.as_mut() {
                            SqlPrepared::Execute(_, _, Some((_, _, ctas))) => Some(ctas),
                            _ => None,
                        },
                        _ => None,
                    }
                    .ok_or_else(|| SqlError::new("0A000", "unsupported EXPLAIN ANALYZE target"))?;
                    ctas.explain = true;
                    return Ok(statement);
                }
                if options.len() == 4 && self.eat("select") {
                    let query = self.project(Some(&mut None))?;
                    return self
                        .select_tail(query)
                        .map(|q| Statement::Explain(q, false, ExplainMode::Analyze));
                }
                if options.len() != 4 || !self.eat("update") {
                    return Err(SqlError::new(
                        "0A000",
                        "only analyzed positioned updates with costs, timing, summary and buffers disabled are supported",
                    ));
                }
                return self.update_statement(true);
            }
            self.cursor = start;
            if self.eat("select") {
                let query = self.project(Some(&mut None))?;
                return self
                    .select_tail(query)
                    .map(|q| Statement::Explain(q, false, ExplainMode::Costs));
            }
            let parenthesized = self.eat("(");
            let verbose = parenthesized && self.eat("verbose");
            if verbose {
                self.expect(",")?;
            }
            if !(parenthesized && self.eat("costs") && (self.eat("off") || self.eat("false"))) {
                return Err(SqlError::new(
                    "0A000",
                    "only EXPLAIN (COSTS OFF) SELECT is supported",
                ));
            }
            let json = if self.eat(",") {
                self.expect("format")?;
                self.expect("json")?;
                true
            } else {
                false
            };
            self.expect(")")?;
            if json && !self.is("insert") {
                return Err(SqlError::new("0A000", "unsupported JSON EXPLAIN target"));
            }
            if verbose && !self.is("select") {
                return Err(SqlError::new("0A000", "verbose EXPLAIN requires SELECT"));
            }
            if self.eat("declare") {
                self.identifier()?;
                self.eat("scroll");
                self.expect("cursor")?;
                self.expect("for")?;
            }
            if !json && self.eat("execute") {
                let (name, args) = self.execution()?;
                return Ok(Statement::Prepared(Box::new(SqlPrepared::Explain(
                    name, args,
                ))));
            }
            if self.eat("select") {
                let q = self.project(Some(&mut None))?;
                let select = self.select_tail(q)?;
                let mode = if !verbose && self.for_update(&select)? {
                    ExplainMode::LockRows
                } else {
                    ExplainMode::Plan
                };
                return Ok(Statement::Explain(select, verbose, mode));
            }
            if self.is("insert") {
                let insert = self.statement()?;
                if matches!(&insert,Statement::Insert(_, _, _, _, Some(_), queries)
                    if queries.is_empty())
                {
                    return Ok(Statement::ExplainInsert(Box::new(insert), json));
                }
                return Err(SqlError::new("0A000", "unsupported EXPLAIN INSERT target"));
            }
            if self.is("create") {
                match self.statement()? {
                    Statement::CreateAs(_, _, q, ..)
                    | Statement::Materialized(_, Materialize::Create(q, ..)) => {
                        return Ok(Statement::Explain(*q, false, ExplainMode::Plan));
                    }
                    Statement::Prepared(cmd) => {
                        if let SqlPrepared::Execute(name, args, Some(_)) = *cmd {
                            if args.is_empty() {
                                return Ok(Statement::Prepared(Box::new(SqlPrepared::Explain(
                                    name, args,
                                ))));
                            }
                        }
                    }
                    _ => {}
                }
            }
            return Err(SqlError::new("0A000", "unsupported EXPLAIN target"));
        }
        if self.eat("with") {
            return if self.eat("recursive") {
                self.recursive_select().map(Statement::Select)
            } else {
                self.nonrecursive_ctes()
            };
        }
        if self.eat("values") {
            let query = self.values_query(false)?;
            return self.select_tail(query).map(Statement::Select);
        }
        if self.eat("table") {
            let source = self.table_scan()?;
            return self
                .select_tail(Self::all_columns(source))
                .map(Statement::Select);
        }
        if self.eat("select") {
            let mut target = None;
            let q = self.project(Some(&mut target))?;
            let select = self.select_tail(q)?;
            if let Some(name) = target {
                return Ok(Statement::CreateAs(
                    name,
                    Vec::new(),
                    Box::new(select),
                    Ctas::new(true, false),
                    Vec::new(),
                ));
            }
            if self.for_update(&select)? {
                return Ok(Statement::LockRows(Box::new(select)));
            }
            return Ok(Statement::Select(select));
        }
        if self.eat("comment") {
            self.expect("on")?;
            if self.eat("large") {
                self.expect("object")?;
                let id = self.object_id()?;
                self.expect("is")?;
                let comment = if self.eat("null") {
                    None
                } else {
                    Some(self.string_literal()?).filter(|s| !s.is_empty())
                };
                return Ok(Administration::Large(
                    id,
                    administration::LargeChange::Comment(comment),
                )
                .statement());
            }
            if self.eat("role") {
                let name = self.identifier()?;
                self.expect("is")?;
                let text = if self.eat("null") {
                    None
                } else {
                    Some(self.string_literal()?).filter(|s| !s.is_empty())
                };
                return Ok(RoleCommand::Comment(name, text).statement());
            }

            if self.eat("aggregate") {
                return self.comment_aggregate();
            }
            if self.eat("operator") {
                return self.operator_comment();
            }
            if self.eat("statistics") {
                let target = self.relation_name()?;
                self.expect("is")?;
                let text = if self.eat("null") {
                    None
                } else {
                    Some(self.string_literal()?).filter(|s| !s.is_empty())
                };
                return Ok(Statement::CommentStatistics(target, text));
            }
            if self.eat("constraint") {
                let label = self.identifier()?;
                self.expect("on")?;
                let target = self.relation_name()?;
                self.expect("is")?;
                let text = if self.eat("null") {
                    None
                } else {
                    Some(self.string_literal()?).filter(|s| !s.is_empty())
                };
                return Ok(Statement::CommentConstraint(target, label, text));
            }
            let extension = self.eat("extension");
            let view = !extension && self.eat("view");
            let index = !extension && !view && self.eat("index");
            let type_comment = !extension && !view && !index && self.eat("type");
            let target = if extension {
                None
            } else if type_comment || view || index || self.eat("table") {
                Some((self.relation_name()?, None))
            } else if self.eat("column") {
                let first = self.identifier()?;
                self.expect(".")?;
                let second = self.identifier()?;
                if self.eat(".") {
                    Some((
                        RelationName::new(Some(first), second),
                        Some(self.identifier()?),
                    ))
                } else {
                    Some((RelationName::new(None, first), Some(second)))
                }
            } else {
                return Err(SqlError::new(
                    "0A000",
                    "only extension, table, index, view and column comments are supported",
                ));
            };
            let name = if extension {
                Some(self.identifier()?)
            } else {
                None
            };
            self.expect("is")?;
            let comment = if self.eat("null") {
                None
            } else {
                let Some(Token {
                    kind: TokenKind::String(text),
                    ..
                }) = self.tokens.get(self.cursor)
                else {
                    return Err(self.fail("expected comment string or NULL"));
                };
                let text = text.clone();
                self.cursor += 1;
                Some(text)
            };
            return Ok(match target {
                Some((name, _)) if type_comment => {
                    Statement::CastDdl(Box::new(super::base::Ddl::CommentType(name, comment)))
                }
                Some((name, _)) if index => Statement::CommentIndex(name, comment),
                Some((name, _)) if view => Statement::CommentView(name, comment),
                Some((name, column)) => Statement::CommentRelation(name, column, comment),
                None => Statement::CommentExtension(name.expect("extension name"), comment),
            });
        }
        if self.eat("create") {
            if self.eat("access") {
                self.expect("method")?;
                let name = self.identifier()?;
                self.expect("type")?;
                let table = self.eat("table");
                if !table {
                    self.expect("index")?;
                }
                self.expect("handler")?;
                return Ok(
                    Administration::CreateMethod(name, table, self.relation_name()?).statement(),
                );
            }
            if self.eat("statistics") {
                let name = self.relation_name()?;
                let defaults = !self.eat("(");
                if !defaults {
                    self.expect("mcv")?;
                    self.expect(")")?;
                }
                self.expect("on")?;
                let (keys, kind) = if defaults && self.eat("(") {
                    if self.eat("(") {
                        let source = self.identifier()?;
                        self.expect(")")?;
                        self.expect(".")?;
                        let field = self.identifier()?;
                        self.expect("is")?;
                        let negated = self.eat("not");
                        self.expect("null")?;
                        self.expect(")")?;
                        (vec![source], StatisticsKind::FieldNull(field, negated))
                    } else {
                        let first = self.identifier()?;
                        self.expect("||")?;
                        let second = self.identifier()?;
                        self.expect(")")?;
                        (vec![first, second], StatisticsKind::Concat)
                    }
                } else {
                    let mut keys = vec![self.identifier()?];
                    while self.eat(",") {
                        keys.push(self.identifier()?)
                    }
                    (
                        keys,
                        if defaults {
                            StatisticsKind::Default
                        } else {
                            StatisticsKind::Mcv
                        },
                    )
                };
                self.expect("from")?;
                return Ok(Statement::Statistics(
                    name,
                    Some(Box::new((self.relation_name()?, keys, kind))),
                ));
            }
            if self.is("conversion") || self.is("default") {
                let default = self.eat("default");
                self.expect("conversion")?;
                let name = self.relation_name()?;
                self.expect("for")?;
                let source = self.string_literal()?;
                self.expect("to")?;
                let destination = self.string_literal()?;
                self.expect("from")?;
                let function = self.relation_name()?;
                return Ok(Administration::Conversion(Box::new(
                    administration::Conversion::Create {
                        name,
                        source,
                        destination,
                        function,
                        default,
                    },
                ))
                .statement());
            }
            if self.is("server") || self.is("foreign") {
                return self.foreign_command(true, &mut None);
            }
            if self.eat("text") {
                self.expect("search")?;
                if self.eat("dictionary") {
                    let name = self.relation_name()?;
                    let options = self.dictionary_options()?;
                    return Ok(Administration::CreateDictionary(name, options).statement());
                }
                self.expect("configuration")?;
                let name = self.relation_name()?;
                self.expect("(")?;
                self.expect("copy")?;
                self.expect("=")?;
                let source = self.relation_name()?;
                self.expect(")")?;
                return Ok(Administration::CopyConfig(name, source).statement());
            }
            if self.eat("collation") {
                let name = self.identifier()?;
                self.expect("(")?;
                self.expect("provider")?;
                self.expect("=")?;
                self.expect("builtin")?;
                self.expect(",")?;
                self.expect("locale")?;
                self.expect("=")?;
                let locale = super::collation::Locale::parse(&self.string_literal()?)?;
                self.expect(")")?;
                return Ok(Statement::Collation(name, Some(locale)));
            }
            if self.eat("rule") {
                return self.write_rule();
            }
            if self.eat("database") {
                return self.create_database();
            }
            if self.eat("event") {
                return self.login_trigger("create");
            }
            if self.is("role") || self.is("user") || self.is("group") {
                return self.role_statement(false);
            }
            if self.eat("domain") {
                let name = self.relation_name()?;
                self.eat("as");
                let base = self.datatype()?;
                let mut labels = Vec::new();
                let mut checks = super::domains::Checks::default();
                // A bare DEFAULT NULL on a composite type has no expression
                // to store and cannot override any underlying type default.
                if matches!(base, Type::Composite(_)) && self.eat("default") && !self.eat("null") {
                    checks.row_default =
                        Some(super::domains::RowDefault::parse(self.expr(0)?, base)?);
                }
                if base == Type::Int4 && self.eat("not") {
                    self.expect("null")?;
                    checks.not_null = true;
                }
                if matches!(
                    base,
                    Type::Text
                        | Type::Int4
                        | Type::Composite(_)
                        | Type::Array(super::array::Element::Int4)
                ) {
                    if self.eat("check") {
                        self.expect("(")?;
                        let predicate = self.expr(0)?;
                        self.expect(")")?;
                        checks.container_expr(&predicate, base, self.enums)?;
                    }
                } else if matches!(base, Type::Int4Range | Type::Int4MultiRange) {
                    if self.eat("check") {
                        use super::domains::{Comparison, RangeCheck};
                        self.expect("(")?;
                        let upper = if self.eat("upper") {
                            true
                        } else {
                            self.expect("lower")?;
                            false
                        };
                        self.expect("(")?;
                        self.expect("value")?;
                        self.expect(")")?;
                        let operator = if self.eat("<") {
                            Comparison::Less
                        } else if self.eat("<=") {
                            Comparison::LessEqual
                        } else if self.eat(">") {
                            Comparison::Greater
                        } else if self.eat(">=") {
                            Comparison::GreaterEqual
                        } else {
                            return Err(SqlError::new(
                                "0A000",
                                "unsupported range domain comparison",
                            ));
                        };
                        let limit = i32::try_from(self.sequence_integer()?)
                            .map_err(|_| SqlError::new("22003", "integer out of range"))?;
                        self.expect(")")?;
                        checks.range = Some(RangeCheck {
                            upper,
                            operator,
                            limit,
                        });
                    }
                } else if base == Type::Uuid {
                    if self.eat("check") {
                        self.expect("(")?;
                        checks.function = Some(self.relation_name()?);
                        self.expect("(")?;
                        self.expect("value")?;
                        self.expect(")")?;
                        self.expect(")")?;
                    }
                } else if matches!(base, Type::Enum(_)) {
                    self.expect("check")?;
                    self.expect("(")?;
                    self.expect("value")?;
                    self.expect("in")?;
                    self.expect("(")?;
                    loop {
                        labels.push(self.string_literal()?);
                        if !self.eat(",") {
                            break;
                        }
                    }
                    self.expect(")")?;
                    self.expect(")")?;
                } else if !matches!(
                    base,
                    Type::Bool
                        | Type::Date
                        | Type::Int4
                        | Type::Varchar(None)
                        | Type::Text
                        | Type::TsVector
                        | Type::Base(_)
                ) {
                    return Err(SqlError::new("0A000", "unsupported domain base type"));
                }
                return Ok(Administration::CreateDomain(name, base, labels, checks).statement());
            }
            if self.eat("operator") {
                return if !self.is("class") {
                    self.domain_equality(true)
                } else {
                    self.hash_class()
                };
            }
            if self.eat("tablespace") {
                let name = self.identifier()?;
                self.expect("location")?;
                let Some(TokenKind::String(location)) =
                    self.tokens.get(self.cursor).map(|t| &t.kind)
                else {
                    return Err(self.fail("expected tablespace location"));
                };
                self.cursor += 1;
                return Ok(Statement::CreateTablespace(name, location.clone()));
            }
            let replace = if self.eat("or") {
                self.expect("replace")?;
                true
            } else {
                false
            };
            let unique = self.eat("unique");
            if unique || self.is("index") {
                if replace {
                    return Err(self.fail("CREATE OR REPLACE INDEX is not supported"));
                }
                self.expect("index")?;
                let concurrent = self.eat("concurrently");
                let if_not_exists = self.eat("if");
                if if_not_exists {
                    self.expect("not")?;
                    self.expect("exists")?;
                    if self.is("on") {
                        return Err(self.syntax());
                    }
                }
                let name = if self.is("on") {
                    None
                } else {
                    Some(self.identifier()?)
                };
                self.expect("on")?;
                let only = self.eat("only");
                let table = self.relation_name()?;
                let method = if self.eat("using") {
                    self.identifier()?
                } else {
                    "btree".into()
                };
                if only && method != "btree" {
                    return Err(SqlError::new(
                        "0A000",
                        "ONLY requires an ordinary B-tree index",
                    ));
                }
                let obsolete = method == "rtree";
                let method = if obsolete { "gist".to_owned() } else { method };
                match method.as_str() {
                    "btree" => (),
                    "hash" | "brin" | "gin" | "gist" | "spgist" if !unique => (),
                    "hash" | "brin" | "gin" | "gist" | "spgist" => {
                        return Err(SqlError::new(
                            "0A000",
                            format!("{method} does not support unique indexes"),
                        ));
                    }
                    _ if !unique => {
                        self.expect("(")?;
                        let column = self.identifier()?;
                        self.expect(")")?;
                        return Ok(Statement::CreateIndex(
                            name,
                            table,
                            vec![column],
                            IndexKind::Gist(1, vec![], None, vec![], Some(method.into_boxed_str())),
                            concurrent,
                            if_not_exists,
                        ));
                    }
                    _ => return Err(SqlError::new("0A000", "unsupported index access method")),
                };
                let mut inet_ops = false;
                let mut vector_ops = Vec::new();
                let mut brin_classes = Vec::new();
                let mut circle_expression = None;
                let mut range_expression = None;
                let mut kd_points = false;
                let ordinary = method == "btree" && !unique;
                let mut classes = Vec::new();
                self.expect("(")?;
                let mut columns = Vec::new();
                let mut order = Vec::new();
                let mut expressions = Vec::new();
                let mut c_collation = Vec::new();
                let mut posix_collation = Vec::new();
                let mut lower_keys = Vec::new();
                let mut upper_keys = Vec::new();
                let mut md5_keys = Vec::new();
                let mut numeric_keys = Vec::new();
                let mut date_keys = Vec::new();
                let mut concat_keys = Vec::new();
                let mut coalesce_keys = Vec::new();
                loop {
                    if ordinary && self.eat("(") {
                        let start = self
                            .tokens
                            .get(self.cursor)
                            .ok_or_else(|| self.fail("expected index expression"))?
                            .position
                            - 1;
                        let expr = self.expr(0)?;
                        let end = self
                            .tokens
                            .get(self.cursor)
                            .ok_or_else(|| self.fail("expected )"))?
                            .position
                            - 1;
                        self.expect(")")?;
                        if let ExprKind::Column(None, name) = expr.kind {
                            columns.push(name);
                        } else {
                            expressions
                                .push((columns.len(), self.source[start..end].iter().collect()));
                            let label = match expr.kind {
                                ExprKind::Call(name, _) => name,
                                _ => "expr".into(),
                            };
                            columns.push(label);
                        }
                    } else if unique && self.eat("(") {
                        let key = self.expr(0)?;
                        self.expect(")")?;
                        if let ExprKind::Literal(Value::Integer(n), Type::Int4) = key.kind {
                            numeric_keys.push((columns.len(), NumericKey::Constant(n as i32)));
                            columns.push("expr".to_owned());
                        } else {
                            let inner = match key.kind {
                                ExprKind::Call(name, mut args)
                                    if name == "\0collate_c" && args.len() == 1 =>
                                {
                                    let ExprKind::Cast(inner, Type::Text, ..) = args.remove(0).kind
                                    else {
                                        return Err(SqlError::new(
                                            "0A000",
                                            "expected an integer cast to text",
                                        ));
                                    };
                                    numeric_keys.push((columns.len(), NumericKey::TextC));
                                    inner
                                }
                                ExprKind::Cast(inner, Type::Date, ..) => {
                                    date_keys.push(columns.len());
                                    inner
                                }
                                ExprKind::Binary(op, inner, rhs) if op == "||" => {
                                    let ExprKind::Column(None, right) = rhs.kind else {
                                        return Err(SqlError::new(
                                            "0A000",
                                            "expected a text column in concatenation index",
                                        ));
                                    };
                                    concat_keys.push((columns.len(), right, ConcatForm::Operator));
                                    inner
                                }
                                ExprKind::Binary(op, numerator, inner) if op == "/" => {
                                    let ExprKind::Literal(Value::Integer(n), Type::Int4) =
                                        numerator.kind
                                    else {
                                        return Err(SqlError::new(
                                            "0A000",
                                            "expected integer numerator",
                                        ));
                                    };
                                    numeric_keys
                                        .push((columns.len(), NumericKey::Divide(n as i32)));
                                    inner
                                }
                                ExprKind::Binary(op, inner, offset) if op == "+" => {
                                    let ExprKind::Literal(Value::Integer(n), Type::Int4) =
                                        offset.kind
                                    else {
                                        return Err(SqlError::new(
                                            "0A000",
                                            "expected an integer constant offset",
                                        ));
                                    };
                                    numeric_keys.push((columns.len(), NumericKey::Add(n as i32)));
                                    inner
                                }
                                _ => {
                                    return Err(SqlError::new(
                                        "0A000",
                                        "unsupported unique index expression",
                                    ));
                                }
                            };
                            let ExprKind::Column(None, column) = inner.kind else {
                                return Err(SqlError::new(
                                    "0A000",
                                    "expected a unique index column",
                                ));
                            };
                            columns.push(column);
                        }
                    } else {
                        let name = self.identifier()?;
                        if unique
                            && name == "coalesce"
                            && self.is("(")
                            && matches!(self.tokens[self.cursor - 1].kind, TokenKind::Word(_))
                        {
                            let (column, fallback) = self.coalesce_index_key()?;
                            coalesce_keys.push((columns.len(), fallback));
                            columns.push(column);
                        } else if unique && name == "textcat" && self.eat("(") {
                            let left = self.identifier()?;
                            self.expect(",")?;
                            let right = self.identifier()?;
                            self.expect(")")?;
                            concat_keys.push((columns.len(), right, ConcatForm::Function));
                            columns.push(left);
                        } else if unique && name == "abs" && self.eat("(") {
                            numeric_keys.push((columns.len(), NumericKey::Abs));
                            columns.push(self.identifier()?);
                            self.expect(")")?;
                        } else if method == "gist"
                            && columns.is_empty()
                            && name == "circle"
                            && self.is("(")
                        {
                            self.cursor -= 1;
                            circle_expression = Some(Box::new(self.expr(0)?));
                            columns.push(name);
                        } else if method == "spgist" && name == "int4range" && self.is("(") {
                            self.cursor -= 1;
                            range_expression = Some(Box::new(self.expr(0)?));
                            columns.push(name);
                        } else if ((ordinary && name != "lower") || method == "brin")
                            && self.is("(")
                        {
                            let start = self.tokens[self.cursor - 1].position - 1;
                            self.expect("(")?;
                            self.arguments()?;
                            let end = self.tokens[self.cursor - 1].position;
                            expressions
                                .push((columns.len(), self.source[start..end].iter().collect()));
                            columns.push(name);
                        } else if ((method == "btree" && name == "lower")
                            || (unique && matches!(name.as_str(), "md5" | "upper")))
                            && self.eat("(")
                        {
                            let arg = self.expr(0)?;
                            self.expect(")")?;
                            let arg = match arg.kind {
                                ExprKind::Cast(inner, Type::Text, ..) => inner.kind,
                                other => other,
                            };
                            let ExprKind::Column(None, column) = arg else {
                                return Err(SqlError::new(
                                    "0A000",
                                    format!("{name} index keys require a text column"),
                                ));
                            };
                            if name == "md5" {
                                md5_keys.push(columns.len());
                            } else if name == "upper" {
                                upper_keys.push(columns.len());
                            } else {
                                lower_keys.push(columns.len());
                            }
                            columns.push(column);
                        } else {
                            columns.push(name);
                        }
                    }
                    if method == "gist" && self.eat("tsvector_ops") {
                        vector_ops.resize(columns.len(), None);
                        if self.is("(") {
                            let options = self.storage_options(false)?;
                            let [(name, value)] = options.as_slice() else {
                                return Err(SqlError::new(
                                    "22023",
                                    "invalid tsvector_ops parameters",
                                ));
                            };
                            if name != "siglen" {
                                return Err(SqlError::new(
                                    "22023",
                                    format!(r#"unrecognized parameter "{name}""#),
                                ));
                            }
                            let length = value
                                .parse::<u16>()
                                .ok()
                                .filter(|n| (1..=2024).contains(n))
                                .ok_or_else(|| {
                                    SqlError::new("22023", "invalid signature length")
                                })?;
                            vector_ops[columns.len() - 1] = Some(length);
                        }
                    } else if method == "gist" && self.eat("inet_ops") {
                        if columns.len() != 1 {
                            return Err(SqlError::new(
                                "0A000",
                                "inet_ops must be the first GiST key",
                            ));
                        }
                        inet_ops = true;
                    }
                    if method == "spgist" && self.eat("kd_point_ops") {
                        kd_points = true;
                    }
                    if method == "brin"
                        && self.at_identifier()
                        && !self.is("asc")
                        && !self.is("desc")
                        && !self.is("nulls")
                        && !self.is("collate")
                    {
                        let class = self.relation_name()?;
                        if !class.catalog_visible() {
                            return Err(SqlError::new(
                                "0A000",
                                "only built-in BRIN operator classes are supported",
                            ));
                        }
                        let mut options = Vec::new();
                        if self.eat("(") {
                            loop {
                                let key = self.identifier()?;
                                self.expect("=")?;
                                let sign = if self.eat("-") {
                                    "-"
                                } else {
                                    self.eat("+");
                                    ""
                                };
                                let Some(
                                    TokenKind::Decimal(value)
                                    | TokenKind::Number(value)
                                    | TokenKind::String(value),
                                ) = self.tokens.get(self.cursor).map(|t| &t.kind)
                                else {
                                    return Err(self.fail("expected numeric BRIN option"));
                                };
                                options.push((key, format!("{sign}{value}")));
                                self.cursor += 1;
                                if self.eat(")") {
                                    break;
                                }
                                self.expect(",")?;
                            }
                        }
                        brin_classes.push(BrinClass {
                            name: class.name,
                            options,
                        });
                    } else if method == "brin" {
                        brin_classes.push(BrinClass {
                            name: String::new(),
                            options: Vec::new(),
                        });
                    }
                    if unique && method == "btree" && self.eat("collate") {
                        let name = self.relation_name()?;
                        if !name.catalog_visible() || !matches!(name.name.as_str(), "C" | "POSIX") {
                            return Err(SqlError::new(
                                "0A000",
                                "unsupported unique index collation",
                            ));
                        }
                        if name.name == "C" {
                            c_collation.push(columns.len() - 1);
                        } else {
                            posix_collation.push(columns.len() - 1);
                        }
                    }
                    if matches!(method.as_str(), "btree" | "hash")
                        && self.at_identifier()
                        && !self.is("asc")
                        && !self.is("desc")
                        && !self.is("nulls")
                        && !self.is("collate")
                    {
                        let name = self.relation_name()?;
                        let options = self.eat("(");
                        if options {
                            loop {
                                if self.is(")") {
                                    return Err(self.fail("syntax error at or near \")\""));
                                }
                                self.identifier()?;
                                if self.eat("=") {
                                    if self.is(")") {
                                        return Err(self.fail("syntax error at or near \")\""));
                                    }
                                    self.setting_value(false)?;
                                }
                                if self.eat(")") {
                                    break;
                                }
                                self.expect(",")?;
                            }
                        }
                        classes.push(IndexClass {
                            position: columns.len() - 1,
                            name,
                            options,
                        });
                    }
                    if !ordinary
                        && !unique
                        && (self.is("asc") || self.is("desc") || self.is("nulls"))
                    {
                        return Err(SqlError::new(
                            "0A000",
                            "key ordering is only supported for ordinary btree indexes",
                        ));
                    }
                    if ordinary || unique {
                        let descending = self.eat("desc");
                        if !descending {
                            self.eat("asc");
                        }
                        let nulls_first = if self.eat("nulls") {
                            if self.eat("first") {
                                true
                            } else {
                                self.expect("last")?;
                                false
                            }
                        } else {
                            descending
                        };
                        order.push(IndexOrder {
                            descending,
                            nulls_first,
                            lower: ordinary && lower_keys.last() == Some(&order.len()),
                            class: None,
                        });
                    }
                    if let Some(TokenKind::Word(word) | TokenKind::Quoted(word)) =
                        self.tokens.get(self.cursor).map(|t| &t.kind)
                    {
                        return Err(self.fail(&format!("syntax error at or near \"{word}\"")));
                    }
                    if self.eat(")") {
                        break;
                    }
                    self.expect(",")?;
                }
                if inet_ops && self.is("include") {
                    return Err(SqlError::new(
                        "0A000",
                        "inet_ops with INCLUDE is not supported",
                    ));
                }
                if (method == "spgist" || method == "gist" && self.is("include"))
                    && columns.len() != 1
                {
                    return Err(SqlError::new("0A000", "GiST requires one key column"));
                }
                // Generated names use the complete list. Only key columns have order entries.
                let key_count = columns.len();
                if self.eat("include") {
                    if !matches!(method.as_str(), "btree" | "gist" | "spgist") {
                        return Err(SqlError::new(
                            "0A000",
                            format!("access method \"{method}\" does not support included columns"),
                        ));
                    }
                    self.expect("(")?;
                    loop {
                        if self.is("(") {
                            return Err(SqlError::new(
                                "0A000",
                                "INCLUDE expressions are not supported",
                            ));
                        }
                        columns.push(self.identifier()?);
                        if self.is("asc")
                            || self.is("desc")
                            || self.is("nulls")
                            || self.is("collate")
                        {
                            return Err(SqlError::new(
                                "42P17",
                                "included columns cannot specify ordering or collation",
                            ));
                        }
                        if self.at_identifier() {
                            return Err(SqlError::new(
                                "42P17",
                                "including column does not support an operator class",
                            ));
                        }
                        if self.eat(")") {
                            break;
                        }
                        self.expect(",")?;
                    }
                    if columns.len() > 32 {
                        return Err(SqlError::new(
                            "54011",
                            "cannot use more than 32 columns in an index",
                        ));
                    }
                }
                let nulls_not_distinct = if unique && self.eat("nulls") {
                    let not = self.eat("not");
                    self.expect("distinct")?;
                    not
                } else {
                    false
                };
                let mut dedup = None;
                let fillfactor = if method == "btree" && self.eat("with") {
                    let mut factor = None;
                    for (key, val) in self.storage_options(false)? {
                        if key == "deduplicate_items" {
                            if dedup.is_some() {
                                return Err(SqlError::new(
                                    "22023",
                                    r#"parameter "deduplicate_items" specified more than once"#,
                                ));
                            }
                            let setting = Box::new(BtreeDedup {
                                value: val,
                                first: factor.is_none(),
                            });
                            setting.enabled()?;
                            dedup = Some(setting);
                            continue;
                        }
                        if unique || key != "fillfactor" {
                            return Err(SqlError::new(
                                "22023",
                                format!("unrecognized parameter \"{key}\""),
                            ));
                        }
                        if factor.is_some() {
                            return Err(SqlError::new(
                                "22023",
                                "parameter \"fillfactor\" specified more than once",
                            ));
                        }
                        let n = val.parse::<i32>().map_err(|_| {
                            SqlError::new(
                                "22023",
                                format!("invalid value for integer option \"fillfactor\": {val}"),
                            )
                        })?;
                        if !(10..=100).contains(&n) {
                            return Err(SqlError::new(
                                "22023",
                                format!("value {n} out of bounds for option \"fillfactor\""),
                            )
                            .detail("Valid values are between \"10\" and \"100\"."));
                        }
                        factor = Some(n as u8);
                    }
                    factor
                } else if matches!(method.as_str(), "hash" | "spgist") && self.eat("with") {
                    Some(self.index_fillfactor()?)
                } else {
                    None
                };
                let predicate = if matches!(method.as_str(), "btree" | "hash") && self.eat("where")
                {
                    let start = self
                        .tokens
                        .get(self.cursor)
                        .ok_or_else(|| self.fail("expected index predicate"))?
                        .position
                        - 1;
                    self.expr(0)?;
                    let end = self
                        .tokens
                        .get(self.cursor)
                        .map_or(self.source.len(), |token| token.position - 1);
                    Some(self.source[start..end].iter().collect())
                } else {
                    None
                };
                if method == "hash" && columns.len() != 1 {
                    return Err(SqlError::new(
                        "0A000",
                        "access method \"hash\" does not support multicolumn indexes",
                    ));
                }
                let include = columns.len() - key_count;
                return Ok(Statement::CreateIndex(
                    name,
                    table,
                    columns,
                    if method == "hash" {
                        IndexKind::Hash {
                            class: classes.pop(),
                            predicate,
                            fillfactor,
                        }
                    } else if method == "gin" {
                        IndexKind::Gin(if self.eat("with") {
                            self.storage_options(false)?
                        } else {
                            Vec::new()
                        })
                    } else if method == "spgist" {
                        IndexKind::SpGist(fillfactor, range_expression, kd_points)
                    } else if obsolete {
                        IndexKind::Rtree
                    } else if method == "gist" {
                        if !vector_ops.is_empty()
                            && (inet_ops || circle_expression.is_some() || include != 0)
                        {
                            return Err(SqlError::new(
                                "0A000",
                                "unsupported text search GiST keys",
                            ));
                        }
                        if inet_ops {
                            IndexKind::InetGist
                        } else {
                            IndexKind::Gist(
                                key_count,
                                if self.eat("with") {
                                    self.storage_options(false)?
                                } else {
                                    Vec::new()
                                },
                                circle_expression,
                                vector_ops,
                                None,
                            )
                        }
                    } else if method == "brin" {
                        let pages = if self.eat("with") {
                            self.expect("(")?;
                            self.expect("pages_per_range")?;
                            self.expect("=")?;
                            let n = self.sequence_integer()?;
                            self.expect(")")?;
                            if !(1..=131072).contains(&n) {
                                return Err(SqlError::new(
                                    "22023",
                                    format!(
                                        r#"value {n} out of bounds for option "pages_per_range""#
                                    ),
                                )
                                .detail(r#"Valid values are between "1" and "131072"."#));
                            }
                            Some(n as u32)
                        } else {
                            None
                        };
                        if !expressions.is_empty()
                            && (key_count != 1 || brin_classes.iter().any(|c| !c.name.is_empty()))
                        {
                            return Err(SqlError::new(
                                "0A000",
                                "BRIN expressions require one default operator class key",
                            ));
                        }
                        IndexKind::Brin(pages, brin_classes, expressions.pop().map(|(_, sql)| sql))
                    } else if unique {
                        IndexKind::Unique {
                            order,
                            dedup,
                            only,
                            include,
                            classes,
                            c_collation,
                            posix_collation,
                            lower_keys,
                            upper_keys,
                            md5_keys,
                            numeric_keys,
                            date_keys,
                            concat_keys,
                            coalesce_keys,
                            nulls_not_distinct,
                            predicate,
                        }
                    } else {
                        IndexKind::Ordinary {
                            dedup,
                            fillfactor,
                            only,
                            classes,
                            predicate,
                            order,
                            expressions,
                        }
                    },
                    concurrent,
                    if_not_exists,
                ));
            }
            if !replace && self.eat("materialized") {
                self.expect("view")?;
                let name = self.relation_name()?;
                let mut aliases = Vec::new();
                if self.eat("(") {
                    loop {
                        aliases.push(self.identifier()?);
                        if self.eat(")") {
                            break;
                        }
                        self.expect(",")?;
                    }
                }
                let method = self.table_method()?;
                self.expect("as")?;
                self.expect("select")?;
                return Ok(Statement::Materialized(
                    name,
                    Materialize::Create(
                        Box::new(self.select()?),
                        self.with_data()?,
                        aliases,
                        method,
                    ),
                ));
            }
            let temp_view = (self.is("temp") || self.is("temporary"))
                && matches!(self.tokens.get(self.cursor+1).map(|t|&t.kind),Some(TokenKind::Word(word)) if word=="view");
            if temp_view {
                self.cursor += 1;
            }
            if self.eat("view") {
                let mut name = self.relation_name()?;
                if temp_view {
                    if name
                        .schema
                        .as_deref()
                        .is_some_and(|schema| schema != "pg_temp")
                    {
                        return Err(SqlError::new(
                            "42P16",
                            "cannot create temporary relation in non-temporary schema",
                        ));
                    }
                    name.schema = Some("pg_temp".into());
                }
                let mut columns = Vec::new();
                if self.eat("(") {
                    loop {
                        columns.push(self.identifier()?);
                        if self.eat(")") {
                            break;
                        }
                        self.expect(",")?;
                    }
                }
                let invoker = if self.eat("with") {
                    self.expect("(")?;
                    self.expect("security_invoker")?;
                    let flag = if self.eat("=") {
                        if self.eat("false") || self.eat("off") {
                            false
                        } else {
                            self.expect("true")?;
                            true
                        }
                    } else {
                        true
                    };
                    self.expect(")")?;
                    flag
                } else {
                    false
                };
                self.expect("as")?;
                self.expect("select")?;
                let mut target = None;
                let query = self.project(Some(&mut target))?;
                if target.is_some() {
                    return Err(SqlError::new("0A000", "views must not contain SELECT INTO"));
                }
                let query = self.select_tail(query)?;
                let check = if self.eat("with") {
                    let mode = if self.eat("local") {
                        CheckOption::Local
                    } else {
                        self.eat("cascaded");
                        CheckOption::Cascaded
                    };
                    self.expect("check")?;
                    self.expect("option")?;
                    Some(mode)
                } else {
                    None
                };
                return Ok(Statement::CreateView(
                    name,
                    query,
                    columns,
                    replace,
                    ViewOptions {
                        security_invoker: invoker,
                        check,
                    },
                ));
            }
            if self.eat("aggregate") {
                return self.create_aggregate(replace);
            }
            let procedure = self.eat("procedure");
            if procedure || self.eat("function") {
                return self.create_function(replace, procedure);
            }
            if replace {
                return Err(SqlError::new(
                    "0A000",
                    "only function and view replacement is supported",
                ));
            }
            if self.eat("trigger") {
                let name = self.identifier()?;
                let after = self.eat("after");
                if !after {
                    self.expect("before")?;
                }
                if self.eat("truncate") {
                    self.expect("on")?;
                    let table = self.relation_name()?;
                    if self.eat("for") {
                        self.eat("each");
                        if self.eat("row") {
                            return Err(SqlError::new(
                                "0A000",
                                "TRUNCATE FOR EACH ROW triggers are not supported",
                            ));
                        }
                        self.expect("statement")?;
                    }
                    self.expect("execute")?;
                    if !self.eat("procedure") {
                        self.expect("function")?;
                    }
                    let function = self.relation_name()?;
                    self.expect("(")?;
                    let mut args = Vec::new();
                    if !self.eat(")") {
                        loop {
                            args.push(self.string_literal()?);
                            if !self.eat(",") {
                                break;
                            }
                        }
                        self.expect(")")?;
                    }
                    return Ok(Statement::CreateTrigger(
                        name,
                        table,
                        String::new(),
                        TriggerWhen::Truncate { after, args },
                        function,
                    ));
                }
                let (mut insert, mut update, mut delete) = (false, false, false);
                loop {
                    let event = if self.eat("insert") {
                        &mut insert
                    } else if self.eat("delete") {
                        &mut delete
                    } else {
                        self.expect("update")?;
                        &mut update
                    };
                    if *event {
                        return Err(self.fail("duplicate trigger event"));
                    }
                    *event = true;
                    if !self.eat("or") {
                        break;
                    }
                }
                let column = if !after && insert && update && !delete && self.eat("of") {
                    self.identifier()?
                } else {
                    String::new()
                };
                self.expect("on")?;
                let table = self.relation_name()?;
                let transition = if after && update && !insert && !delete && self.eat("referencing")
                {
                    self.expect("new")?;
                    self.expect("table")?;
                    self.eat("as");
                    Some(self.identifier()?)
                } else {
                    None
                };
                self.expect("for")?;
                self.expect("each")?;
                let statement = if transition.is_some() {
                    self.expect("statement")?;
                    true
                } else {
                    after && insert && !update && !delete && self.eat("statement")
                };
                if !statement {
                    self.expect("row")?;
                }
                let condition = if let Some(name) = transition {
                    TriggerWhen::AfterUpdateStatement(name)
                } else if statement {
                    TriggerWhen::AfterInsertStatement
                } else if column.is_empty() {
                    TriggerWhen::Events {
                        after,
                        insert,
                        update,
                        delete,
                    }
                } else {
                    self.expect("when")?;
                    self.expect("(")?;
                    let condition = TriggerWhen::from_expr(self.expr(0)?)?;
                    self.expect(")")?;
                    condition
                };
                self.expect("execute")?;
                if !self.eat("procedure") {
                    self.expect("function")?;
                }
                let function = self.relation_name()?;
                self.expect("(")?;
                self.expect(")")?;
                return Ok(Statement::CreateTrigger(
                    name, table, column, condition, function,
                ));
            }
            if self.eat("extension") {
                let if_not_exists = if self.eat("if") {
                    self.expect("not")?;
                    self.expect("exists")?;
                    true
                } else {
                    false
                };
                let name = self.identifier()?;
                if self.eat("with") && !self.is("schema") {
                    return Err(SqlError::new(
                        "0A000",
                        "only extension SCHEMA options are supported",
                    ));
                }
                let schema = if self.eat("schema") {
                    Some(self.identifier()?)
                } else {
                    None
                };
                return Ok(Statement::CreateExtension(name, schema, if_not_exists));
            }

            if self.eat("schema") {
                return self.schema_definition();
            }
            if self.eat("cast") {
                return self.cast_ddl(false);
            }
            if self.eat("type") {
                let name = self.relation_name()?;
                if !self.is("as") {
                    return self.base_ddl(name);
                }
                self.expect("as")?;
                if self.eat("range") {
                    return Ok(Statement::CreateRange(name, self.range_definition()?));
                }
                if self.is("(") {
                    return self.composite(name);
                }
                if !self.eat("enum") {
                    return Err(SqlError::new(
                        "0A000",
                        "expected CREATE TYPE AS ENUM or RANGE",
                    ));
                }
                self.expect("(")?;
                let mut labels = Vec::new();
                if !self.eat(")") {
                    loop {
                        labels.push(self.string_literal()?);
                        if self.eat(")") {
                            break;
                        }
                        self.expect(",")?;
                    }
                }
                return Ok(Statement::CreateEnum(name, labels));
            }
            if self.eat("sequence") {
                if self.is("if") {
                    return Err(SqlError::new(
                        "0A000",
                        "CREATE SEQUENCE IF NOT EXISTS is not supported",
                    ));
                }
                let name = self.relation_name()?;
                return Ok(Statement::CreateSequence(name, self.sequence_options()?));
            }
            let unlogged = self.eat("unlogged");
            let temporary = !unlogged && (self.eat("temp") || self.eat("temporary"));
            if temporary && self.eat("sequence") {
                let mut name = self.relation_name()?;
                if name.schema.as_deref().is_some_and(|s| s != "pg_temp") {
                    return Err(SqlError::new(
                        "42P16",
                        "cannot create temporary relation in non-temporary schema",
                    ));
                }
                name.schema = Some("pg_temp".into());
                return Ok(Statement::CreateSequence(name, self.sequence_options()?));
            }
            self.expect("table")?;
            let if_not_exists = self.eat("if");
            if if_not_exists {
                self.expect("not")?;
                self.expect("exists")?
            }
            let name_position = self.tokens.get(self.cursor).map_or(1, |t| t.position);
            let mut name = self.relation_name()?;
            if unlogged && name.schema.as_deref() == Some("pg_temp") {
                return Err(SqlError::new(
                    "42P16",
                    "only temporary relations may be created in temporary schemas",
                )
                .at(name_position));
            }
            if temporary {
                if name
                    .schema
                    .as_deref()
                    .is_some_and(|schema| schema != "pg_temp")
                {
                    return Err(SqlError::new(
                        "42P16",
                        "cannot create temporary relation in non-temporary schema",
                    )
                    .at(name_position));
                }
                name.schema = Some("pg_temp".into());
            }
            if !temporary && !unlogged && self.eat("of") {
                return self.typed_table(name, if_not_exists);
            }
            if self.eat("partition") {
                self.expect("of")?;
                let parent = self.relation_name()?;
                let mut entries = CreateOptions::default();
                let mut checks = Vec::new();
                if self.eat("(") {
                    loop {
                        if self.is("constraint") || self.is("check") {
                            let label = if self.eat("constraint") {
                                Some(self.identifier()?)
                            } else {
                                None
                            };
                            self.expect("check")?;
                            checks.push(self.create_check(label)?);
                        } else {
                            self.partition_column(&name.name, &mut entries, &mut checks)?;
                        }
                        if self.eat(")") {
                            break;
                        }
                        self.expect(",")?;
                    }
                }
                if self.eat("default") {
                    entries.parents = vec![parent];
                    entries.default_bound = true;
                    entries.bound_position = Some(self.tokens[self.cursor - 1].position);
                    self.partition_tail(&mut entries)?;
                    entries.on_commit = self.on_commit(&name)?;
                    return Ok(Statement::Create(name, vec![], checks, Box::new(entries)));
                }
                self.expect("for")?;
                self.expect("values")?;
                let mut create = self.bounded_partition(name, parent)?;
                if let Statement::Create(_, _, predicates, options) = &mut create {
                    options.keys = entries.keys;
                    options.partition_columns = entries.partition_columns;
                    *predicates = checks;
                }
                return Ok(create);
            }
            // A CTAS column list gives names without data types.
            let mut aliases = Vec::new();
            if self.is("(")
                && matches!(self.tokens.get(self.cursor + 2).map(|t| &t.kind),
                Some(TokenKind::Symbol(s)) if s == "," || s == ")")
            {
                self.cursor += 1;
                loop {
                    aliases.push(self.identifier()?);
                    if self.eat(")") {
                        break;
                    }
                    self.expect(",")?;
                }
            }
            if !aliases.is_empty()
                || self.is("as")
                || self.is("with")
                || self.is("on")
                || self.is("using")
            {
                let method = self.table_method()?;
                let reloptions = if self.eat("with") {
                    self.relation_options(false, true)?
                } else {
                    Vec::new()
                };
                let on_commit = self.on_commit(&name)?;
                self.expect("as")?;
                if self.eat("execute") {
                    let (id, args) = self.execution()?;
                    let data = if self.eat("with") {
                        let data = !self.eat("no");
                        self.expect("data")?;
                        data
                    } else {
                        true
                    };
                    return Ok(Statement::Prepared(Box::new(SqlPrepared::Execute(
                        id,
                        args,
                        Some((
                            name,
                            aliases,
                            Ctas {
                                method,
                                reloptions,
                                on_commit,
                                ..Ctas::new(data, if_not_exists)
                            },
                        )),
                    ))));
                }
                let wrapped = self.eat("(");
                let query = if self.eat("values") {
                    let values = self.values_query(false)?;
                    self.select_tail(values)?
                } else {
                    self.expect("select")?;
                    self.select()?
                };
                if wrapped {
                    self.expect(")")?;
                }
                let with_data = self.with_data()?;
                if unlogged {
                    return Err(SqlError::new("0A000", "unlogged CTAS is unsupported"));
                }
                return Ok(Statement::CreateAs(
                    name,
                    aliases,
                    Box::new(query),
                    Ctas {
                        method,
                        reloptions,
                        on_commit,
                        ..Ctas::new(with_data, if_not_exists)
                    },
                    Vec::new(),
                ));
            }
            self.expect("(")?;
            let mut options = CreateOptions {
                unlogged,
                if_not_exists,
                ..Default::default()
            };
            let mut columns = Vec::new();
            let mut checks = Vec::new();
            loop {
                if columns.is_empty()
                    && checks.is_empty()
                    && options.like.is_empty()
                    && self.eat(")")
                {
                    break;
                }
                if self.eat("like") {
                    if options.like.len() >= 128 {
                        return Err(SqlError::new("54000", "LIKE clause limit exceeded"));
                    }
                    options.like.push(self.like_clause(columns.len())?);
                    if self.eat(")") {
                        break;
                    }
                    self.expect(",")?;
                    continue;
                }
                let upcoming = |offset: usize, word: &str| matches!(self.tokens.get(self.cursor+offset).map(|t|&t.kind),Some(TokenKind::Word(w)) if w==word);
                let named_key =
                    self.is("constraint") && (upcoming(2, "unique") || upcoming(2, "primary"));
                if named_key
                    || self.is("primary")
                    || self.is("unique")
                    || self.is("exclude") && upcoming(2, "btree")
                {
                    if options.if_not_exists || options.keys.len() >= 32 {
                        return Err(SqlError::new("0A000", "unsupported table key options"));
                    }
                    let name = if self.eat("constraint") {
                        Some(self.identifier()?)
                    } else {
                        None
                    };
                    options.keys.push(self.table_key(name, false)?);
                    if self.eat(")") {
                        break;
                    }
                    self.expect(",")?;
                    continue;
                }
                if self.is("exclude") || self.is("constraint") && upcoming(2, "exclude") {
                    if options.exclusions.len() >= 32 || options.if_not_exists {
                        return Err(SqlError::new(
                            "0A000",
                            "unsupported exclusion constraint options",
                        ));
                    }
                    let name = if self.eat("constraint") {
                        Some(self.identifier()?)
                    } else {
                        None
                    };
                    self.expect("exclude")?;
                    self.expect("using")?;
                    self.expect("gist")?;
                    self.expect("(")?;
                    let column = self.identifier()?;
                    self.expect("with")?;
                    let overlap = if self.eat("=") {
                        self.expect(",")?;
                        let column = self.identifier()?;
                        self.expect("with")?;
                        Some(column)
                    } else {
                        None
                    };
                    self.expect("&&")?;
                    self.expect(")")?;
                    let mut include = Vec::new();
                    if self.eat("include") {
                        if overlap.is_some() {
                            return Err(SqlError::new(
                                "0A000",
                                "INCLUDE on compound GiST exclusions is unsupported",
                            ));
                        }
                        self.expect("(")?;
                        loop {
                            include.push(self.identifier()?);
                            if include.len() >= 32 {
                                return Err(SqlError::new(
                                    "54011",
                                    "cannot use more than 32 columns in an index",
                                ));
                            }
                            if self.eat(")") {
                                break;
                            }
                            self.expect(",")?;
                        }
                    }
                    options.exclusions.push(GistExclusion {
                        name,
                        column,
                        overlap,
                        include,
                    });
                    if self.eat(")") {
                        break;
                    }
                    self.expect(",")?;
                    continue;
                }
                if self.is("constraint") || self.is("check") {
                    let check_name = if self.eat("constraint") {
                        Some(self.identifier()?)
                    } else {
                        None
                    };
                    if !self.eat("check") {
                        return Err(SqlError::new(
                            "0A000",
                            "only named table CHECK constraints are supported",
                        ));
                    }
                    checks.push(self.create_check(check_name)?);
                    if checks.len() > 32 {
                        return Err(SqlError::new(
                            "54000",
                            "CHECK constraint count limit exceeded",
                        ));
                    }
                    if self.eat(")") {
                        break;
                    }
                    if !self.eat(",") {
                        return Err(SqlError::new(
                            "0A000",
                            "CHECK constraint options are not supported",
                        ));
                    }
                    continue;
                }
                let column = self.identifier()?;
                let serial = if self.eat("serial") || self.eat("serial4") {
                    Some(Type::Int4)
                } else if self.eat("bigserial") || self.eat("serial8") {
                    Some(Type::Int8)
                } else if self.eat("smallserial") || self.eat("serial2") {
                    Some(Type::Int2)
                } else {
                    None
                };
                let position = self.tokens.get(self.cursor).map_or(1, |t| t.position);
                let ty = if let Some(ty) = serial {
                    options.serial.push((
                        column.clone(),
                        super::sequence::Options {
                            ty: Some(ty),
                            ..Default::default()
                        },
                    ));
                    ty
                } else {
                    self.table_column_datatype(&column)?
                };
                let ty = if ty == Type::Text && self.eat("collate") {
                    let name = self.identifier()?;
                    let locale = super::collation::Locale::builtin(&name).ok_or_else(|| {
                        SqlError::new("42704", format!("collation \"{name}\" does not exist"))
                    })?;
                    Type::Collated(locale)
                } else {
                    ty
                };
                if matches!(ty, Type::Base(_))
                    && self.is("(")
                    && self.enums.is_some_and(|r| {
                        matches!(r.base.layout(ty), Ok(super::base::Layout::Widget))
                    })
                {
                    self.expect("(")?;
                    let modifier = self
                        .numeric_modifier()
                        .map_err(|e| e.at(position))?
                        .typmod();
                    options.base_modifiers.push((column.clone(), modifier));
                }
                if self.eat("compression") {
                    options
                        .compression
                        .push((column.clone(), self.identifier()?));
                }
                let mut nullability = serial.map(|_| true);
                let mut constraint_name: Option<String> = None;
                let mut default = None;
                loop {
                    if self.eat("primary") {
                        self.expect("key")?;
                        if options.primary.replace(column.clone()).is_some() {
                            return Err(SqlError::new(
                                "42P16",
                                format!(
                                    "multiple primary keys for table \"{}\" are not allowed",
                                    name.name
                                ),
                            ));
                        }
                        if self.eat("deferrable") {
                            self.expect("initially")?;
                            self.expect("deferred")?;
                            options.deferred_primary = true;
                        }
                        continue;
                    }
                    let explicit = if self.eat("constraint") {
                        if let Some(Token {
                            kind: TokenKind::Word(word),
                            ..
                        }) = self.tokens.get(self.cursor)
                        {
                            if super::keywords::COL_ID_FORBIDDEN.contains(&word.as_str()) {
                                return Err(
                                    self.fail(&format!("syntax error at or near \"{word}\""))
                                );
                            }
                        }
                        let value = self.identifier()?;
                        if value.is_empty() || value.len() > 63 || value.contains('\0') {
                            return Err(SqlError::new(
                                "0A000",
                                "constraint names must contain 1 to 63 bytes and no zero byte",
                            ));
                        }
                        if !self.is("not")
                            && !self.is("check")
                            && !self.is("references")
                            && !self.is("unique")
                            && !self.is("primary")
                        {
                            return Err(SqlError::new(
                                "0A000",
                                "unsupported named column constraint",
                            ));
                        }
                        Some(value)
                    } else {
                        None
                    };
                    if self.eat("check") {
                        checks.push(self.create_check(explicit)?);
                        continue;
                    }
                    if self.is("unique") || self.is("primary") {
                        let primary = self.eat("primary");
                        self.expect(if primary { "key" } else { "unique" })?;
                        if options.keys.len() >= 32 {
                            return Err(SqlError::new("54000", "too many table constraints"));
                        }
                        options.keys.push(TableKey {
                            deferrable: self.eat("deferrable"),
                            name: explicit,
                            primary,
                            exclusion: false,
                            columns: vec![column.clone()],
                            include: Vec::new(),
                            using_index: None,
                            drop_constraint: None,
                            position: None,
                        });
                        continue;
                    }
                    if self.eat("references") {
                        let parent = self.relation_name()?;
                        let target = if self.eat("(") {
                            let field = self.identifier()?;
                            self.expect(")")?;
                            Some(field)
                        } else {
                            None
                        };
                        options.references.push(Reference {
                            on_delete: self.delete_action()?,
                            name: explicit,
                            column: column.clone(),
                            parent,
                            target,
                        });
                        continue;
                    }
                    if self.eat("generated") {
                        let mode = self.generation()?;
                        if default.is_some()
                            || serial.is_some()
                            || options.generated.contains_key(&column)
                        {
                            return Err(SqlError::new("42601", "conflicting generation clauses"));
                        }
                        if mode.identity() {
                            if !matches!(ty, Type::Int2 | Type::Int4 | Type::Int8) {
                                return Err(SqlError::new(
                                    "22023",
                                    "identity column type must be smallint, integer, or bigint",
                                ));
                            }
                            if nullability == Some(false) {
                                return Err(SqlError::new(
                                    "42601",
                                    "identity columns cannot be nullable",
                                ));
                            }
                            nullability = Some(true);
                            let mut sequence = if self.eat("(") {
                                if self.is(")") {
                                    return Err(self.fail("expected sequence option"));
                                }
                                let sequence = self.sequence_options()?;
                                self.expect(")")?;
                                if sequence.ty.is_some() {
                                    return Err(SqlError::new(
                                        "42601",
                                        "conflicting or redundant options",
                                    ));
                                }
                                sequence
                            } else {
                                super::sequence::Options::default()
                            };
                            sequence.ty = Some(ty);
                            options.serial.push((column.clone(), sequence));
                        }
                        options.generated.insert(column.clone(), mode);
                        continue;
                    }
                    if self.eat("default") {
                        if default.is_some()
                            || serial.is_some()
                            || options.generated.contains_key(&column)
                        {
                            return Err(SqlError::new(
                                "42601",
                                format!(
                                    "multiple default values specified for column \"{column}\" of table \"{}\"",
                                    name.name
                                ),
                            ));
                        }
                        let outer = self.memberships.replace(Vec::new());
                        let parsed = self.column_default_expr();
                        self.memberships = outer;
                        let value = parsed.map_err(|error| {
                            if ["+", "-", "*", "/", "."].iter().any(|token| self.is(token)) {
                                SqlError::new("0A000", "column default expression is not supported")
                            } else {
                                error
                            }
                        })?;
                        value.check_column_default(&self.tokens)?;
                        default = Some(value);
                        if !self.is(",")
                            && !self.is(")")
                            && !self.is("not")
                            && !self.is("null")
                            && !self.is("default")
                            && !self.is("primary")
                            && !self.is("references")
                            && !self.is("constraint")
                        {
                            return Err(SqlError::new(
                                "0A000",
                                "column default expression is not supported",
                            ));
                        }
                        continue;
                    }
                    let not_null = if self.eat("not") {
                        self.expect("null")?;
                        true
                    } else if self.eat("null") {
                        false
                    } else {
                        break;
                    };
                    if nullability.is_some_and(|previous| previous != not_null) {
                        return Err(SqlError::new(
                            "42601",
                            format!(
                                "conflicting NULL/NOT NULL declarations for column \"{column}\" of table \"{}\"",
                                name.name
                            ),
                        ));
                    }
                    nullability = Some(not_null);
                    if let Some(value) = explicit {
                        if let Some(previous) = &constraint_name {
                            if previous != &value {
                                return Err(SqlError::new(
                                    "XX000",
                                    format!(
                                        "conflicting not-null constraint names \"{previous}\" and \"{value}\""
                                    ),
                                ));
                            }
                        }
                        constraint_name = Some(value);
                    }
                    if not_null && self.eat("no") {
                        self.expect("inherit")?;
                        options.local_not_null.push(column.clone());
                    }
                    if self.is("no") || self.is("deferrable") || self.is("initially")
                        || (self.is("not") && !self.tokens.get(self.cursor + 1).is_some_and(|token| matches!(&token.kind, TokenKind::Word(word) if word == "null")))
                    {
                        return Err(SqlError::new("0A000", "NOT NULL constraint options are not supported"));
                    }
                }
                columns.push((
                    column,
                    ty,
                    nullability.unwrap_or(false).then_some(constraint_name),
                    default,
                ));
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
            if self.eat("inherits") {
                self.expect("(")?;
                loop {
                    options.parents.push(self.relation_name()?);
                    if self.eat(")") {
                        break;
                    }
                    self.expect(",")?;
                }
            }
            if !self.is("partition") {
                options.method = self.table_method()?;
            }
            if self.eat("with") {
                options.reloptions = self.relation_options(false, true)?;
            } else if self.eat("without") {
                self.expect("oids")?;
            }
            if self.eat("partition") {
                self.expect("by")?;
                let hash = self.eat("hash");
                options.list_key = !hash && self.eat("list");
                if !hash && !options.list_key && !self.eat("range") {
                    let strategy = self.identifier()?;
                    return Err(SqlError::new(
                        "22023",
                        format!(r#"unrecognized partitioning strategy "{strategy}""#),
                    )
                    .at(self.tokens[self.cursor - 1].position));
                }
                self.expect("(")?;
                loop {
                    options
                        .key_positions
                        .push(self.tokens.get(self.cursor).map_or(1, |t| t.position));
                    if options.list_key
                        && options.range_keys.is_empty()
                        && self.row_partition_key(&name.name, &mut options, &columns)?
                    {
                        break;
                    }
                    self.partition_key(&mut options, hash)?;
                    if !hash && self.eat("collate") {
                        options
                            .key_collations
                            .insert(options.key_positions.len() - 1, self.identifier()?);
                    }
                    if !hash && self.at_identifier() {
                        let position = self.tokens[self.cursor].position;
                        let name = self.relation_name()?;
                        options.key_classes.insert(
                            options.key_positions.len() - 1,
                            IndexClass {
                                position,
                                name,
                                options: false,
                            },
                        );
                    }
                    if hash {
                        options.hash_ops.push(if self.is(",") || self.is(")") {
                            None
                        } else {
                            Some(self.identifier()?)
                        });
                    }
                    if !self.eat(",") {
                        break;
                    }
                }
                self.expect(")")?;
                if unlogged {
                    return Err(SqlError::new(
                        "0A000",
                        "partitioned tables cannot be unlogged",
                    ));
                }
                if (!options.range_offsets.is_empty() || !options.key_calls.is_empty())
                    && (options.primary.is_some() || !options.keys.is_empty())
                {
                    return Err(SqlError::new(
                        "0A000",
                        "unique constraints on range expressions are unsupported",
                    ));
                }
                if !options.parents.is_empty() {
                    return Err(SqlError::new(
                        "42P17",
                        "cannot create partitioned table as inheritance child",
                    ));
                }
                if options.list_key && options.row_key.is_none() && options.range_keys.len() > 1 {
                    return Err(SqlError::new(
                        "42P17",
                        r#"cannot use "list" partition strategy with more than one column"#,
                    ));
                }
                if options.list_lower && (options.primary.is_some() || !options.keys.is_empty())
                    || options.primary.is_some() && options.deferred_primary
                {
                    return Err(SqlError::new(
                        "0A000",
                        "unsupported partitioned table options",
                    ));
                }
            }
            if !options.range_keys.is_empty() {
                options.method = self.table_method()?;
            }
            options.on_commit = self.on_commit(&name)?;
            options.space = if self.eat("tablespace") {
                Some(self.identifier()?)
            } else {
                None
            };
            return Ok(Statement::Create(name, columns, checks, Box::new(options)));
        }
        if self.eat("delete") {
            self.expect("from")?;
            let name = self.query_relation()?;
            let alias = self.optional_relation_alias()?;
            if self.is("using") {
                return Err(SqlError::new("0A000", "DELETE USING is not supported"));
            }
            self.memberships = Some(Vec::new());
            return Ok(Statement::Mutation(
                name,
                None,
                self.mutation_filter()?,
                Box::new(MutationScope {
                    alias,
                    returning: self.mutation_returning()?,
                    ..Default::default()
                }),
                self.memberships.take().unwrap(),
            ));
        }
        if self.eat("copy") {
            let prefix = self.copy_binary_prefix();
            let name = self.relation_name()?;
            let columns = if self.eat("(") {
                let columns = self.copy_columns()?;
                self.expect(")")?;
                Some(columns)
            } else {
                None
            };
            self.expect("from")?;
            let path = if self.eat("stdin") || self.eat("stdout") {
                None
            } else if let Some(TokenKind::String(path)) =
                self.tokens.get(self.cursor).map(|t| &t.kind)
            {
                self.cursor += 1;
                Some(path.clone())
            } else {
                return Err(SqlError::new(
                    "0A000",
                    "COPY requires STDIN, STDOUT or a file path",
                ));
            };
            let binary = prefix || self.copy_binary_format();
            if binary && (path.is_none() || !(self.is(";") || self.cursor == self.tokens.len())) {
                return Err(SqlError::new(
                    "0A000",
                    "binary COPY requires a table and a file without extra options",
                ));
            }
            let mut opts = self.copy_options(None)?;
            opts.binary = binary;
            opts.filter = self.mutation_filter()?;
            return Ok(Statement::CopyFrom(name, columns, path, Box::new(opts)));
        }
        if self.eat("update") {
            return self.update_statement(false);
        }
        if self.eat("insert") {
            self.expect("into")?;
            let name = self.query_relation()?;
            let alias = self.eat("as").then(|| self.identifier()).transpose()?;
            let target = name.name.clone();
            let select_source = |parser: &Self| {
                parser.is("(")
                    && matches!(
                parser.tokens.get(parser.cursor+1).map(|t| &t.kind),
                Some(TokenKind::Word(word)) if word == "select")
            };
            let outer = self.memberships.replace(Vec::new());
            let columns = if !select_source(self) && self.eat("(") {
                Some(self.insert_columns()?)
            } else {
                None
            };
            if self.is("default") {
                if columns.is_some() {
                    return Err(self.fail("syntax error at or near \"DEFAULT\""));
                }
                self.cursor += 1;
                self.memberships = outer;
                self.expect("values")?;
                return Ok(Statement::Insert(
                    name,
                    columns,
                    vec![vec![]],
                    self.returning(&target, alias.as_deref(), None)?,
                    None,
                    Vec::new(),
                ));
            }
            let wrapped = select_source(self);
            if wrapped || self.eat("select") {
                let select = if wrapped {
                    self.expect("(")?;
                    self.expect("select")?;
                    let query = self.nested_select()?;
                    self.expect(")")?;
                    query
                } else {
                    self.select()?
                };
                let queries = std::mem::replace(&mut self.memberships, outer).unwrap();
                let conflict = self.conflict(&target, alias.as_deref())?;
                if !select.sources.is_empty()
                    || select.filter.is_some()
                    || !select.unions.is_empty()
                    || select.having.is_some()
                    || !select.group_by.is_empty()
                    || !select.order.is_empty()
                    || select.limit.is_some()
                    || select.offset.is_some()
                    || !select.memberships.is_empty()
                    // Set-valued targets can produce zero or many INSERT inputs.
                    || select.items.iter().any(|item|matches!(item,Item::Expr(e,_) if set_target(e)))
                    // A row from SELECT arrives as a record. Only VALUES can
                    // coerce its anonymous fields directly to the target.
                    || select.items.iter().any(|item|matches!(item, Item::Expr(Expr{kind:ExprKind::Row(_),..},_)))
                    || select.distinct
                {
                    if !queries.is_empty() {
                        return Err(SqlError::new(
                            "0A000",
                            "subqueries in INSERT SELECT targets are not supported",
                        ));
                    }
                    return Ok(Statement::InsertSelect(
                        name,
                        columns,
                        Box::new(select),
                        self.returning(&target, alias.as_deref(), conflict.as_deref())?,
                        conflict,
                    ));
                }
                let mut row = Vec::new();
                for item in select.items {
                    let Item::Expr(expr, _) = item else {
                        return Err(self.fail("SELECT * requires a source"));
                    };
                    row.push(expr);
                }
                return Ok(Statement::Insert(
                    name,
                    columns,
                    vec![row],
                    self.returning(&target, alias.as_deref(), conflict.as_deref())?,
                    conflict,
                    queries,
                ));
            }
            self.expect("values")?;
            let mut rows = Vec::new();
            loop {
                self.expect("(")?;
                if self.is(")") {
                    return Err(self.fail("syntax error at or near \")\""));
                }
                let mut row = Vec::new();
                loop {
                    row.push(self.expr(0)?);
                    if self.eat(")") {
                        break;
                    }
                    self.expect(",")?;
                }
                rows.push(row);
                if !self.eat(",") {
                    break;
                }
            }
            // VALUES may still be followed by SELECT clauses that this
            // executor does not support. Other bare words and literals
            // cannot follow the final row.
            if self
                .tokens
                .get(self.cursor)
                .is_some_and(|token| match &token.kind {
                    TokenKind::Word(word) => !matches!(
                        word.as_str(),
                        "on" | "returning"
                            | "order"
                            | "limit"
                            | "offset"
                            | "fetch"
                            | "for"
                            | "union"
                            | "intersect"
                            | "except"
                    ),
                    TokenKind::Symbol(_) => false,
                    _ => true,
                })
            {
                return Err(self.syntax());
            }
            let queries = std::mem::replace(&mut self.memberships, outer).unwrap();
            let conflict = self.conflict(&target, alias.as_deref())?;
            if let Some(func) = rows.iter().flatten().find(|expr| expr.returns_set()) {
                if rows.len() != 1 {
                    func.require_scalar("VALUES")?;
                }
                if !queries.is_empty() {
                    return Err(SqlError::new(
                        "0A000",
                        "subqueries with set-returning VALUES are unsupported",
                    ));
                }
                let select = Self::insert_set_source(rows.pop().expect("single VALUES row"))?;
                return Ok(Statement::InsertSelect(
                    name,
                    columns,
                    Box::new(select),
                    self.returning(&target, alias.as_deref(), conflict.as_deref())?,
                    conflict,
                ));
            }
            return Ok(Statement::Insert(
                name,
                columns,
                rows,
                self.returning(&target, alias.as_deref(), conflict.as_deref())?,
                conflict,
                queries,
            ));
        }
        if self.eat("refresh") {
            self.expect("materialized")?;
            self.expect("view")?;
            let concurrent = self.eat("concurrently");
            return Ok(Statement::Materialized(
                self.relation_name()?,
                Materialize::Refresh {
                    concurrent,
                    data: self.with_data()?,
                },
            ));
        }
        if self.eat("drop") {
            if self.eat("statistics") {
                return Ok(Statement::Statistics(self.relation_name()?, None));
            }
            return self.drop_statement();
        }
        // Some valid SQL commands have no statement parser yet. Keep those
        // distinct from spellings that cannot begin an SQL statement.
        if matches!(self.tokens.get(self.cursor).map(|t| &t.kind),
            Some(TokenKind::Word(word)) if matches!(word.as_str(),
                "analyse" | "analyze" | "call" | "close" | "commit" | "discard" |
                "fetch" | "import" | "merge" | "move" | "rollback"))
            || self.is("(")
        {
            Err(SqlError::new("0A000", "statement is not supported"))
        } else {
            Err(self.syntax())
        }
    }

    fn table_key(&mut self, name: Option<String>, alter: bool) -> Result<TableKey> {
        let position = self.tokens.get(self.cursor).map(|t| t.position);
        let exclusion = self.eat("exclude");
        let primary = if exclusion {
            self.expect("using")?;
            self.expect("btree")?;
            false
        } else if self.eat("primary") {
            self.expect("key")?;
            true
        } else {
            self.expect("unique")?;
            false
        };
        let mut spec = TableKey {
            deferrable: false,
            name,
            primary,
            exclusion,
            columns: Vec::new(),
            include: Vec::new(),
            using_index: None,
            drop_constraint: None,
            position: None,
        };
        if alter && !exclusion && self.eat("using") {
            self.expect("index")?;
            spec.using_index = Some(self.identifier()?);
            spec.position = position;
            return Ok(spec);
        }
        self.expect("(")?;
        loop {
            spec.columns.push(self.identifier()?);
            if exclusion {
                self.expect("with")?;
                self.expect("=")?;
            }
            if self.eat(")") {
                break;
            }
            self.expect(",")?;
        }
        if self.eat("include") {
            self.expect("(")?;
            loop {
                spec.include.push(self.identifier()?);
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        spec.deferrable = !exclusion && self.eat("deferrable");
        if spec.include.len() + spec.columns.len() > 32 {
            return Err(SqlError::new(
                "54011",
                "cannot use more than 32 columns in an index",
            ));
        }
        Ok(spec)
    }

    fn storage_options(&mut self, reset: bool) -> Result<Vec<(String, String)>> {
        self.relation_options(reset, false)
    }

    fn relation_options(
        &mut self,
        reset: bool,
        accept_oids_off: bool,
    ) -> Result<Vec<(String, String)>> {
        self.expect("(")?;
        let mut options = Vec::new();
        loop {
            let mut key = self.identifier()?;
            if self.eat(".") {
                if key != "toast" {
                    return Err(SqlError::new(
                        "22023",
                        format!("unrecognized parameter namespace \"{key}\""),
                    ));
                }
                key = format!("toast.{}", self.identifier()?);
            }
            let val = if self.eat("=") {
                if reset {
                    return Err(SqlError::new(
                        "42601",
                        "RESET must not include values for parameters",
                    ));
                }
                let signed = self.is("-") || self.is("+");
                if let Some(TokenKind::Decimal(val)) = self
                    .tokens
                    .get(self.cursor + usize::from(signed))
                    .map(|t| &t.kind)
                {
                    let v = if self.is("-") {
                        format!("-{val}")
                    } else {
                        val.clone()
                    };
                    self.cursor += 1 + usize::from(signed);
                    v
                } else {
                    self.setting_value(false)?
                }
            } else {
                "true".to_owned()
            };
            if options.len() >= 64 || val.len() > 1024 {
                return Err(SqlError::new("54000", "storage options too large"));
            }
            if accept_oids_off && key == "oids" {
                let integer = matches!(self.tokens[self.cursor - 1].kind, TokenKind::Number(_));
                let enabled = match val.to_ascii_lowercase().as_str() {
                    "false" | "off" => false,
                    "true" | "on" => true,
                    "0" | "1" if integer => val == "1",
                    _ => return Err(SqlError::new("42601", "oids requires a Boolean value")),
                };
                if enabled {
                    return Err(SqlError::new(
                        "0A000",
                        "tables declared WITH OIDS are not supported",
                    ));
                }
            } else {
                options.push((key, val));
            }
            if self.eat(")") {
                break;
            }
            self.expect(",")?;
        }
        Ok(options)
    }
    fn partition_storage(&mut self) -> Result<Vec<(String, String)>> {
        if self.eat("with") {
            self.storage_options(false)
        } else {
            Ok(Vec::new())
        }
    }

    fn partition_column(
        &mut self,
        table: &str,
        options: &mut CreateOptions,
        checks: &mut Vec<CheckDefinition>,
    ) -> Result<()> {
        let name = self.identifier()?;
        if options.partition_columns.contains_key(&name) {
            return Err(SqlError::new(
                "42701",
                format!(r#"column "{name}" specified more than once"#),
            ));
        }
        if self.eat("with") {
            self.expect("options")?;
        }
        let mut column = PartitionColumn::default();
        loop {
            let label = if self.eat("constraint") {
                Some(self.identifier()?)
            } else {
                None
            };
            if label.is_none() && self.eat("collate") {
                let locale = self.partition_collation()?;
                if column.collation.replace(locale).is_some() {
                    return Err(SqlError::new(
                        "42601",
                        "multiple COLLATE clauses not allowed",
                    ));
                }
            } else if self.eat("unique") {
                options.keys.push(TableKey {
                    columns: vec![name.clone()],
                    name: label,
                    primary: false,
                    deferrable: false,
                    exclusion: false,
                    using_index: None,
                    drop_constraint: None,
                    position: None,
                    include: Vec::new(),
                });
            } else if self.eat("not") {
                self.expect("null")?;
                if column.required.replace(label).is_some() {
                    return Err(SqlError::new(
                        "0A000",
                        "duplicate partition column NOT NULL constraints",
                    ));
                }
            } else if self.eat("check") {
                checks.push(self.create_check(label)?);
            } else if label.is_none() && self.eat("default") {
                if column.default.is_some() {
                    return Err(SqlError::new("42601",format!(r#"multiple default values specified for column "{name}" of table "{table}""#)).at(self.tokens[self.cursor-1].position));
                }
                let value = self.expr(0)?;
                value.check_column_default(&self.tokens)?;
                column.default = Some(value);
            } else {
                return Err(self.fail("unsupported partition column option"));
            }
            if self.is(",") || self.is(")") {
                break;
            }
        }
        options.partition_columns.insert(name, column);
        Ok(())
    }

    fn bounded_partition(&mut self, name: RelationName, parent: RelationName) -> Result<Statement> {
        let mut options = CreateOptions {
            parents: vec![parent],
            ..Default::default()
        };
        options.bound_position = self.tokens.get(self.cursor).map(|t| t.position);
        options.bound_value_position = self.tokens.get(self.cursor + 2).map(|t| t.position);
        match self.partition_bound(Some(&mut options))? {
            PartitionBound::Number(bounds, list) => {
                options.range_bound = Some(bounds);
                options.list_bound = list;
            }
            PartitionBound::Hash(bounds) => options.hash_bound = Some(bounds),
            PartitionBound::Text(values) => options.text_bound = Some(values),
            PartitionBound::Tuple(bounds) => options.tuple_bound = Some(bounds),
        }
        self.partition_tail(&mut options)?;
        options.on_commit = self.on_commit(&name)?;
        Ok(Statement::Create(name, vec![], vec![], Box::new(options)))
    }
    fn partition_bound(
        &mut self,
        mut options: Option<&mut CreateOptions>,
    ) -> Result<PartitionBound> {
        if self.eat("with") {
            self.expect("(")?;
            self.expect("modulus")?;
            let modulus = self.sequence_integer()?;
            self.expect(",")?;
            self.expect("remainder")?;
            let remainder = self.sequence_integer()?;
            self.expect(")")?;
            return Ok(PartitionBound::Hash((modulus, remainder)));
        }
        if self.eat("in") {
            self.expect("(")?;
            if self.is("true")
                || self.is("false")
                || matches!(
                    self.tokens.get(self.cursor).map(|t| &t.kind),
                    Some(TokenKind::String(_))
                ) && matches!(self.tokens.get(self.cursor+1).map(|t|&t.kind),Some(TokenKind::Symbol(s)) if matches!(s.as_str(),"<"|">"|"="|"<>"|"<="|">="))
            {
                let opt = options
                    .as_deref_mut()
                    .ok_or_else(|| SqlError::new("0A000", "Boolean ATTACH bounds unsupported"))?;
                opt.boolean_bound = true;
                let value = self.partition_boolean()?;
                self.expect(")")?;
                return Ok(PartitionBound::Text(vec![Some(value.to_string())]));
            }
            if self.is("null")
                || matches!(
                    self.tokens.get(self.cursor).map(|t| &t.kind),
                    Some(TokenKind::String(_))
                )
            {
                let mut values = Vec::new();
                loop {
                    if let Some(o) = options.as_deref_mut()
                        && let Some(token) = self.tokens.get(self.cursor)
                    {
                        o.bound_positions.push(token.position);
                    }
                    values.push(if self.eat("null") {
                        None
                    } else {
                        Some(self.string_literal()?)
                    });
                    if self.eat("::") {
                        let cast = self.relation_name()?;
                        let opt = options.as_deref_mut().ok_or_else(|| {
                            SqlError::new("0A000", "typed ATTACH bounds unsupported")
                        })?;
                        if !cast.schema.as_deref().is_none_or(|s| s == "public")
                            || opt.parents.first().is_none_or(|p| p.name != cast.name)
                        {
                            return Err(SqlError::new("0A000", "unsupported partition bound cast"));
                        }
                        opt.row_bound = true;
                    }
                    if !self.eat(",") {
                        break;
                    }
                }
                self.expect(")")?;
                Ok(PartitionBound::Text(values))
            } else {
                if self.is(")") {
                    return Err(self.syntax());
                }
                let lo = self.partition_integer()?;
                let mut last = lo;
                while self.eat(",") {
                    let next = self.partition_integer()?;
                    if last.checked_add(1) != Some(next) || next.abs_diff(lo) >= 128 {
                        return Err(SqlError::new(
                            "0A000",
                            "integer LIST bounds require at most 128 consecutive ascending values",
                        ));
                    }
                    last = next;
                }
                self.expect(")")?;
                let upper = last
                    .checked_add(1)
                    .ok_or_else(|| SqlError::new("22003", "list bound exceeds supported range"))?;
                Ok(PartitionBound::Number((lo, upper), true))
            }
        } else {
            self.expect("from")?;
            let lower = self.range_endpoint(options.as_deref_mut())?;
            self.expect("to")?;
            let upper = self.range_endpoint(options)?;
            if lower.len() == 1
                && upper.len() == 1
                && !matches!(lower[0], RangeDatum::Text(_))
                && !matches!(upper[0], RangeDatum::Text(_))
            {
                let start = match lower[0] {
                    RangeDatum::Min => i64::MIN,
                    RangeDatum::Integer(v) => v,
                    _ => {
                        return Err(SqlError::new(
                            "0A000",
                            "unsupported single range lower bound",
                        ));
                    }
                };
                let end = match upper[0] {
                    RangeDatum::Max => i64::MAX,
                    RangeDatum::Integer(v) => v,
                    _ => {
                        return Err(SqlError::new(
                            "0A000",
                            "unsupported single range upper bound",
                        ));
                    }
                };
                Ok(PartitionBound::Number((start, end), false))
            } else {
                Ok(PartitionBound::Tuple(TupleBound { lower, upper }))
            }
        }
    }

    fn partition_collation(&mut self) -> Result<super::collation::Locale> {
        let position = self.tokens[self.cursor - 1].position;
        let name = self.identifier()?;
        let locale = super::collation::Locale::builtin(&name).ok_or_else(|| {
            SqlError::new(
                "42704",
                format!(r#"collation "{name}" for encoding "UTF8" does not exist"#),
            )
            .at(position)
        })?;
        if locale != super::collation::Locale::C {
            return Err(SqlError::new("0A000", "unsupported range bound collation"));
        }
        Ok(locale)
    }

    fn range_endpoint(
        &mut self,
        mut options: Option<&mut CreateOptions>,
    ) -> Result<Vec<RangeDatum>> {
        self.expect("(")?;
        let mut values = Vec::new();
        loop {
            if let Some(o) = options.as_deref_mut()
                && let Some(t) = self.tokens.get(self.cursor)
            {
                o.bound_positions.push(t.position);
            }
            if values.len() >= 32 {
                return Err(SqlError::new("54000", "too many range values"));
            }
            if let Some(kind) = match values.last() {
                Some(RangeDatum::Min) if !self.is("minvalue") => Some("MINVALUE"),
                Some(RangeDatum::Max) if !self.is("maxvalue") => Some("MAXVALUE"),
                _ => None,
            } {
                return Err(SqlError::new(
                    "42804",
                    format!("every bound following {kind} must also be {kind}"),
                )
                .at(self
                    .tokens
                    .get(self.cursor)
                    .map_or(self.source.len() + 1, |t| t.position)));
            }
            values.push(if self.eat("minvalue") {
                RangeDatum::Min
            } else if self.eat("maxvalue") {
                RangeDatum::Max
            } else if self.is("name")
                || matches!(
                    self.tokens.get(self.cursor).map(|t| &t.kind),
                    Some(TokenKind::String(_))
                )
            {
                let named = self.eat("name");
                let mut text = self.string_literal()?;
                if named {
                    let Value::Text(value) =
                        super::types::cast(Value::Text(text), Type::Unknown, Type::Name)?
                    else {
                        unreachable!()
                    };
                    text = value;
                }
                if self.eat("collate") {
                    self.partition_collation()?;
                }
                RangeDatum::Text(text)
            } else if self.eat("null") {
                return Err(SqlError::new("42P17", "cannot specify NULL in range bound"));
            } else {
                RangeDatum::Integer(self.partition_integer()?)
            });
            if self.eat(")") {
                return Ok(values);
            }
            self.expect(",")?;
        }
    }
    fn set_method(&mut self, name: RelationName, view: bool) -> Result<Statement> {
        let mut methods = Vec::new();
        loop {
            self.expect("access")?;
            self.expect("method")?;
            methods.push(if self.eat("default") {
                None
            } else {
                Some(self.identifier()?)
            });
            if !self.eat(",") {
                break;
            }
            self.expect("set")?;
        }
        Ok(Statement::SetAccessMethod(name, methods, view))
    }
    fn table_method(&mut self) -> Result<Option<Box<str>>> {
        if self.eat("using") {
            Ok(Some(self.identifier()?.into_boxed_str()))
        } else {
            Ok(None)
        }
    }
    fn partition_tail(&mut self, options: &mut CreateOptions) -> Result<()> {
        if self.eat("partition") {
            self.expect("by")?;
            options.list_key = self.eat("list");
            if self.eat("hash") {
                if options.hash_bound.is_none() {
                    return Err(SqlError::new(
                        "0A000",
                        "hash subpartitions require a hash parent",
                    ));
                }
                options.hash_ops.push(None);
            } else if !options.list_key {
                self.expect("range")?;
            }
            self.expect("(")?;
            options
                .key_positions
                .push(self.tokens.get(self.cursor).map_or(1, |t| t.position));
            let wrapped = self.eat("(");
            options.range_keys.push(self.identifier()?);
            if wrapped {
                self.expect(")")?;
            }
            self.expect(")")?;
        }
        options.method = self.table_method()?;
        options.reloptions = self.partition_storage()?;
        Ok(())
    }
    fn index_fillfactor(&mut self) -> Result<u8> {
        self.expect("(")?;
        self.expect("fillfactor")?;
        self.expect("=")?;
        let n = self.sequence_integer()?;
        self.expect(")")?;
        if !(10..=100).contains(&n) {
            return Err(SqlError::new(
                "22023",
                format!("value {n} out of bounds for option \"fillfactor\""),
            )
            .detail("Valid values are between \"10\" and \"100\"."));
        }
        Ok(n as u8)
    }

    fn config_mapping(&mut self) -> Result<administration::Mapping> {
        use administration::Mapping;
        let add = self.eat("add");
        let drop = !add && self.eat("drop");
        if !add && !drop {
            self.expect("alter")?;
        }
        self.expect("mapping")?;
        if !add && !drop && self.eat("replace") {
            let from = self.relation_name()?;
            self.expect("with")?;
            return Ok(Mapping::Replace(from, self.relation_name()?));
        }
        let missing = drop && self.eat("if");
        if missing {
            self.expect("exists")?;
        }
        self.expect("for")?;
        let mut tokens = vec![self.identifier()?];
        while self.eat(",") {
            tokens.push(self.identifier()?);
        }
        if drop {
            return Ok(Mapping::Drop { tokens, missing });
        }
        self.expect("with")?;
        let mut names = vec![self.relation_name()?];
        while self.eat(",") {
            names.push(self.relation_name()?);
        }
        Ok(Mapping::Set { tokens, names, add })
    }
    fn dictionary_options(&mut self) -> Result<Vec<(String, String)>> {
        self.expect("(")?;
        let mut options = Vec::new();
        loop {
            let key = self.identifier()?;
            self.expect("=")?;
            let value = if matches!(
                self.tokens.get(self.cursor).map(|t| &t.kind),
                Some(TokenKind::Number(_))
            ) {
                self.sequence_integer()?.to_string()
            } else if self.at_identifier() {
                self.identifier()?
            } else {
                self.string_literal()?
            };
            options.push((key, value));
            if !self.eat(",") {
                break;
            }
        }
        self.expect(")")?;
        Ok(options)
    }
    fn object_id(&mut self) -> Result<u32> {
        self.sequence_integer()?
            .try_into()
            .map_err(|_| SqlError::new("22003", "OID out of range"))
    }
    fn sequence_integer(&mut self) -> Result<i64> {
        let negative = self.eat("-");
        if !negative {
            self.eat("+");
        }
        let Some(Token {
            kind: TokenKind::Number(value),
            ..
        }) = self.tokens.get(self.cursor)
        else {
            return Err(self.fail("expected integer sequence option"));
        };
        let value = if negative {
            format!("-{value}")
        } else {
            value.clone()
        };
        self.cursor += 1;
        super::integer::input(&value, Type::Int8)
    }

    fn sequence_options(&mut self) -> Result<super::sequence::Options> {
        let mut options = super::sequence::Options::default();
        let mut seen = std::collections::BTreeSet::new();
        while self.cursor < self.tokens.len() && !self.is(";") && !self.is(")") {
            let position = self.tokens[self.cursor].position;
            if self.is("using") {
                return Err(self.syntax());
            }
            let no = self.eat("no");
            let Some(Token {
                kind: TokenKind::Word(option),
                ..
            }) = self.tokens.get(self.cursor)
            else {
                return Err(self.fail("expected sequence option"));
            };
            let option = option.clone();
            self.cursor += 1;
            if ![
                "as",
                "increment",
                "minvalue",
                "maxvalue",
                "start",
                "cache",
                "cycle",
            ]
            .contains(&option.as_str())
                || (no && !["minvalue", "maxvalue", "cycle"].contains(&option.as_str()))
            {
                return Err(SqlError::new("0A000", "sequence option is not supported").at(position));
            }
            if !seen.insert(option.clone()) {
                return Err(SqlError::new("42601", "conflicting or redundant options").at(position));
            }
            match option.as_str() {
                "as" => options.ty = Some(self.datatype()?),
                "increment" => {
                    self.eat("by");
                    options.increment = Some(self.sequence_integer()?);
                }
                "start" => {
                    self.eat("with");
                    options.start = Some(self.sequence_integer()?);
                }
                "minvalue" => {
                    options.min = Some(if no {
                        None
                    } else {
                        Some(self.sequence_integer()?)
                    })
                }
                "maxvalue" => {
                    options.max = Some(if no {
                        None
                    } else {
                        Some(self.sequence_integer()?)
                    })
                }
                "cache" => options.cache = Some(self.sequence_integer()?),
                "cycle" => options.cycle = Some(!no),
                _ => unreachable!(),
            }
        }
        Ok(options)
    }

    fn range_definition(&mut self) -> Result<RangeSpec> {
        use super::ranges::Definition;
        self.expect("(")?;
        let mut subtype = None;
        let mut companion = None;
        let mut diff = None;
        let mut collation = None;
        let mut opclass = None;
        loop {
            let key = self.identifier()?;
            self.expect("=")?;
            let duplicate = match key.as_str() {
                "subtype" => subtype.replace(self.datatype()?).is_some(),
                "subtype_diff" => diff.replace(self.relation_name()?).is_some(),
                "collation" => collation.replace(self.relation_name()?).is_some(),
                "subtype_opclass" => opclass.replace(self.relation_name()?).is_some(),
                "multirange_type_name" => {
                    let quoted = matches!(
                        self.tokens.get(self.cursor).map(|token| &token.kind),
                        Some(TokenKind::Quoted(_))
                    );
                    let name = self.relation_name()?;
                    // SQL type keywords resolve to a catalog name even in a
                    // type option. Ordinary identifiers such as int4 and date
                    // can instead name a newly created public type.
                    let keyword = name.schema.is_none()
                        && !quoted
                        && matches!(
                            name.name.as_str(),
                            "int"
                                | "integer"
                                | "smallint"
                                | "bigint"
                                | "real"
                                | "decimal"
                                | "numeric"
                                | "boolean"
                                | "varchar"
                                | "bit"
                                | "timestamp"
                                | "time"
                                | "interval"
                        );
                    if keyword || name.schema.as_deref() == Some("pg_catalog") {
                        if let Ok(builtin) = Type::named(&name.name) {
                            return Err(SqlError::new(
                                "42710",
                                format!(r#"type "{}" already exists"#, builtin.name()),
                            ));
                        }
                    }
                    if matches!(
                        name.schema.as_deref(),
                        Some("pg_catalog" | "information_schema" | "pg_temp")
                    ) {
                        return Err(SqlError::new("0A000", "unsupported multirange schema"));
                    }
                    companion.replace(name).is_some()
                }
                "canonical" => {
                    return Err(SqlError::new("0A000", "unsupported range attribute"));
                }
                _ => {
                    return Err(SqlError::new(
                        "42601",
                        format!("type attribute \"{key}\" not recognized"),
                    ));
                }
            };
            if duplicate {
                return Err(SqlError::new("42601", "conflicting or redundant options"));
            }
            if self.eat(")") {
                break;
            }
            self.expect(",")?;
        }
        if let Some(class) = &opclass {
            if !class.catalog_visible() || class.name != "text_pattern_ops" {
                return Err(SqlError::new("0A000", "unsupported range operator class"));
            }
            if let Some(ty) = subtype.filter(|t| *t != Type::Text) {
                return Err(SqlError::new(
                    "42804",
                    format!(
                        "operator class \"{class}\" does not accept data type {}",
                        ty.display_name()
                    ),
                ));
            }
        }
        let definition = match subtype {
            None => Err(SqlError::new(
                "42601",
                "type attribute \"subtype\" is required",
            )),
            Some(Type::Domain(super::domains::Domain::UserInt4(id))) if collation.is_none() => {
                if self
                    .enums
                    .and_then(|r| r.definitions.get(&id))
                    .is_some_and(|d| d.domain_not_null || !d.container_checks.is_empty())
                {
                    return Err(SqlError::new(
                        "0A000",
                        "constrained domain range subtypes are unsupported",
                    ));
                }
                Ok(Definition::Int4Domain(id))
            }
            Some(Type::Int4) if collation.is_none() => Ok(Definition::Int4),
            Some(Type::Composite(id)) if collation.is_none() => {
                let fields = self
                    .enums
                    .and_then(|r| r.base.composites.get(&id))
                    .ok_or_else(|| SqlError::new("42704", "unknown composite subtype"))?;
                if !(1..=128).contains(&fields.len())
                    || fields.iter().any(|(_, ty)| *ty != Type::Int4)
                {
                    return Err(SqlError::new(
                        "0A000",
                        "composite range bounds require integer attributes",
                    ));
                }
                Ok(Definition::Int4Composite(id, fields.len() as u8))
            }
            Some(Type::Array(super::array::Element::Int4)) if collation.is_none() => {
                Ok(Definition::Int4Array)
            }
            Some(Type::Varbit(_)) if collation.is_none() => Ok(Definition::Varbit),
            Some(
                Type::Int4
                | Type::Float8
                | Type::Array(super::array::Element::Int4)
                | Type::Varbit(_),
            ) if collation.is_some() => Err(SqlError::new(
                "42809",
                "range collation specified but subtype does not support collation",
            )),
            Some(Type::Float8) => Ok(Definition::Float8),
            Some(Type::Text) if opclass.is_some() && collation.is_none() => {
                Ok(Definition::TextPattern)
            }
            Some(Type::Text)
                if collation
                    .as_ref()
                    .is_some_and(|name| name.catalog_visible() && name.name == "C") =>
            {
                Ok(if opclass.is_some() {
                    Definition::TextPatternC
                } else {
                    Definition::TextC
                })
            }
            _ => Err(SqlError::new(
                "0A000",
                "unsupported range subtype or collation",
            )),
        }?;
        if companion.is_some() && !definition.has_companion() {
            return Err(SqlError::new("0A000", "unsupported multirange subtype"));
        }
        Ok(RangeSpec {
            companion,
            definition,
            difference: diff,
        })
    }
    fn hash_class(&mut self) -> Result<Statement> {
        self.expect("class")?;
        let name = self.relation_name()?;
        let default = self.eat("default");
        self.expect("for")?;
        self.expect("type")?;
        let input = self.datatype()?;
        self.expect("using")?;
        if default && input == super::geometry::spatial::BOX {
            return self.gist_box_class(name);
        }
        if !self.eat("hash")
            || !matches!(
                (default, input),
                (false, Type::Int4 | Type::Text) | (true, Type::Base(_))
            )
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported hash operator class input or default",
            ));
        }
        self.expect("as")?;
        let mut equality = None;
        let mut function = None;
        loop {
            let operator = self.eat("operator");
            if !operator {
                self.expect("function")?;
            }
            let Some(TokenKind::Number(n)) = self.tokens.get(self.cursor).map(|t| &t.kind) else {
                return Err(self.fail("expected operator class member number"));
            };
            let number = n
                .parse::<u32>()
                .map_err(|_| self.fail("invalid member number"))?;
            self.cursor += 1;
            if operator {
                if number != 1 || equality.is_some() {
                    return Err(SqlError::new(
                        "42P17",
                        "invalid or duplicate hash operator number",
                    ));
                }
                let symbol = self.operator_name()?;
                if !default && symbol != "=" {
                    return Err(SqlError::new("0A000", "only hash equality is supported"));
                }
                if self.eat("(") {
                    let left = self.datatype()?;
                    self.expect(",")?;
                    let right = self.datatype()?;
                    self.expect(")")?;
                    if (left, right) != (input, input) {
                        return Err(SqlError::new(
                            "0A000",
                            "hash operator types must match class input",
                        ));
                    }
                }
                equality = Some(symbol);
            } else if default {
                if number != 1 || function.is_some() {
                    return Err(SqlError::new(
                        "42P17",
                        "expected one hash support function 1",
                    ));
                }
                function = Some(self.relation_name()?);
                self.expect("(")?;
                if self.datatype()? != input || !self.eat(")") {
                    return Err(SqlError::new(
                        "42P17",
                        "hash function 1 must accept the class input",
                    ));
                }
            } else {
                if matches!(number, 1 | 3) {
                    return Err(SqlError::new(
                        "0A000",
                        "only extended hash support is implemented",
                    ));
                }
                if number != 2 || function.is_some() {
                    return Err(SqlError::new(
                        "42P17",
                        "invalid or duplicate hash support number",
                    ));
                }
                function = Some(self.relation_name()?);
                self.expect("(")?;
                let left = self.datatype()?;
                if !self.eat(",") {
                    return Err(SqlError::new(
                        "42P17",
                        "hash function 2 must have two arguments",
                    ));
                }
                let seed = self.datatype()?;
                self.expect(")")?;
                if (left, seed) != (input, Type::Int8) {
                    return Err(SqlError::new(
                        "0A000",
                        "expected class input and bigint seed",
                    ));
                }
            }
            if !self.eat(",") {
                break;
            }
        }
        match (equality, function) {
            (Some(symbol), Some(function)) => Ok(Statement::CreateHashClass(
                name,
                input,
                function,
                default.then_some(symbol),
            )),
            _ => Err(SqlError::new(
                "0A000",
                "expected equality and hash support function",
            )),
        }
    }

    fn relation_name(&mut self) -> Result<RelationName> {
        let first = self.identifier()?;
        let name = if self.eat(".") {
            RelationName::new(Some(first), self.identifier()?)
        } else {
            RelationName::new(None, first)
        };
        if self.is(".") {
            return Err(SqlError::new(
                "0A000",
                "database-qualified relation names are not supported",
            ));
        }
        Ok(name)
    }

    fn setting_value(&mut self, quote_identifiers: bool) -> Result<String> {
        let sign = if self.eat("-") {
            Some('-')
        } else if self.eat("+") {
            Some('+')
        } else {
            None
        };
        if let Some(sign) = sign {
            let Some(Token {
                kind: TokenKind::Number(value),
                ..
            }) = self.tokens.get(self.cursor)
            else {
                return Err(self.fail("expected a numeric configuration value"));
            };
            let value = format!("{sign}{value}");
            self.cursor += 1;
            return Ok(value);
        }
        let value = match self.tokens.get(self.cursor).map(|token| &token.kind) {
            Some(TokenKind::String(value)) if quote_identifiers && value.is_empty() => {
                "\"\"".into()
            }
            Some(TokenKind::Word(value) | TokenKind::String(value) | TokenKind::Number(value)) => {
                value.clone()
            }
            Some(TokenKind::Quoted(value)) if quote_identifiers => {
                format!("\"{}\"", value.replace('"', "\"\""))
            }
            Some(TokenKind::Quoted(value)) => value.clone(),
            _ => return Err(self.fail("expected a configuration value")),
        };
        self.cursor += 1;
        Ok(value)
    }
}

#[cfg(test)]
pub fn parse_type_name(name: &str) -> Result<Type> {
    parse_type_name_inner(name, None, super::SearchPath::Public)
}

#[cfg(test)]
pub fn parse_type_name_with_enums(name: &str, enums: &super::enums::Registry) -> Result<Type> {
    parse_type_name_inner(name, Some(enums), super::SearchPath::Public)
}

pub fn parse_type_name_with_path(
    name: &str,
    enums: &super::enums::Registry,
    search_path: super::SearchPath,
) -> Result<Type> {
    parse_type_name_inner(name, Some(enums), search_path)
}

fn parse_type_name_inner(
    name: &str,
    enums: Option<&super::enums::Registry>,
    search_path: super::SearchPath,
) -> Result<Type> {
    let mut parser = Parser {
        enums,
        search_path,
        source: name.chars().collect(),
        tokens: tokenize(name)?,
        cursor: 0,
        depth: 0,
        subquery_count: 0,
        subquery_depth: 0,
        allow_row_cast: false,
        warnings: Vec::new(),
        memberships: None,
    };
    let ty = parser.datatype()?;
    if parser.cursor != parser.tokens.len() {
        return Err(SqlError::new("42601", "invalid type name"));
    }
    Ok(ty)
}

pub fn parse_relation_name(name: &str) -> Result<RelationName> {
    // Relation-name input follows SplitIdentifierString, not the SQL lexer:
    // comment markers are identifier text here, never executable SQL trivia.
    let invalid = || SqlError::new("42602", "invalid name syntax");
    let numeric = name.trim().trim_start_matches(['+', '-']);
    if name == "-" || (!numeric.is_empty() && numeric.bytes().all(|b| b.is_ascii_digit())) {
        return Err(SqlError::new(
            "0A000",
            "numeric regclass identifiers are not supported",
        ));
    }
    let space = |c: char| matches!(c, ' ' | '\t'..='\r');
    let mut input = name.chars().peekable();
    let mut parts = Vec::new();
    loop {
        while input.peek().is_some_and(|c| space(*c)) {
            input.next();
        }
        if input.peek().is_none() {
            return Err(invalid());
        }
        let mut part = String::new();
        if input.peek() == Some(&'"') {
            input.next();
            loop {
                match input.next() {
                    Some('"') if input.peek() == Some(&'"') => {
                        input.next();
                        part.push('"');
                    }
                    Some('"') => break,
                    Some(c) => part.push(c),
                    None => return Err(invalid()),
                }
            }
        } else {
            while input.peek().is_some_and(|c| *c != '.' && !space(*c)) {
                part.push(input.next().unwrap().to_ascii_lowercase());
            }
            if part.is_empty() {
                return Err(invalid());
            }
        }
        if part.contains('\0') {
            return Err(invalid());
        }
        if part.len() > 63 {
            return Err(SqlError::new(
                "0A000",
                "sequence name components longer than 63 bytes are not supported",
            ));
        }
        parts.push(part);
        while input.peek().is_some_and(|c| space(*c)) {
            input.next();
        }
        match input.next() {
            None => break,
            Some('.') if parts.len() < 2 => {}
            Some('.') => {
                return Err(SqlError::new(
                    "0A000",
                    "database-qualified sequence names are not supported",
                ));
            }
            _ => return Err(invalid()),
        }
    }
    let relation = parts.pop().ok_or_else(invalid)?;
    Ok(RelationName::new(parts.pop(), relation))
}

pub fn parse(sql: &str) -> Result<Statement> {
    parse_with_path(sql, None, super::SearchPath::Public)
}

#[cfg(test)]
pub fn parse_with_enums(sql: &str, enums: &super::enums::Registry) -> Result<Statement> {
    parse_with_path(sql, Some(enums), super::SearchPath::Public)
}

fn statement_parser<'a>(
    sql: &str,
    enums: Option<&'a super::enums::Registry>,
    search_path: super::SearchPath,
) -> Result<Parser<'a>> {
    statement_parser_mode(sql, enums, search_path, false)
}

fn statement_parser_mode<'a>(
    sql: &str,
    enums: Option<&'a super::enums::Registry>,
    search_path: super::SearchPath,
    legacy: bool,
) -> Result<Parser<'a>> {
    Ok(Parser {
        enums,
        search_path,
        source: sql.chars().collect(),
        tokens: tokenize_mode(sql, legacy, None)?,
        cursor: 0,
        depth: 0,
        subquery_count: 0,
        subquery_depth: 0,
        allow_row_cast: false,
        warnings: Vec::new(),
        memberships: None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyHeader {
    None,
    Skip,
    Match,
}

#[derive(Clone, Debug)]
pub struct CopyOptions {
    pub binary: bool,
    pub csv: bool,
    pub encoding: Option<String>,
    pub header: CopyHeader,
    pub dialect: CsvOptions,
    pub freeze: bool,
    pub marker: Option<String>,
    pub ignore: bool,
    pub filter: Option<Expr>,
}

pub(super) enum ForceQuote {
    All,
    Names(Vec<String>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CsvOptions {
    pub quote: u8,
    pub escape: u8,
}

impl Default for CsvOptions {
    fn default() -> Self {
        Self {
            quote: b'"',
            escape: b'"',
        }
    }
}

impl CsvOptions {
    fn parse(csv: bool, quote: Option<String>, escape: Option<String>) -> Result<Self> {
        let byte = |name: &str, value: Option<String>, default: u8| -> Result<u8> {
            let Some(value) = value else {
                return Ok(default);
            };
            if !csv {
                return Err(SqlError::new(
                    "0A000",
                    format!("COPY {} requires CSV mode", name.to_ascii_uppercase()),
                ));
            }
            match value.as_bytes() {
                [c] => Ok(*c),
                _ => Err(SqlError::new(
                    "0A000",
                    format!("COPY {name} must be a single one-byte character"),
                )),
            }
        };
        let quote = byte("quote", quote, b'"')?;
        if quote == b',' {
            return Err(SqlError::new(
                "22023",
                "COPY delimiter and quote must be different",
            ));
        }
        Ok(Self {
            quote,
            escape: byte("escape", escape, quote)?,
        })
    }
}

#[derive(Default)]
pub(super) struct ExportOptions {
    pub csv: CsvOptions,
    pub header: Option<bool>,
    pub quote: Option<ForceQuote>,
}

pub(super) struct Export {
    pub binary: bool,
    pub statement: Statement,
    pub table: Option<RelationName>,
    pub columns: Option<Vec<String>>,
    pub path: Option<String>,
    pub encoding: Option<String>,
    pub options: ExportOptions,
    pub csv: bool,
}

pub(super) fn copy_export(
    sql: &str,
    enums: Option<&super::enums::Registry>,
    search_path: super::SearchPath,
    legacy: bool,
) -> Option<Result<Export>> {
    let prefix = sql.trim_start();
    if !prefix.starts_with("--")
        && !prefix.starts_with("/*")
        && !prefix
            .get(..4)
            .is_some_and(|head| head.eq_ignore_ascii_case("copy"))
    {
        return None;
    }
    let mut parser = statement_parser_mode(sql, enums, search_path, legacy).ok()?;
    if !parser.eat("copy") {
        return None;
    }
    if parser.eat("(") {
        return Some(export_query(parser, None, false));
    }
    let binary = parser.copy_binary_prefix();
    let table = parser.relation_name().ok()?;
    let columns = if parser.eat("(") {
        let columns = parser.copy_columns().ok()?;
        parser.expect(")").ok()?;
        Some(columns)
    } else {
        None
    };
    if !parser.is("to") {
        return None;
    }
    Some(export_query(parser, Some((table, columns)), binary))
}

fn export_query(
    mut parser: Parser<'_>,
    source: Option<(RelationName, Option<Vec<String>>)>,
    binary: bool,
) -> Result<Export> {
    let (statement, table, columns) = if let Some((name, columns)) = source {
        // Direct COPY of an inheritance parent excludes descendant tables.
        let select = Parser::all_columns(Source::Only(name.clone(), None));
        (Statement::Select(select), Some(name), columns)
    } else if parser.is("insert") || parser.is("update") || parser.is("delete") {
        let statement = parser.statement()?;
        parser.expect(")")?;
        (statement, None, None)
    } else {
        parser.expect("select")?;
        let mut target = None;
        let query = parser.project(Some(&mut target))?;
        let select = parser.select_tail(query)?;
        if target.is_some() {
            return Err(SqlError::new(
                "0A000",
                "COPY (SELECT INTO) is not supported",
            ));
        }
        if parser.eat("for") {
            parser.expect("update")?;
            // The export owns the catalog lock through CopyDone. Limit
            // locking reads to direct projections from one table.
            if !matches!(&select.sources[..], [Source::Table(..) | Source::Only(..)])
                || select.distinct
                || !select.unions.is_empty()
                || !select.group_by.is_empty()
                || select.having.is_some()
                || !select.items.iter().all(|item| {
                    matches!(
                        item,
                        Item::Star(_)
                            | Item::Expr(
                                Expr {
                                    kind: ExprKind::Column(..),
                                    ..
                                },
                                _
                            )
                    )
                })
            {
                return Err(SqlError::new(
                    "0A000",
                    "unsupported FOR UPDATE query in COPY",
                ));
            }
        }
        parser.expect(")")?;
        if parser.is("from") || parser.is("(") {
            let token = &parser.tokens[parser.cursor];
            let len = if parser.is("(") { 1 } else { 4 };
            let word = parser.source[token.position - 1..token.position - 1 + len]
                .iter()
                .collect::<String>();
            return Err(parser.fail(&format!("syntax error at or near \"{word}\"")));
        }
        (Statement::Select(select), None, None)
    };
    parser.expect("to")?;
    let path = if parser.eat("stdout") {
        None
    } else if let Some(TokenKind::String(path)) = parser.tokens.get(parser.cursor).map(|t| &t.kind)
    {
        parser.cursor += 1;
        Some(path.clone())
    } else {
        return Err(SqlError::new(
            "0A000",
            "COPY export requires STDOUT or a file path",
        ));
    };
    let binary = binary || parser.copy_binary_format();
    if binary
        && (path.is_none()
            || table.is_none()
            || !(parser.is(";") || parser.cursor == parser.tokens.len()))
    {
        return Err(SqlError::new(
            "0A000",
            "binary COPY requires a table and a file without extra options",
        ));
    }
    let mut options = ExportOptions::default();
    let CopyOptions {
        csv,
        encoding,
        dialect,
        ..
    } = parser.copy_options(Some(&mut options))?;
    options.csv = dialect;
    if !csv && options.quote.is_some() {
        return Err(SqlError::new("0A000", "COPY FORCE_QUOTE requires CSV mode"));
    }
    parser.eat(";");
    if parser.cursor != parser.tokens.len() {
        return Err(parser.fail("unexpected trailing COPY clause"));
    }
    Ok(Export {
        binary,
        statement,
        table,
        columns,
        path,
        encoding,
        options,
        csv,
    })
}

// Token positions count characters, while Rust string slices use bytes.
pub(super) fn simple_statements<'s>(
    sql: &'s str,
    path: super::SearchPath,
    legacy: bool,
    warnings: Option<&mut Vec<SqlError>>,
) -> Result<Vec<(usize, &'s str)>> {
    if !sql.contains(';') && warnings.is_none() {
        return Ok(vec![(0, sql)]);
    }
    let mut statements = Vec::new();
    let mut rest = sql;
    let mut offset = 0;
    let mut nonempty = false;
    let mut nesting = 0usize;
    let mut begin = false;
    let mut atomic = false;
    for token in tokenize_mode(sql, legacy, warnings)? {
        if nesting == 0 {
            if let TokenKind::Word(word) = &token.kind {
                if begin && word == "atomic" {
                    atomic = true;
                }
                if atomic && word == "end" {
                    atomic = false;
                }
                begin = word == "begin";
            } else {
                begin = false;
            }
        }
        if let TokenKind::Symbol(symbol) = &token.kind {
            match symbol.as_str() {
                "(" => nesting += 1,
                ")" => nesting = nesting.saturating_sub(1),
                _ => (),
            }
        }
        if atomic
            || nesting != 0
            || !matches!(token.kind, TokenKind::Symbol(ref value) if value == ";")
        {
            nonempty = true;
            continue;
        }
        let bytes = rest
            .char_indices()
            .nth(token.position - offset - 1)
            .unwrap()
            .0
            + 1;
        let (statement, tail) = rest.split_at(bytes);
        if nonempty {
            statements.push((offset, statement));
        }
        nonempty = false;
        offset = token.position;
        rest = tail;
    }
    if nonempty {
        statements.push((offset, rest));
    }
    if statements.len() > 1 {
        // Syntax errors abort the whole message before any command executes.
        // Reparse for execution because DDL and SET can affect name resolution.
        for &(offset, text) in &statements {
            let result = match copy_export(text, None, path, legacy) {
                Some(export) => export.map(drop),
                None => parse_mode(text, None, path, legacy).map(drop),
            };
            if let Err(error) = result {
                if error.code == "42601" {
                    return Err(error.offset(offset));
                }
            }
        }
    }
    Ok(statements)
}

pub fn parse_with_path(
    sql: &str,
    enums: Option<&super::enums::Registry>,
    search_path: super::SearchPath,
) -> Result<Statement> {
    parse_mode(sql, enums, search_path, false)
}

pub(super) fn parse_mode(
    sql: &str,
    enums: Option<&super::enums::Registry>,
    search_path: super::SearchPath,
    legacy: bool,
) -> Result<Statement> {
    parse_with_warnings(sql, enums, search_path, legacy).map(|(stmt, _)| stmt)
}

pub(super) fn parse_with_warnings(
    sql: &str,
    enums: Option<&super::enums::Registry>,
    search_path: super::SearchPath,
    legacy: bool,
) -> Result<(Statement, Vec<SqlError>)> {
    let mut parser = statement_parser_mode(sql, enums, search_path, legacy)?;
    let result = parser.statement()?;
    parser.eat(";");
    if parser.cursor != parser.tokens.len() {
        let token = &parser.tokens[parser.cursor];
        if matches!(token.kind, TokenKind::String(_) | TokenKind::Quoted(_)) {
            return Err(parser.syntax());
        }
        if matches!(token.kind, TokenKind::Decimal(_)) {
            let literal = parser.source[token.position - 1..]
                .iter()
                .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '_'))
                .collect::<String>();
            return Err(
                SqlError::new("42601", format!("syntax error at or near \"{literal}\""))
                    .at(token.position),
            );
        }
        return Err(SqlError::new(
            "0A000",
            "trailing clauses or multiple statements are not supported",
        )
        .at(parser.tokens[parser.cursor].position));
    }
    Ok((result, parser.warnings))
}

pub(super) fn stored_expression(sql: &str) -> Result<Expr> {
    stored_expression_with_types(sql, None)
}

pub(super) fn stored_expression_with_types(
    sql: &str,
    enums: Option<&super::enums::Registry>,
) -> Result<Expr> {
    let mut parser = Parser {
        enums,
        search_path: super::SearchPath::Public,
        source: sql.chars().collect(),
        tokens: tokenize(sql)?,
        cursor: 0,
        depth: 0,
        subquery_count: 0,
        subquery_depth: 0,
        allow_row_cast: false,
        warnings: Vec::new(),
        memberships: None,
    };
    parser.allow_row_cast = enums.is_some();
    let expr = parser.expr(0)?;
    if parser.cursor != parser.tokens.len() {
        return Err(SqlError::new(
            "0A000",
            "unsupported stored expression syntax",
        ));
    }
    Ok(expr)
}

pub(super) fn validate_enum_references(
    statement: &Statement,
    enums: &super::enums::Registry,
) -> Result<()> {
    match statement {
        Statement::UnresolvedDrop(_) => Ok(()),
        Statement::ExplainInsert(inner, _) | Statement::ConditionalDrop(inner, _) => {
            validate_enum_references(inner, enums)
        }
        Statement::InsertCte(write, _, outer) => {
            validate_enum_references(write, enums)?;
            validate_enum_references(outer, enums)
        }
        Statement::LockRows(select)
        | Statement::CreateAs(_, _, select, ..)
        | Statement::InsertSelect(_, _, select, _, _) => {
            validate_select_enum_references(select, enums)
        }
        Statement::Select(select)
        | Statement::Explain(select, ..)
        | Statement::CreateView(_, select, ..) => validate_select_enum_references(select, enums),
        Statement::Create(_, columns, ..) => {
            for (_, ty, _, default) in columns {
                validate_enum_type(*ty, enums)?;
                if let Some(default) = default {
                    validate_enum_expression(default, enums)?;
                }
            }
            Ok(())
        }
        Statement::Mutation(_, assignments, filter, scope, queries) => {
            if let Some(source) = &scope.from {
                validate_enum_source(source, enums)?;
            }
            for query in queries {
                validate_select_enum_references(query, enums)?;
            }
            for (_, expr) in assignments.iter().flatten() {
                validate_enum_expression(expr, enums)?;
            }
            if let Some(expr) = filter {
                validate_enum_expression(expr, enums)?;
            }
            Ok(())
        }
        Statement::Insert(_, _, rows, _, _, queries) => {
            for query in queries {
                validate_select_enum_references(query, enums)?;
            }
            for expression in rows.iter().flatten() {
                validate_enum_expression(expression, enums)?;
            }
            Ok(())
        }
        Statement::DatabaseAcl(exprs) | Statement::CatalogOptions(exprs) => {
            validate_enum_expression(&exprs.0, enums)?;
            validate_enum_expression(&exprs.1, enums)
        }
        Statement::AlterDefault(_, _, Some(expression)) => {
            validate_enum_expression(expression, enums)
        }
        Statement::Setting(_)
        | Statement::Cursor(_)
        | Statement::Prepared(_)
        | Statement::Load(_)
        | Statement::Notify(_)
        | Statement::Savepoint(_)
        | Statement::Release(_)
        | Statement::RollbackTo(_)
        | Statement::Begin(..)
        | Statement::PrepareTransaction
        | Statement::Commit
        | Statement::Rollback
        | Statement::Empty
        | Statement::NullConstraint(..)
        | Statement::SetPersistence(..)
        | Statement::ClusterMark(..)
        | Statement::ReplicaIdentity(..)
        | Statement::AlterNotNull(..)
        | Statement::AlterDefault(_, _, None)
        | Statement::AddCheck(..)
        | Statement::AddKey(..)
        | Statement::AddPrimaryKey(..)
        | Statement::AddForeignKey(..)
        | Statement::CreateIndex(..)
        | Statement::DropIndex(..)
        | Statement::ColumnStorage(..)
        | Statement::SetAccessMethod(..)
        | Statement::StorageOptions(..)
        | Statement::ChangeColumn(..)
        | Statement::DropConstraint(..)
        | Statement::AlterSequenceOwner(_, _)
        | Statement::Administration(..)
        | Statement::CreateSchema(_)
        | Statement::Statistics(..)
        | Statement::CreateHashClass(..)
        | Statement::CreateFunction(..)
        | Statement::AggregateDdl(..)
        | Statement::DropRoutine(..)
        | Statement::Call(..)
        | Statement::CreateTrigger(..)
        | Statement::Collation(..)
        | Statement::WriteRule(..)
        | Statement::DropTrigger(..)
        | Statement::Materialized(..)
        | Statement::DropView(..)
        | Statement::CommentIndex(..)
        | Statement::CommentStatistics(..)
        | Statement::CommentConstraint(..)
        | Statement::CommentView(..)
        | Statement::CreateExtension(..)
        | Statement::CommentExtension(..)
        | Statement::CommentRelation(..)
        | Statement::CreateSequence(_, _)
        | Statement::CreateRange(..)
        | Statement::ChangeEnum(..)
        | Statement::AddEnumValue(_)
        | Statement::CastDdl(_)
        | Statement::CreateEnum(_, _)
        | Statement::Checkpoint
        | Statement::Truncate(..)
        | Statement::Drop(..)
        | Statement::DropSequence(_)
        | Statement::CreateTablespace(..)
        | Statement::DropTablespace(_)
        | Statement::GrantSelect(..)
        | Statement::LoginEvent(..)
        | Statement::SchemaGrant(..)
        | Statement::DetachPartition(..)
        | Statement::AttachPartition(..)
        | Statement::AttachIndex(..)
        | Statement::IndexColumn(..)
        | Statement::GinOptions(..)
        | Statement::HashMaintenance(..)
        | Statement::Rewrite(..)
        | Statement::ReindexScope(..)
        | Statement::ReindexTable(..)
        | Statement::ReindexIndex(_)
        | Statement::LockTable(..)
        | Statement::Vacuum(..)
        | Statement::Analyze(_)
        | Statement::Do(_)
        | Statement::CopyFrom(..) => Ok(()),
    }
}

pub(super) fn validate_select_enum_references(
    select: &Select,
    enums: &super::enums::Registry,
) -> Result<()> {
    for query in &select.memberships {
        validate_select_enum_references(query, enums)?;
    }
    for (_, arm) in &select.unions {
        validate_select_enum_references(arm, enums)?;
    }
    for item in &select.items {
        if let Item::Subscripts(query, ..) = item {
            validate_select_enum_references(query, enums)?;
        } else if let Item::Expr(expression, _) = item {
            validate_enum_expression(expression, enums)?;
        }
    }
    for source in &select.sources {
        validate_enum_source(source, enums)?;
    }
    for expression in select
        .filter
        .iter()
        .chain(select.group_by.iter())
        .chain(select.having.iter())
        .chain(select.limit.iter())
        .chain(select.offset.iter())
    {
        validate_enum_expression(expression, enums)?;
    }
    for (expression, _) in &select.order {
        validate_enum_expression(expression, enums)?;
    }
    Ok(())
}

fn validate_enum_type(ty: Type, enums: &super::enums::Registry) -> Result<()> {
    if !enums.valid_domain(ty) {
        return Err(SqlError::new("42704", "domain type no longer exists"));
    }
    if matches!(ty, Type::Vector(identity) if !identity.registered(enums)) {
        return Err(SqlError::new(
            "42704",
            "vector type identity no longer exists",
        ));
    }
    if matches!(ty, Type::Halfvec(identity) if !identity.registered(enums)) {
        return Err(SqlError::new(
            "42704",
            "halfvec type identity no longer exists",
        ));
    }
    if let Type::Hstore(oid) = ty {
        if enums.hstore_oid() != Some(oid) {
            return Err(SqlError::new(
                "42704",
                format!("hstore type with OID {oid} does not exist"),
            ));
        }
    }
    if matches!(ty, Type::Range(kind) if !kind.registered(enums)) {
        return Err(SqlError::new("42704", "range type does not exist"));
    }
    if let Type::Array(element @ super::array::Element::Enum(oid, _)) = ty {
        if enums.array_element(oid) != Some(element) {
            return Err(SqlError::new("42704", "enum array type does not exist"));
        }
    }
    if let Type::Enum(oid) = ty {
        if enums.definition(oid).is_none() {
            return Err(SqlError::new(
                "42704",
                format!("type with OID {oid} does not exist"),
            ));
        }
    }
    Ok(())
}

fn validate_enum_source(source: &Source, enums: &super::enums::Registry) -> Result<()> {
    match source {
        Source::Table(_, _) | Source::Only(..) | Source::Working(_) => Ok(()),
        Source::Recursive(query, ..) | Source::Derived(query, ..) => {
            validate_select_enum_references(query, enums)
        }
        Source::Sample(_, _, _, args)
        | Source::TableFunction(_, args, ..)
        | Source::PartitionOrdinal(_, args, ..)
        | Source::Function(_, args)
        | Source::Series(_, args)
        | Source::Subscripts(_, args) => {
            for arg in args {
                validate_enum_expression(arg, enums)?;
            }
            Ok(())
        }
        Source::Using(left, right, ..) => {
            validate_enum_source(left, enums)?;
            validate_enum_source(right, enums)
        }
        Source::Join(left, right, condition, _) => {
            validate_enum_source(left, enums)?;
            validate_enum_source(right, enums)?;
            validate_enum_expression(condition, enums)
        }
    }
}

fn validate_enum_expression(expression: &Expr, enums: &super::enums::Registry) -> Result<()> {
    match &expression.kind {
        ExprKind::Literal(_, ty)
        | ExprKind::Parameter(_, Some(ty))
        | ExprKind::Attribute(_, _, ty) => validate_enum_type(*ty, enums),
        ExprKind::Cast(inner, ty, _, _) => {
            validate_enum_type(*ty, enums)?;
            validate_enum_expression(inner, enums)
        }
        ExprKind::ExtractEpoch(inner)
        | ExprKind::Field(inner, _)
        | ExprKind::ReverseNullOrder(inner)
        | ExprKind::BitNot(inner)
        | ExprKind::UnaryPlus(inner)
        | ExprKind::UnaryMinus(inner)
        | ExprKind::Not(inner)
        | ExprKind::Is(inner, _, _, _) => validate_enum_expression(inner, enums),
        ExprKind::Binary(_, left, right) | ExprKind::ScalarArray(_, left, right, _) => {
            validate_enum_expression(left, enums)?;
            validate_enum_expression(right, enums)
        }
        ExprKind::Array(args, _)
        | ExprKind::ArrayRows(_, args)
        | ExprKind::Call(_, args)
        | ExprKind::RoutineCall(_, args)
        | ExprKind::Exists(_, args)
        | ExprKind::Row(args)
        | ExprKind::AtZone(args)
        | ExprKind::Coalesce(args)
        | ExprKind::NullIf(args)
        | ExprKind::MinMax(_, args) => {
            for arg in args {
                validate_enum_expression(arg, enums)?;
            }
            Ok(())
        }
        ExprKind::Case(branches, fallback, test) => {
            if let Some(test) = test {
                validate_enum_expression(test, enums)?;
            }
            for (condition, value) in branches {
                validate_enum_expression(condition, enums)?;
                validate_enum_expression(value, enums)?;
            }
            validate_enum_expression(fallback, enums)
        }
        ExprKind::ArrayProbe(left, _) | ExprKind::InSelect(left, ..) => {
            validate_enum_expression(left, enums)
        }
        ExprKind::In(left, args, _) => {
            validate_enum_expression(left, enums)?;
            for arg in args {
                validate_enum_expression(arg, enums)?;
            }
            Ok(())
        }
        ExprKind::CurrentTimestamp(_)
        | ExprKind::ScalarSelect(_)
        | ExprKind::Default
        | ExprKind::InferredParameter(_, _)
        | ExprKind::Parameter(_, None)
        | ExprKind::ExpandedField(..)
        | ExprKind::WholeRow(_)
        | ExprKind::Column(_, _) => Ok(()),
    }
}

#[cfg(test)]
mod foreign_key_tests {
    use super::*;

    #[test]
    fn parses_named_foreign_keys_and_delete_actions() {
        for (suffix, expected) in [
            ("", DeleteAction::NoAction),
            ("ON DELETE NO ACTION", DeleteAction::NoAction),
            ("ON DELETE CASCADE", DeleteAction::Cascade),
            ("ON DELETE SET NULL", DeleteAction::SetNull),
        ] {
            let sql = format!(
                r#"ALTER TABLE ONLY public.child ADD CONSTRAINT "MyFK"
                FOREIGN KEY ("Ref") REFERENCES public.parent (ID) {suffix};"#
            );
            let Statement::AddForeignKey(table, name, column, parent, referenced, action) =
                parse(&sql).unwrap()
            else {
                panic!("expected ADD FOREIGN KEY");
            };
            assert_eq!(
                table,
                RelationName::new(Some("public".into()), "child".into())
            );
            assert_eq!(name.as_deref(), Some("MyFK"));
            assert_eq!(column, "Ref");
            assert_eq!(
                parent,
                RelationName::new(Some("public".into()), "parent".into())
            );
            assert_eq!(referenced.as_deref(), Some("id"));
            assert_eq!(action, expected);
        }
    }

    #[test]
    fn rejects_unsupported_foreign_key_forms() {
        let sql = "ALTER TABLE c ADD CONSTRAINT fk FOREIGN KEY (a) REFERENCES p (b)";
        assert!(matches!(parse(sql), Ok(Statement::AddForeignKey(..))));
        assert!(parse("ALTER TABLE c ADD FOREIGN KEY (a) REFERENCES p").is_ok());
        for (before, after) in [("(a)", "(a, x)"), ("(b)", "(b, y)")] {
            assert!(parse(&sql.replace(before, after)).is_err());
        }
        for suffix in [
            "ON UPDATE CASCADE",
            "ON DELETE RESTRICT",
            "ON DELETE SET DEFAULT",
            "ON DELETE SET NULL (a)",
            "ON DELETE CASCADE ON DELETE NO ACTION",
            "MATCH FULL",
            "DEFERRABLE",
            "NOT VALID",
        ] {
            assert!(parse(&format!("{sql} {suffix}")).is_err());
        }
    }
}

#[cfg(test)]
mod trigger_tests {
    use super::*;

    fn create(condition: &str) -> String {
        format!(
            r#"CREATE TRIGGER guard BEFORE INSERT OR UPDATE OF "Src" ON public.events
            FOR EACH ROW WHEN (({condition})) EXECUTE FUNCTION rules.check_row();"#
        )
    }

    #[test]
    fn parses_row_trigger_names_and_predicates() {
        for (condition, expected) in [
            ("new.flag IS NOT NULL", TriggerWhen::NotNull("flag".into())),
            (
                r#"NEW."Src" = ANY (ARRAY[-1, 2])"#,
                TriggerWhen::AnyInt("Src".into(), vec![-1, 2]),
            ),
        ] {
            let Statement::CreateTrigger(name, table, column, when, function) =
                parse(&create(condition)).unwrap()
            else {
                panic!("expected CREATE TRIGGER");
            };
            assert_eq!(name, "guard");
            assert_eq!(column, "Src");
            assert_eq!(when, expected);
            assert_eq!(
                function,
                RelationName::new(Some("rules".into()), "check_row".into())
            );
            assert_eq!(
                table,
                RelationName::new(Some("public".into()), "events".into())
            );
            assert!(matches!(parse("DROP TRIGGER guard ON public.events"),
                Ok(Statement::DropTrigger(n, t)) if n == name && t == table));
        }
    }

    #[test]
    fn rejects_unsupported_trigger_shapes() {
        for condition in [
            "old.flag IS NOT NULL",
            "flag IS NOT NULL",
            "new.flag IS NOT UNKNOWN",
            "new.flag = ALL (ARRAY[1])",
            "new.flag = ANY (ARRAY[])",
            "new.flag = ANY (ARRAY[NULL])",
            "new.flag = ANY (ARRAY[2147483648])",
            "new.flag = ANY (ARRAY[$1])",
        ] {
            assert_eq!(parse(&create(condition)).unwrap_err().code, "0A000");
        }
        let long = format!("new.flag = ANY (ARRAY[{}1])", "1,".repeat(128));
        assert_eq!(parse(&create(&long)).unwrap_err().code, "54000");
        let sql = create("new.flag IS NOT NULL");
        for (before, after) in [
            ("BEFORE", "AFTER"),
            ("EACH ROW", "EACH STATEMENT"),
            ("check_row()", "check_row(1)"),
            ("UPDATE OF", "DELETE OF"),
        ] {
            assert!(parse(&sql.replace(before, after)).is_err());
        }
        assert!(parse("DROP TRIGGER guard ON events CASCADE").is_err());
    }
}

#[cfg(test)]
mod enum_tests {
    use super::*;

    #[test]
    fn native_halfvec_has_public_namespace_and_bounded_dimensions() {
        let mut catalog = crate::sql::Catalog::default();
        crate::sql::run("CREATE EXTENSION vector", &mut catalog).unwrap();
        let registry = catalog.enum_types();
        let identity = super::super::halfvec_type::HalfvecType {
            oid: registry.vector.installation().unwrap().halfvec_oid,
            dimensions: None,
        };
        let parse_type_name = |name: &str| {
            parse_type_name_with_path(name, registry, super::super::SearchPath::Public)
        };
        let parse = |sql: &str| parse_with_enums(sql, registry);
        for name in [
            "halfvec",
            "public.halfvec",
            "public.\"halfvec\"",
            "\"halfvec\"",
        ] {
            assert_eq!(parse_type_name(name).unwrap(), Type::Halfvec(identity));
            assert_eq!(
                parse_type_name(&format!("{name}(16000)")).unwrap(),
                Type::Halfvec(identity.with_dimensions(Some(16000)))
            );
        }
        for name in ["pg_catalog.halfvec", "\"Halfvec\""] {
            assert_eq!(parse_type_name(name).unwrap_err().code, "42704");
        }
        assert_eq!(
            parse_type_name("missing.halfvec").unwrap_err().code,
            "3F000"
        );
        for (name, message) in [
            (
                "halfvec(0)",
                "dimensions for type halfvec must be at least 1",
            ),
            (
                "halfvec(-1)",
                "dimensions for type halfvec must be at least 1",
            ),
            (
                "halfvec(16001)",
                "dimensions for type halfvec cannot exceed 16000",
            ),
            ("halfvec(2,3)", "invalid type modifier"),
        ] {
            let error = parse_type_name(name).unwrap_err();
            assert_eq!(error.code, "22023", "{name}");
            assert_eq!(error.message, message, "{name}");
        }
        for sql in [
            "SELECT halfvec_in('[1]',0,-1)",
            "SELECT public.halfvec_in('[1]',0,-1)",
            "SELECT public.halfvec '[1]'",
            "SELECT halfvec '[1]'",
            "CREATE TABLE embeddings(value public.halfvec(3))",
        ] {
            assert!(parse(sql).is_ok(), "{sql}");
        }
        assert_eq!(
            parse("SELECT pg_catalog.halfvec_in('[1]',0,-1)")
                .unwrap_err()
                .code,
            "42883"
        );
        let Statement::Select(select) = parse("SELECT public.int4in('1')").unwrap() else {
            panic!("SELECT expected");
        };
        assert!(
            matches!(&select.items[0], Item::Expr(Expr { kind: ExprKind::RoutineCall(name, _), .. }, _) if name.schema.as_deref() == Some("public") && name.name == "int4in")
        );
        assert_eq!(parse_type_name("halfvec[]").unwrap_err().code, "0A000");
    }

    fn registry() -> super::super::enums::Registry {
        let mut types = super::super::enums::Registry::default();
        types
            .insert(16384, "mood".into(), vec!["sad".into(), "ok".into()])
            .unwrap();
        types
            .insert(16385, "Mixed.Type".into(), vec!["x".into()])
            .unwrap();
        types
    }

    #[test]
    fn enum_declarations_preserve_identifiers_and_label_order() {
        let Statement::CreateEnum(name, labels) =
            parse("CREATE TYPE public.\"Mixed.Type\" AS ENUM ('z', '', 'a''b')").unwrap()
        else {
            panic!("enum declaration expected");
        };
        assert_eq!(
            name,
            RelationName::new(Some("public".into()), "Mixed.Type".into())
        );
        assert_eq!(labels, ["z", "", "a'b"]);
        assert!(
            matches!(parse("CREATE TYPE empty_enum AS ENUM ()").unwrap(), Statement::CreateEnum(_, labels) if labels.is_empty())
        );
        for sql in [
            "CREATE TYPE mood AS ENUM (ok)",
            "CREATE TYPE mood AS ENUM ('ok',)",
            "CREATE TYPE mood AS ('ok')",
            "CREATE TYPE mood AS ENUM ('ok') garbage",
            "ALTER TYPE mood ADD VALUE new",
            "ALTER TYPE mood ADD VALUE 'new' AFTER",
            "ALTER TYPE mood RENAME VALUE 'old' TO new",
            "DROP TYPE mood CASCADE",
        ] {
            assert!(parse(sql).is_err(), "{sql}");
        }
    }

    #[test]
    fn enum_types_resolve_from_catalog_with_qualified_names() {
        let types = registry();
        for spelling in ["mood", "public.mood", "\"mood\""] {
            assert_eq!(
                parse_type_name_with_enums(spelling, &types).unwrap(),
                Type::Enum(16384)
            );
            assert_eq!(parse_type_name(spelling).unwrap_err().code, "42704");
        }
        assert_eq!(
            parse_type_name_with_enums("public.\"Mixed.Type\"", &types).unwrap(),
            Type::Enum(16385)
        );
        for spelling in ["pg_catalog.mood", "\"Mood\"", "public.integer"] {
            assert_eq!(
                parse_type_name_with_enums(spelling, &types)
                    .unwrap_err()
                    .code,
                "42704",
                "{spelling}"
            );
        }
        assert_eq!(
            parse_type_name_with_enums("other.mood", &types)
                .unwrap_err()
                .code,
            "3F000"
        );
        assert_eq!(
            parse_type_name_with_enums("mood[]", &types)
                .unwrap_err()
                .code,
            "0A000"
        );
        assert_eq!(
            parse_type_name_with_enums("mood(2)", &types)
                .unwrap_err()
                .code,
            "0A000"
        );
        assert_eq!(parse_type_name("pg_catalog.int4").unwrap(), Type::Int4);
        assert_eq!(parse_type_name("pg_catalog.char").unwrap(), Type::Char);
        assert_eq!(
            parse_type_name("pg_catalog.numeric(5,2)").unwrap(),
            Type::NumericModified {
                precision: 5,
                scale: 2
            }
        );
        let Statement::Create(_, columns, ..) = parse_with_enums(
            "CREATE TABLE moods(value public.mood DEFAULT 'ok'::mood)",
            &types,
        )
        .unwrap() else {
            panic!("table declaration expected");
        };
        assert_eq!(columns[0].1, Type::Enum(16384));
    }

    #[test]
    fn prepared_syntax_rejects_removed_enum_references_inside_expressions() {
        let types = registry();
        for sql in [
            "SELECT 'ok'::mood = 'sad'::mood",
            "SELECT CASE WHEN true THEN 'ok'::mood ELSE NULL END IS NULL",
            "SELECT 1 FROM pg_type WHERE 'ok'::mood IN ('sad'::mood)",
            "CREATE TABLE moods(value mood DEFAULT 'ok'::mood)",
            "INSERT INTO moods VALUES ('ok'::mood)",
            "ALTER TABLE moods ALTER value SET DEFAULT 'ok'::mood",
        ] {
            let syntax = parse_with_enums(sql, &types).unwrap();
            validate_enum_references(&syntax, &types).unwrap();
            assert_eq!(
                validate_enum_references(&syntax, &super::super::enums::Registry::default())
                    .unwrap_err()
                    .code,
                "42704",
                "{sql}"
            );
        }
    }

    #[test]
    fn enum_casts_and_typed_literals_keep_type_result_labels() {
        let types = registry();
        for sql in [
            "SELECT 'ok'::public.mood",
            "SELECT mood 'ok'",
            "SELECT public.mood 'ok'",
            "SELECT \"mood\" 'ok'",
        ] {
            let Statement::Select(select) = parse_with_enums(sql, &types).unwrap() else {
                panic!("SELECT expected");
            };
            assert!(
                matches!(&select.items[0], Item::Expr(Expr {kind: ExprKind::Cast(_, Type::Enum(16384), _, Some(label)), ..}, None) if label=="mood"),
                "{sql}"
            );
        }
    }
}

impl Select {
    fn projected_catalog(&self) -> Option<&RelationName> {
        let [Source::Table(name, _)] = self.sources.as_slice() else {
            return None;
        };
        (name.catalog_visible()
            && super::regclass::catalog_oid(&name.name).is_some()
            && matches!(self.items.as_slice(), [Item::Star(None)])
            && !self.distinct
            && self.unions.is_empty()
            && self.memberships.is_empty()
            && self.filter.is_none()
            && self.group_by.is_empty()
            && self.having.is_none()
            && self.order.is_empty()
            && self.limit.is_none()
            && self.offset.is_none())
        .then_some(name)
    }

    pub(in crate::sql) fn simple_series(&self) -> bool {
        matches!(self.sources.as_slice(),[Source::Series(_,args)] if args.iter().all(|e|matches!(e.kind,ExprKind::Literal(Value::Integer(_),_))))
            && matches!(
                self.items.as_slice(),
                [Item::Expr(
                    Expr {
                        kind: ExprKind::Column(None, _),
                        ..
                    },
                    _
                )]
            )
            && self.unions.is_empty()
            && self.memberships.is_empty()
            && !self.distinct
            && self.filter.is_none()
            && self.group_by.is_empty()
            && self.having.is_none()
            && self.order.is_empty()
            && self.limit.is_none()
            && self.offset.is_none()
    }
}

pub(super) fn set_target(e: &Expr) -> bool {
    matches!(&e.kind,ExprKind::Call(name,_) if matches!(name.as_str(),"generate_series"|"unnest"))
}
