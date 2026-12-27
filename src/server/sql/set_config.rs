use super::parser::{Expr, ExprKind, Item, Select};
use super::{Column, SqlError, Type, Value};

#[derive(Clone)]
enum Argument {
    Literal(Value),
    Parameter(usize),
}

#[derive(Clone)]
pub(super) struct Call {
    arguments: Vec<Argument>,
    parameter_types: Vec<Type>,
    label: String,
}

fn unsupported() -> SqlError {
    SqlError::new(
        "0A000",
        "set_config requires one standalone SELECT call with literal or parameter arguments and no clauses",
    )
}

impl Call {
    pub fn prepare(
        select: &Select,
        declarations: Option<&[Type]>,
    ) -> Result<Option<Self>, SqlError> {
        let [
            Item::Expr(
                Expr {
                    kind: ExprKind::Call(name, args),
                    ..
                },
                alias,
            ),
        ] = select.items.as_slice()
        else {
            return Ok(None);
        };
        if name != "set_config" {
            return Ok(None);
        }
        if select.distinct
            || !select.unions.is_empty()
            || !select.memberships.is_empty()
            || !select.sources.is_empty()
            || select.filter.is_some()
            || !select.group_by.is_empty()
            || !select.order.is_empty()
            || select.limit.is_some()
            || select.offset.is_some()
        {
            return Err(unsupported());
        }
        if args.len() != 3 {
            return Err(SqlError::new(
                "42883",
                "unsupported function signature: set_config",
            ));
        }
        let initial = declarations.unwrap_or_default();
        if initial.len() > super::parameters::MAX_PARAMETERS {
            return Err(SqlError::new("54000", "parameter count limit exceeded"));
        }
        let mut parameter_types = initial.to_vec();
        let mut arguments = Vec::new();
        for (expr, target) in args.iter().zip([Type::Text, Type::Text, Type::Bool]) {
            match &expr.kind {
                ExprKind::Literal(value, source) => {
                    if *source != Type::Unknown && *source != target {
                        return Err(SqlError::new(
                            "42883",
                            "unsupported function signature: set_config",
                        ));
                    }
                    arguments.push(Argument::Literal(super::types::cast(
                        value.clone(),
                        *source,
                        target,
                    )?));
                }
                ExprKind::Parameter(index, _) => {
                    if declarations.is_none() {
                        return Err(SqlError::new(
                            "42P02",
                            format!("there is no parameter ${index}"),
                        )
                        .at(expr.position));
                    }
                    if *index == 0 || *index > super::parameters::MAX_PARAMETERS {
                        return Err(SqlError::new("54000", "parameter count limit exceeded"));
                    }
                    parameter_types.resize(parameter_types.len().max(*index), Type::Unknown);
                    let ty = &mut parameter_types[index - 1];
                    if *ty != Type::Unknown && *ty != target {
                        return Err(unsupported());
                    }
                    *ty = target;
                    arguments.push(Argument::Parameter(index - 1));
                }
                _ => return Err(unsupported()),
            }
        }
        if let Some(index) = parameter_types.iter().position(|ty| *ty == Type::Unknown) {
            return Err(SqlError::new(
                "42P18",
                format!("could not determine data type of parameter ${}", index + 1),
            ));
        }
        Ok(Some(Self {
            arguments,
            parameter_types,
            label: alias.clone().unwrap_or_else(|| "set_config".into()),
        }))
    }

    pub fn parameter_types(&self) -> &[Type] {
        &self.parameter_types
    }

    pub fn columns(&self) -> Vec<Column> {
        vec![Column {
            qualifier: None,
            name: self.label.clone(),
            ty: Type::Text,
        }]
    }

    pub fn arguments(&self, values: &[Value]) -> Result<(String, Option<String>, bool), SqlError> {
        super::parameters::validate(&self.parameter_types, values)?;
        let args: Vec<_> = self
            .arguments
            .iter()
            .map(|arg| match arg {
                Argument::Literal(value) => value,
                Argument::Parameter(index) => &values[*index],
            })
            .collect();
        let name = match args[0] {
            Value::Text(name) => name.clone(),
            Value::Null => return Err(SqlError::new("22004", "SET requires parameter name")),
            _ => return Err(SqlError::new("XX000", "invalid set_config name type")),
        };
        let value = match args[1] {
            Value::Text(value) => Some(value.clone()),
            Value::Null => None,
            _ => return Err(SqlError::new("XX000", "invalid set_config value type")),
        };
        let local = match args[2] {
            Value::Bool(local) => *local,
            Value::Null => false,
            _ => return Err(SqlError::new("XX000", "invalid set_config scope type")),
        };
        Ok((name, value, local))
    }
}
