use super::{
    Bound, Column, Kind, MAX_ARGS, Result, ScalarProgram, Signature, SqlError, Type, bind,
    implicit, scalar, supported,
};
use crate::sql::enums::Registry;

impl Signature {
    pub(super) fn validate_outputs(&self, enums: &Registry) -> Result<()> {
        if self.outputs.is_empty() {
            return Ok(());
        }
        let unsupported = || SqlError::new("0A000", "unsupported SQL output parameters");
        if self.outputs.len() > MAX_ARGS
            || self.output_name.is_some()
            || self.internal
            || self.plpgsql
                && !(self.setof
                    && self
                        .args
                        .iter()
                        .all(|(name, ty)| name.is_some() && *ty == Type::Text))
            || self.module.is_some()
            || self.return_body
            || self.result
                != if !self.procedure && self.outputs.len() == 1 {
                    self.outputs[0].ty
                } else {
                    Type::Record
                }
        {
            return Err(unsupported());
        }
        let mut names = std::collections::BTreeSet::new();
        for output in &self.outputs {
            if output.before_input.is_some_and(|i| {
                i > self.args.len() || output.input.is_some() || self.setof && !self.plpgsql
            }) {
                return Err(unsupported());
            }
            self.validate_result(output.ty)?;
            let name = &output.name;
            if name.is_empty()
                || name.len() > 63
                || name.contains('\0')
                || (!supported(output.ty)
                    && !super::polymorphic(output.ty)
                    && !(self.plpgsql
                        && self.setof
                        && matches!(output.ty, Type::Json | Type::Name | Type::Char)
                        && !self.args.is_empty()))
                || !enums.valid_domain(output.ty)
                || matches!(output.ty,Type::Enum(oid) if enums.definition(oid).is_none())
                || matches!(output.ty,Type::Range(k) if !k.registered(enums))
            {
                return Err(unsupported());
            }
            if let Some(i) = output.input {
                if self.setof
                    || !matches!(self.args.get(i),Some((Some(n), ty)) if n == name && *ty == output.ty)
                {
                    return Err(unsupported());
                }
            }
            if !names.insert(name)
                || (!self.setof
                    && output.input.is_none()
                    && self.args.iter().any(|(n, _)| n.as_ref() == Some(name)))
            {
                return Err(SqlError::new(
                    "42P13",
                    format!("parameter name \"{name}\" used more than once"),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn compile_outputs(&self, bound: Bound) -> Result<ScalarProgram> {
        let mismatch = || SqlError::new("42P13", "return type mismatch in SQL function");
        let Kind::Row(fields) = bound.kind else {
            return Err(mismatch());
        };
        let mut values = Vec::new();
        for (field, output) in fields.into_iter().zip(&self.outputs) {
            if !scalar(&field) {
                return Err(SqlError::new("0A000", "unsupported SQL output expression"));
            }
            let field = if field.ty == Type::Unknown {
                bind::coerce(field, Type::Text)?
            } else {
                field
            };
            if !implicit(field.ty, output.ty) {
                return Err(mismatch());
            }
            let mut field = bind::coerce(field, output.ty)?;
            field.label = output.name.clone();
            values.push(field);
        }
        Ok(ScalarProgram {
            fold: None,
            block: None,
            execute_into: false,
            discard: None,
            value: Bound {
                kind: Kind::Row(values),
                ty: Type::Record,
                label: "row".into(),
            },
            notice: None,
        })
    }

    pub(super) fn output_columns(&self) -> Result<Vec<Column>> {
        if let Some(name) = &self.output_name {
            return Ok(vec![Column {
                qualifier: None,
                name: name.clone(),
                ty: self.result,
            }]);
        }
        if self.outputs.is_empty() {
            return Err(SqlError::new(
                "0A000",
                "FROM function requires named output parameters",
            ));
        }
        Ok(self
            .outputs
            .iter()
            .map(|o| Column {
                qualifier: None,
                name: o.name.clone(),
                ty: o.ty,
            })
            .collect())
    }
}
