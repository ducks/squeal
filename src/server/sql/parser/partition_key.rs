//! Parse supported partition expressions using the regular expression grammar.
use super::*;

impl Parser<'_> {
    // The relation's row type is not visible in the catalog until CREATE
    // finishes. Resolve a self-reference against its declared columns.
    pub(super) fn row_partition_key(
        &mut self,
        table: &str,
        options: &mut CreateOptions,
        columns: &[ColumnDefinition],
    ) -> Result<bool> {
        let start = self.cursor;
        if !self.eat("(") {
            return Ok(false);
        }
        let whole = if self.eat("row") && self.eat("(") {
            let mut fields = vec![self.identifier()?];
            while self.eat(",") {
                fields.push(self.identifier()?);
            }
            self.expect(")")?;
            if !self.eat("::") {
                self.cursor = start;
                return Ok(false);
            }
            if self.identifier()? != table || !fields.iter().eq(columns.iter().map(|c| &c.0)) {
                return Err(unsupported());
            }
            false
        } else if self.cursor == start + 1
            && self.at_identifier()
            && self.identifier()? == table
            && self.is(")")
            && !columns.iter().any(|c| c.0 == table)
        {
            true
        } else {
            self.cursor = start;
            return Ok(false);
        };
        self.expect(")")?;
        if columns.is_empty()
            || columns.iter().any(|c| c.1 != Type::Int4)
            || options.primary.is_some()
            || !options.keys.is_empty()
        {
            return Err(unsupported());
        }
        options.row_key = Some(whole);
        options.range_keys = columns.iter().map(|c| c.0.clone()).collect();
        options
            .key_positions
            .resize(columns.len(), self.tokens[start].position);
        Ok(true)
    }

    pub(super) fn partition_key(&mut self, options: &mut CreateOptions, hash: bool) -> Result<()> {
        let call = self
            .tokens
            .get(self.cursor + 1)
            .is_some_and(|t| matches!(&t.kind,TokenKind::Symbol(s) if s == "("));
        if !call && !self.is("(") {
            options.range_keys.push(self.identifier()?);
            return Ok(());
        }
        let enclosed = self.eat("(");
        let outer = self.memberships.replace(Vec::new());
        let expr = self.expr(0)?;
        let queries = std::mem::replace(&mut self.memberships, outer);
        if queries.is_some_and(|q| !q.is_empty()) {
            return Err(SqlError::new(
                "0A000",
                "cannot use subquery in partition key expression",
            ));
        }
        if self.is("over") {
            return Err(SqlError::new(
                "42P20",
                "window functions are not allowed in partition key expressions",
            ));
        }
        if enclosed {
            self.expect(")")?;
        }
        let index = options.range_keys.len();
        let pseudo = |ty: &str| {
            SqlError::new(
                "42P16",
                format!("partition key column {} has pseudo-type {ty}", index + 1),
            )
        };
        use ExprKind::*;
        let key = match &expr.kind {
            Column(None, key) => key.clone(),
            Literal(_, Type::Unknown) => return Err(pseudo("unknown")),
            Row(_) => return Err(pseudo("record")),
            Literal(..) => {
                return Err(SqlError::new(
                    "42P17",
                    "cannot use constant expression as partition key",
                ));
            }
            Call(name, _) if aggregate::builtin_name(name) => {
                return Err(SqlError::new(
                    "42803",
                    "aggregate functions are not allowed in partition key expressions",
                ));
            }
            _ if expr.returns_set() => return Err(set_error()),
            Call(name, args) if !hash && (name == "abs" || name == "lower" && options.list_key) => {
                let [
                    Expr {
                        kind: Column(None, key),
                        ..
                    },
                ] = args.as_slice()
                else {
                    return Err(unsupported());
                };
                if name == "lower" {
                    options.list_lower = true;
                } else {
                    options
                        .range_offsets
                        .insert(index, PartitionExpression::Function(PartitionFunction::Abs));
                }
                key.clone()
            }
            Call(name, args) if !hash && !options.list_key && name == "substr" => {
                let [
                    Expr {
                        kind: Column(None, key),
                        ..
                    },
                    start,
                    length,
                ] = args.as_slice()
                else {
                    return Err(unsupported());
                };
                let integer = |e: &Expr| match e.kind {
                    Literal(Value::Integer(n), _) => i32::try_from(n).map_err(|_| unsupported()),
                    _ => Err(unsupported()),
                };
                let start = integer(start)?;
                let length = integer(length)?;
                if start < 0 || length < 0 {
                    return Err(unsupported());
                }
                options.range_offsets.insert(
                    index,
                    PartitionExpression::Function(PartitionFunction::Substr { start, length }),
                );
                key.clone()
            }
            Binary(op, left, right) if !hash => {
                let Column(None, key) = &left.kind else {
                    return Err(unsupported());
                };
                let constant = match &right.kind {
                    Literal(Value::Integer(n), _) => *n,
                    UnaryMinus(arg) => match arg.kind {
                        Literal(Value::Integer(n), _) => n.checked_neg().ok_or_else(unsupported)?,
                        _ => return Err(unsupported()),
                    },
                    _ => return Err(unsupported()),
                };
                if op == "%" && options.list_key && (1..=i64::from(i32::MAX)).contains(&constant) {
                    options.list_divisor = Some(constant as i32);
                } else if op == "+" {
                    let offset = i32::try_from(constant)
                        .map_err(|_| SqlError::new("22003", "integer out of range"))?;
                    options
                        .range_offsets
                        .insert(index, PartitionExpression::Offset(offset));
                } else {
                    return Err(unsupported());
                }
                key.clone()
            }
            Call(_, args) => {
                let key = args.iter().find_map(|arg| match &arg.kind {
                    Column(None, key) => Some(key.clone()),
                    _ => None,
                });
                options.key_calls.push((index, expr));
                if let Some(key) = key {
                    key
                } else {
                    return Ok(());
                }
            }
            _ => return Err(unsupported()),
        };
        options.range_keys.push(key);
        Ok(())
    }
}

