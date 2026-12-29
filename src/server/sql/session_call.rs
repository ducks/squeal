use super::parser::{Expr, ExprKind, Item, Select};
use super::{Column, SqlError, Type, Value};

#[derive(Clone)]
enum Argument {
    Literal(Value),
    Parameter(usize),
}

#[derive(Clone, Copy)]
pub(super) enum Kind {
    SetConfig,
    Notify,
    Sleep,
    Usage,
}

#[derive(Clone)]
pub(super) struct Call {
    pub kind: Kind,
    arguments: Vec<Argument>,
    parameter_types: Vec<Type>,
    label: String,
}

fn unsupported(name: &str) -> SqlError {
    SqlError::new(
        "0A000",
        format!(
            "{name} requires one standalone SELECT call with literal or parameter arguments and no clauses"
        ),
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
        let (kind, targets): (Kind, &[Type]) = match name.as_str() {
            "set_config" => (Kind::SetConfig, &[Type::Text, Type::Text, Type::Bool]),
            "pg_sleep" => (Kind::Sleep, &[Type::Float8]),
            "pg_notify" => (Kind::Notify, &[Type::Text, Type::Text]),
            "pg_notification_queue_usage" => (Kind::Usage, &[]),
            _ => return Ok(None),
        };
        if select.distinct
            || !select.unions.is_empty()
            || !select.memberships.is_empty()
            || !select.sources.is_empty()
            || select.filter.is_some()
            || select.having.is_some()
            || !select.group_by.is_empty()
            || !select.order.is_empty()
            || select.limit.is_some()
            || select.offset.is_some()
        {
            return Err(unsupported(name));
        }
        if args.len() != targets.len() {
            return Err(SqlError::new(
                "42883",
                format!("unsupported function signature: {name}"),
            ));
        }
        let initial = declarations.unwrap_or_default();
        if initial.len() > super::parameters::MAX_PARAMETERS {
            return Err(SqlError::new("54000", "parameter count limit exceeded"));
        }
        let mut parameter_types = initial.to_vec();
        let mut arguments = Vec::new();
        for (expr, &target) in args.iter().zip(targets) {
            match &expr.kind {
                ExprKind::Literal(value, source) => {
                    if target == Type::Float8
                        && matches!(source, Type::Int4 | Type::Int8 | Type::Numeric)
                    {
                        let seconds = super::float8::input(
                            &value
                                .wire_with_context(Default::default())
                                .ok_or_else(|| unsupported(name))?,
                        )?;
                        arguments.push(Argument::Literal(Value::Float8(seconds)));
                        continue;
                    }
                    if *source != Type::Unknown && *source != target {
                        return Err(SqlError::new(
                            "42883",
                            format!("unsupported function signature: {name}"),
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
                        return Err(unsupported(name));
                    }
                    *ty = target;
                    arguments.push(Argument::Parameter(index - 1));
                }
                _ => return Err(unsupported(name)),
            }
        }
        if let Some(index) = parameter_types.iter().position(|ty| *ty == Type::Unknown) {
            return Err(SqlError::new(
                "42P18",
                format!("could not determine data type of parameter ${}", index + 1),
            ));
        }
        Ok(Some(Self {
            kind,
            arguments,
            parameter_types,
            label: alias.clone().unwrap_or_else(|| name.clone()),
        }))
    }

    pub fn parameter_types(&self) -> &[Type] {
        &self.parameter_types
    }

    pub fn columns(&self) -> Vec<Column> {
        vec![Column {
            qualifier: None,
            name: self.label.clone(),
            ty: match self.kind {
                Kind::SetConfig => Type::Text,
                Kind::Notify | Kind::Sleep => Type::Void,
                Kind::Usage => Type::Float8,
            },
        }]
    }

    pub async fn sleep(
        &self,
        values: &[Value],
        deadline: Option<tokio::time::Instant>,
    ) -> Result<Value, SqlError> {
        let seconds = match self.resolve(values)?[0] {
            Value::Null => return Ok(Value::Null),
            Value::Float8(v) => v.get().max(0.0),
            _ => return Err(unsupported("pg_sleep")),
        };
        let duration = std::time::Duration::try_from_secs_f64(seconds)
            .map_err(|_| SqlError::new("22003", "pg_sleep duration out of range"))?;
        let end = tokio::time::Instant::now()
            .checked_add(duration)
            .ok_or_else(|| SqlError::new("22003", "pg_sleep duration out of range"))?;
        if !duration.is_zero() {
            tokio::time::sleep_until(deadline.map_or(end, |d| d.min(end))).await;
        }
        super::types::check_deadline(deadline)?;
        Ok(Value::Text(String::new()))
    }

    pub fn notify(&self, values: &[Value]) -> Result<super::notify::Command, SqlError> {
        let args = self.resolve(values)?;
        let text = |arg: &Value| match arg {
            Value::Text(s) => Ok(s.clone()),
            Value::Null => Ok(String::new()),
            _ => Err(SqlError::new("XX000", "invalid pg_notify argument")),
        };
        Ok(super::notify::Command::Notify(
            text(args[0])?,
            text(args[1])?,
        ))
    }

    fn resolve<'a>(&'a self, values: &'a [Value]) -> Result<Vec<&'a Value>, SqlError> {
        super::parameters::validate(&self.parameter_types, values)?;
        let args: Vec<_> = self
            .arguments
            .iter()
            .map(|arg| match arg {
                Argument::Literal(value) => value,
                Argument::Parameter(index) => &values[*index],
            })
            .collect();
        Ok(args)
    }

    pub fn arguments(&self, values: &[Value]) -> Result<(String, Option<String>, bool), SqlError> {
        let args = self.resolve(values)?;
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
