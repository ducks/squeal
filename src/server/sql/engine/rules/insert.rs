use super::*;
use crate::sql::{
    parser::{ExprKind, InsertColumn, InsertStep},
    regclass::quote,
};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Input {
    New(String),
    Integer(i32),
    Text(String),
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InsertAction {
    pub target: RelationName,
    pub columns: Vec<InsertColumn>,
    pub rows: Vec<Vec<Input>>,
    pub select: bool,
    pub slot: u32,
}

fn index(expr: &Expr) -> Result<i32> {
    if let ExprKind::Literal(Value::Integer(n), Type::Int4) = expr.kind {
        if let Ok(n) = i32::try_from(n) {
            return Ok(n);
        }
    }
    Err(SqlError::new(
        "0A000",
        "rule targets require constant integer subscripts",
    ))
}

impl InsertAction {
    pub(super) fn bytes(&self) -> usize {
        self.target.name.len()
            + self.target.schema.as_ref().map_or(0, String::len)
            + self
                .columns
                .iter()
                .map(|c| {
                    std::mem::size_of::<InsertColumn>()
                        + c.name.len()
                        + c.path
                            .iter()
                            .map(|s| {
                                std::mem::size_of::<InsertStep>()
                                    + match s {
                                        InsertStep::Field(f) => f.len(),
                                        InsertStep::Index(_) => std::mem::size_of::<Expr>(),
                                    }
                            })
                            .sum::<usize>()
                })
                .sum::<usize>()
            + self
                .rows
                .iter()
                .map(|row| {
                    std::mem::size_of::<Vec<Input>>()
                        + row
                            .iter()
                            .map(|input| {
                                std::mem::size_of::<Input>()
                                    + match input {
                                        Input::New(s) | Input::Text(s) => s.len(),
                                        Input::Integer(_) => 0,
                                    }
                            })
                            .sum::<usize>()
                })
                .sum::<usize>()
    }

    pub(super) fn validate(&self, catalog: &Catalog, name: &str, source: &Table) -> Result<()> {
        if self.target.name == name
            || self.target.schema.as_deref() != Some("public")
            || !(4..8).contains(&self.slot)
            || self.columns.is_empty()
            || self.rows.is_empty()
            || self.rows.len() > 32
            || self.select && self.rows.len() != 1
            || !self
                .rows
                .iter()
                .flatten()
                .any(|v| matches!(v, Input::New(_)))
        {
            return Err(SqlError::new("0A000", "unsupported INSERT rule shape"));
        }
        for column in &self.columns {
            for step in &column.path {
                if let InsertStep::Index(expr) = step {
                    index(expr)?;
                }
            }
        }
        let target = table(catalog, &self.target)?;
        if catalog.temporary.is_some() {
            return Err(SqlError::new(
                "0A000",
                "temporary INSERT rules are not supported",
            ));
        }
        if target.rules.iter().any(|r| r.event == Event::Insert)
            || !source.triggers.is_empty()
            || !target.triggers.is_empty()
            || catalog.partitioned(name)
            || catalog.partitioned(&self.target.name)
        {
            return Err(SqlError::new(
                "0A000",
                "INSERT rules require ordinary tables without triggers or chained INSERT rules",
            ));
        }
        self.plan(
            catalog,
            source,
            &[vec![Value::Null; source.columns.len()]],
            BindingContext::default(),
        )?;
        Ok(())
    }

    fn plan(
        &self,
        catalog: &Catalog,
        source: &Table,
        inserted: &[Vec<Value>],
        binding: BindingContext,
    ) -> Result<PreparedInsert> {
        if inserted.len().saturating_mul(self.rows.len()) > MAX_ROWS {
            return Err(limit("INSERT rule row limit exceeded"));
        }
        let mut rows = Vec::new();
        let mut bytes = 0;
        for new in inserted {
            for values in &self.rows {
                let mut row = Vec::new();
                for input in values {
                    let (v, ty) = match input {
                        Input::Integer(n) => (Value::Integer((*n).into()), Type::Int4),
                        Input::Text(s) => (Value::Text(s.clone()), Type::Text),
                        Input::New(name) => {
                            let i = source
                                .columns
                                .iter()
                                .position(|c| c.name == *name)
                                .ok_or_else(|| {
                                    SqlError::new(
                                        "42703",
                                        format!("column new.{name} does not exist"),
                                    )
                                })?;
                            (new[i].clone(), source.columns[i].ty)
                        }
                    };
                    bytes = write::budget(bytes, std::mem::size_of::<Expr>() + v.bytes())?;
                    row.push(Expr {
                        position: 1,
                        kind: ExprKind::Literal(v, ty),
                    });
                }
                rows.push(row);
            }
        }
        prepare_insert_with_context(
            self.target.clone(),
            Some(self.columns.clone()),
            rows,
            catalog,
            &[],
            binding,
        )
    }

    pub(super) fn render(&self) -> Result<String> {
        let mut columns = Vec::new();
        for column in &self.columns {
            let mut name = quote(&column.name);
            for step in &column.path {
                match step {
                    InsertStep::Field(f) => {
                        name.push('.');
                        name.push_str(&quote(f));
                    }
                    InsertStep::Index(expr) => name.push_str(&format!("[{}]", index(expr)?)),
                }
            }
            columns.push(name);
        }
        let prefix = format!(
            " INSERT INTO {} ({})",
            quote(&self.target.name),
            columns.join(", ")
        );
        let render = |row: &Vec<Input>, sep: &str| {
            row.iter()
                .map(|v| match v {
                    Input::New(name) => format!("new.{}", quote(name)),
                    Input::Integer(n) => n.to_string(),
                    Input::Text(s) => format!("'{}'::text", s.replace('\'', "''")),
                })
                .collect::<Vec<_>>()
                .join(sep)
        };
        let body = if self.select {
            format!("  SELECT {}", render(&self.rows[0], ",\n            "))
        } else if self.rows.len() == 1 {
            format!("\n  VALUES ({})", render(&self.rows[0], ", "))
        } else {
            let rows = self
                .rows
                .iter()
                .map(|r| format!("({})", render(r, ",")))
                .collect::<Vec<_>>();
            format!(" VALUES {}", rows.join(", "))
        };
        Ok(prefix + &body)
    }
}

pub(in crate::sql::engine) fn apply(
    catalog: &mut Catalog,
    name: &str,
    start: usize,
    context: EvaluationContext,
) -> Result<()> {
    let source = &catalog.tables[name];
    if source.rows.len() == start {
        return Ok(());
    }
    let mut actions = source
        .rules
        .iter()
        .enumerate()
        .filter_map(|(i, rule)| rule.insert().map(|_| i))
        .collect::<Vec<_>>();
    actions.sort_by_key(|i| &source.rules[*i].name);
    for i in actions {
        let source = &catalog.tables[name];
        let action = source.rules[i].insert().expect("selected INSERT rule");
        let plan = action.plan(catalog, source, &source.rows[start..], context.into())?;
        plan.execute_with_context(catalog, &[], context)?;
    }
    Ok(())
}