fn unsupported() -> SqlError {
    SqlError::new("0A000", "unsupported partition key expression")
}
fn set_error() -> SqlError {
    SqlError::new(
        "0A000",
        "set-returning functions are not allowed in partition key expressions",
    )
}

impl Expr {
    pub(in crate::sql) fn check_key_calls(
        calls: &[(usize, Self)],
        expressions: &mut std::collections::BTreeMap<usize, PartitionExpression>,
        columns: &[crate::sql::bind::Column],
        routines: &crate::sql::routines::Registry,
    ) -> Result<()> {
        for (i, expr) in calls {
            let ExprKind::Call(name, args) = &expr.kind else {
                return Err(unsupported());
            };
            let types = args
                .iter()
                .map(|e| crate::sql::bind::bind(e, columns).map(|b| b.ty))
                .collect::<Result<Vec<_>>>()?;
            let oid = routines
                .resolve_signature("public", name, &types)
                .or_else(|| match types.as_slice() {
                    [ty] if ty.domain_base() == Type::Int4 => {
                        routines.resolve_signature("public", name, &[Type::Int4])
                    }
                    _ => None,
                })
                .ok_or_else(unsupported)?;
            let sig = routines.definitions[&oid]
                .sql
                .as_ref()
                .ok_or_else(unsupported)?;
            if sig.setof {
                return Err(set_error());
            }
            if matches!(
                args.as_slice(),
                [Expr {
                    kind: ExprKind::Column(None, _),
                    ..
                }]
            ) && let Some(delta) = routines.partition_offset(oid)
            {
                expressions.insert(
                    *i,
                    PartitionExpression::Function(PartitionFunction::SqlOffset { oid, delta }),
                );
                continue;
            }
            if sig.volatility != b'i' {
                return Err(SqlError::new(
                    "42P17",
                    "functions in partition key expression must be marked IMMUTABLE",
                ));
            }
            if args.is_empty() {
                return Err(SqlError::new(
                    "42P17",
                    "cannot use constant expression as partition key",
                ));
            }
            return Err(unsupported());
        }
        Ok(())
    }
}
