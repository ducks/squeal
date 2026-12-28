use super::*;
use crate::sql::parser::{self, ExprKind};

type Defaults = BTreeMap<usize, defaults::StoredDefault>;

fn integer(ty: Type) -> bool {
    matches!(ty, Type::Int2 | Type::Int4 | Type::Int8)
}

fn supported(expr: &Expr, columns: &[Column], defaults: &Defaults, depth: usize) -> Result<()> {
    if depth > 32 {
        return Err(limit("generation expression depth limit exceeded"));
    }
    let child = |value| supported(value, columns, defaults, depth + 1);
    let unsupported = || SqlError::new("0A000", "generation requires immutable integer arithmetic");
    match &expr.kind {
        ExprKind::Literal(_, ty) if integer(*ty) => Ok(()),
        ExprKind::Column(None, name) => {
            if let Some(i) = columns.iter().position(|c| &c.name == name) {
                if defaults
                    .get(&i)
                    .and_then(|d| d.generation.as_ref())
                    .is_some_and(|m| !m.identity())
                {
                    return Err(SqlError::new(
                        "42P17",
                        "cannot use generated column in column generation expression",
                    ));
                }
                if !integer(columns[i].ty) {
                    return Err(unsupported());
                }
            }
            Ok(())
        }
        ExprKind::UnaryPlus(inner) | ExprKind::UnaryMinus(inner) => child(inner),
        ExprKind::Binary(op, left, right) if matches!(op.as_str(), "+" | "-" | "*" | "/" | "%") => {
            child(left)?;
            child(right)
        }
        _ => Err(unsupported()),
    }
}

#[derive(Default)]
pub(super) struct Plan {
    stored: Vec<(usize, Bound)>,
    virtuals: Vec<(usize, Bound)>,
}

impl Plan {
    pub(super) fn compile(columns: &[Column], defaults: &Defaults) -> Result<Self> {
        let mut result = Self::default();
        let mut bytes = 0;
        for (&i, default) in defaults {
            let Some(mode) = &default.generation else {
                continue;
            };
            let (sql, plan) = match mode {
                Generation::Stored(sql) => (sql, &mut result.stored),
                Generation::Virtual(sql) => (sql, &mut result.virtuals),
                Generation::Always | Generation::ByDefault => {
                    if !integer(columns[i].ty)
                        || default.sequence_id().is_none()
                        || default.oid.is_some()
                    {
                        return Err(limit("invalid identity column"));
                    }
                    continue;
                }
            };
            bytes += sql.len();
            if sql.len() > 8192 || bytes > 32768 || !default.is_null_constant() {
                return Err(limit("invalid or oversized generation expression"));
            }
            let expr = parser::stored_expression(sql)?;
            supported(&expr, columns, defaults, 0)?;
            let value = bind::bind(&expr, columns)?;
            if !integer(columns[i].ty) || !integer(value.ty) {
                return Err(SqlError::new(
                    "0A000",
                    "only integer generation is supported",
                ));
            }
            plan.push((i, bind::coerce(value, columns[i].ty)?));
        }
        Ok(result)
    }

    pub(super) fn has_virtual(&self) -> bool {
        !self.virtuals.is_empty()
    }

    pub(super) fn project(&self, row: &mut [Value], virtuals: bool) -> Result<()> {
        let fields = if virtuals {
            &self.virtuals
        } else {
            &self.stored
        };
        for (i, expr) in fields {
            row[*i] = bind::evaluate(expr, row, &[], EvaluationContext::default())?;
        }
        Ok(())
    }

    pub(super) fn clear_virtual(&self, row: &mut [Value]) {
        for (i, _) in &self.virtuals {
            row[*i] = Value::Null;
        }
    }

    pub(super) fn validate(&self, row: &[Value]) -> Result<()> {
        for (i, expr) in &self.stored {
            if row[*i] != bind::evaluate(expr, row, &[], EvaluationContext::default())? {
                return Err(limit("invalid stored generated value"));
            }
        }
        if self.virtuals.iter().any(|(i, _)| row[*i] != Value::Null) {
            return Err(limit("unexpected persisted virtual value"));
        }
        Ok(())
    }
}

impl Table {
    pub(super) fn generation(&self, i: usize) -> Option<&Generation> {
        self.defaults.get(&i)?.generation.as_ref()
    }

    pub(super) fn reject_virtual(&self) -> Result<()> {
        if self
            .defaults
            .values()
            .any(|d| matches!(d.generation, Some(Generation::Virtual(_))))
        {
            return Err(SqlError::new(
                "0A000",
                "operation on virtual generated columns is unsupported",
            ));
        }
        Ok(())
    }

    pub(super) fn check_assignment(&self, i: usize, update: bool) -> Result<()> {
        let Some(mode) = self.generation(i) else {
            return Ok(());
        };
        if mode == &Generation::ByDefault {
            return Ok(());
        }
        let name = &self.columns[i].name;
        let message = if update {
            format!("column \"{name}\" can only be updated to DEFAULT")
        } else {
            format!("cannot insert a non-DEFAULT value into column \"{name}\"")
        };
        let error = SqlError::new("428C9", message);
        Err(if mode.identity() {
            error.detail(format!(
                "Column \"{name}\" is an identity column defined as GENERATED ALWAYS."
            ))
        } else {
            error.detail(format!("Column \"{name}\" is a generated column."))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::run;

    #[test]
    fn stored_generation_checked_and_virtual_cells_absent_on_disk() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE t (x int, y int generated always as (x+2) stored, z int generated always as (x-2) virtual)", &mut catalog).unwrap();
        run("INSERT INTO t (x) VALUES (4)", &mut catalog).unwrap();
        let mut restored: Catalog =
            serde_json::from_slice(&serde_json::to_vec(&catalog).unwrap()).unwrap();
        restored.validate().unwrap();
        let t = restored.tables.get_mut("t").unwrap();
        assert_eq!(
            t.rows[0],
            [Value::Integer(4), Value::Integer(6), Value::Null]
        );
        t.rows = vec![vec![Value::Integer(4), Value::Integer(8), Value::Null]].into();
        assert!(restored.validate().is_err());
    }
}
