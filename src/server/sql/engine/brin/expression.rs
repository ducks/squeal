//! Immutable, zero-argument SQL expressions have one value across every
//! heap tuple. Rebind them at recovery to verify the captured dependency.
use super::*;
use crate::sql::{regclass::quote, routines::Registry};

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::sql::engine) struct Key {
    pub(in crate::sql::engine) name: String,
    pub(in crate::sql::engine) oid: u32,
    pub(super) value: Option<i64>,
}

impl Key {
    pub(in crate::sql::engine) fn sql(&self) -> String {
        format!("{}()", quote(&self.name))
    }
    fn bind(sql: &str, context: EvaluationContext) -> Result<Self> {
        let registry = context
            .routines
            .ok_or_else(|| limit("missing BRIN routine catalog"))?;
        let expr = crate::sql::parser::stored_expression(sql)?;
        let bound = bind::bind_with_context(&expr, &[], context.into())?;
        let unsupported = || {
            SqlError::new(
                "0A000",
                "BRIN expressions require a zero-argument SQL function returning integer",
            )
        };
        let Kind::SqlCall(call, args) = &bound.kind else {
            return Err(unsupported());
        };
        let function = registry
            .definitions
            .get(&call.oid)
            .ok_or_else(unsupported)?;
        let signature = function.sql.as_ref().ok_or_else(unsupported)?;
        if signature.volatility != b'i' {
            return Err(SqlError::new(
                "42P17",
                "functions in index expression must be marked IMMUTABLE",
            ));
        }
        if !args.is_empty()
            || signature.plpgsql
            || signature.result != Type::Int4
            || !signature.types().is_empty()
            || function.schema != "public"
        {
            return Err(unsupported());
        }
        let value = match bind::evaluate(&bound, &[], &[], context)? {
            Value::Integer(v) => Some(v),
            Value::Null => None,
            _ => return Err(unsupported()),
        };
        Ok(Self {
            name: function.name.clone(),
            oid: call.oid,
            value,
        })
    }
    pub(in crate::sql::engine) fn validate(&self, registry: &Registry) -> Result<()> {
        if &Self::bind(
            &self.sql(),
            EvaluationContext {
                routines: Some(registry),
                ..Default::default()
            },
        )? != self
        {
            return Err(limit("BRIN index function dependency changed"));
        }
        Ok(())
    }
}
impl Definition {
    pub(in crate::sql::engine) fn expression(
        name: String,
        table: &Table,
        pages_per_range: Option<u32>,
        sql: String,
        context: EvaluationContext,
    ) -> Result<Self> {
        let key = Key::bind(&sql, context)?;
        Self {
            name,
            column: 0,
            expression: Some(Box::new(key)),
            pages_per_range,
            minmax: Vec::new(),
            bloom: Vec::new(),
            ranges: Vec::new(),
        }
        .rebuilt(table)
    }
}
