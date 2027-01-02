use super::*;
use crate::sql::base::Ddl;

#[derive(Clone, Debug)]
pub(in crate::sql) struct Typed {
    pub name: RelationName,
    pub ty: RelationName,
    pub position: usize,
    pub if_not_exists: bool,
    pub fields: Vec<(String, bool, Option<Expr>)>,
    pub primary: Option<String>,
    pub unique: Vec<String>,
}
impl Parser<'_> {
    pub(super) fn column_default_expr(&mut self) -> Result<Expr> {
        let start = self.cursor;
        let expr = self.expr(0);
        if let Err(err) = &expr
            && err.code == "42704"
            && let Some(Token {
                kind: TokenKind::String(value),
                position,
                ..
            }) = self.tokens.get(start)
            && matches!(self.tokens.get(start+1).map(|t|&t.kind),Some(TokenKind::Symbol(s)) if s=="::")
        {
            let value = Expr {
                kind: ExprKind::Literal(Value::Text(value.clone()), Type::Unknown),
                position: *position,
            };
            let position = value.position;
            let cast_position = self.tokens[start + 1].position;
            self.cursor = start + 2;
            let name = self.relation_name()?;
            if self.search_path.public_visible(name.schema.as_deref())
                && let Some(id) = self.enums.and_then(|r| r.row_candidates.get(&name.name))
            {
                return Ok(Expr {
                    kind: ExprKind::Cast(
                        Box::new(value),
                        Type::Composite(*id),
                        Some(cast_position),
                        Some(name.name),
                    ),
                    position,
                });
            }
        }
        expr
    }

    pub(super) fn table_column_datatype(&mut self, column: &str) -> Result<Type> {
        let start = self.cursor;
        match self.column_datatype(column) {
            Err(error) if error.code == "42704" => {
                self.cursor = start;
                let name = self.relation_name()?;
                if self.search_path.public_visible(name.schema.as_deref())
                    && let Some(id) = self.enums.and_then(|r| r.row_candidates.get(&name.name))
                {
                    return Ok(Type::Composite(*id));
                }
                Err(error)
            }
            result => result,
        }
    }
    pub(super) fn column_datatype(&mut self, column: &str) -> Result<Type> {
        // Keep the pseudo-type out of ordinary expression type resolution.
        let start = self.cursor;
        let first = self.identifier()?;
        if (first == "unknown" && !self.is("."))
            || (first == "pg_catalog" && self.eat(".") && self.identifier()? == "unknown")
        {
            return Err(SqlError::new(
                "42P16",
                format!("column \"{column}\" has pseudo-type unknown"),
            ));
        }
        self.cursor = start;
        self.datatype()
    }
    pub(super) fn composite(&mut self, name: RelationName) -> Result<Statement> {
        self.expect("(")?;
        let mut fields = Vec::new();
        if self.eat(")") {
            return Ok(Statement::CastDdl(Box::new(Ddl::Composite(name, fields))));
        }
        loop {
            if fields.len() >= 128 {
                return Err(SqlError::new("54000", "composite field limit exceeded"));
            }
            let col = self.identifier()?;
            if fields.iter().any(|(n, _)| n == &col) {
                return Err(SqlError::new(
                    "42701",
                    format!("column \"{col}\" specified more than once"),
                ));
            }
            let ty = self.column_datatype(&col)?;
            if !matches!(ty, Type::Base(_)) && !crate::sql::record::composite_field(ty) {
                return Err(SqlError::new("0A000", "unsupported composite field type"));
            }
            fields.push((col, ty));
            if self.eat(")") {
                break;
            }
            self.expect(",")?;
        }
        Ok(Statement::CastDdl(Box::new(Ddl::Composite(name, fields))))
    }
    pub(super) fn typed_table(
        &mut self,
        name: RelationName,
        if_not_exists: bool,
    ) -> Result<Statement> {
        let position = self.tokens.get(self.cursor).map_or(1, |t| t.position);
        let ty = self.relation_name()?;
        let mut options = Typed {
            name,
            ty,
            position,
            if_not_exists,
            fields: Vec::new(),
            primary: None,
            unique: Vec::new(),
        };
        if self.eat("(") {
            loop {
                if options.fields.len() + options.unique.len() >= 128 {
                    return Err(SqlError::new("54000", "typed table option limit exceeded"));
                }
                let primary = self.eat("primary");
                if primary || self.eat("unique") {
                    if primary {
                        self.expect("key")?;
                    }
                    self.expect("(")?;
                    let key = self.identifier()?;
                    self.expect(")")?;
                    if primary {
                        if options.primary.replace(key).is_some() {
                            return Err(self.fail("multiple primary keys"));
                        }
                    } else {
                        options.unique.push(key)
                    }
                } else {
                    let field = self.identifier()?;
                    if self.eat("with") {
                        self.expect("options")?;
                    }
                    let mut required = false;
                    let mut default = None;
                    while !self.is(",") && !self.is(")") {
                        if self.eat("not") {
                            self.expect("null")?;
                            required = true;
                        } else if self.eat("primary") {
                            self.expect("key")?;
                            if options.primary.replace(field.clone()).is_some() {
                                return Err(self.fail("multiple primary keys"));
                            }
                        } else if self.eat("unique") {
                            options.unique.push(field.clone());
                        } else if self.eat("default") && default.is_none() {
                            default = Some(self.expr(0)?)
                        } else {
                            return Err(self.fail("unsupported typed table option"));
                        }
                    }
                    options.fields.push((field, required, default));
                }
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        Ok(Statement::CastDdl(Box::new(Ddl::Typed(Box::new(options)))))
    }

    pub(super) fn typed_alter(&mut self, name: &RelationName) -> Result<()> {
        if !self
            .enums
            .is_some_and(|e| e.base.tables.contains_key(&name.name))
        {
            return Ok(());
        }
        let start = self.cursor;
        let msg = if self.eat("add") && self.eat("column") {
            "cannot add column to typed table"
        } else if self.eat("drop") && self.eat("column") {
            "cannot drop column from typed table"
        } else if self.eat("rename") && self.eat("column") {
            "cannot rename column of typed table"
        } else if self.eat("inherit") {
            "cannot change inheritance of typed table"
        } else if self.eat("alter") {
            self.eat("column");
            self.identifier()?;
            if self.is("type") {
                return Err(
                    SqlError::new("42809", "cannot alter column type of typed table")
                        .at(self.tokens[self.cursor - 1].position),
                );
            }
            self.cursor = start;
            return Ok(());
        } else {
            self.cursor = start;
            return Ok(());
        };
        Err(SqlError::new("42809", msg))
    }
}
