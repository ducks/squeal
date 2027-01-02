use super::*;
use crate::sql::base::{Ddl, Layout, MethodSpec};

impl Parser<'_> {
    pub(super) fn base_options(&mut self, name: RelationName) -> Result<Statement> {
        let mut options = crate::sql::base::TypeOptions::default();
        loop {
            let key = self.identifier()?;
            self.expect("=")?;
            let value = self.relation_name()?;
            let builtin = matches!(value.schema.as_deref(), None | Some("pg_catalog"));
            let support = &mut options.support;
            match key.as_str() {
                "send" if options.send.is_none() => options.send = Some(value),
                "receive" if options.receive.is_none() => options.receive = Some(value),
                "storage" if options.storage.is_none() && value.schema.is_none() => {
                    options.storage = Some(match value.name.as_str() {
                        "plain" => b'p',
                        "main" => b'm',
                        "extended" => b'x',
                        "external" => b'e',
                        _ => return Err(SqlError::new("0A000", "unsupported type storage")),
                    })
                }
                "typmod_in"
                    if !support.varchar_mod_in && builtin && value.name == "varchartypmodin" =>
                {
                    support.varchar_mod_in = true
                }
                "typmod_out"
                    if !support.varchar_mod_out && builtin && value.name == "varchartypmodout" =>
                {
                    support.varchar_mod_out = true
                }
                "analyze" if !support.ts_analyze && builtin && value.name == "ts_typanalyze" => {
                    support.ts_analyze = true
                }
                "subscript"
                    if !support.raw_subscript
                        && builtin
                        && value.name == "raw_array_subscript_handler" =>
                {
                    support.raw_subscript = true
                }
                _ => {
                    return Err(SqlError::new(
                        "0A000",
                        "unsupported or duplicate type option",
                    ));
                }
            }
            if !self.eat(",") {
                break;
            }
        }
        self.expect(")")?;
        Ok(Statement::CastDdl(Box::new(Ddl::AlterBase(name, options))))
    }
    pub(super) fn base_ddl(&mut self, name: RelationName) -> Result<Statement> {
        if !self.eat("(") {
            return Ok(Statement::CastDdl(Box::new(Ddl::Shell(name))));
        }
        let mut input = None;
        let mut output = None;
        let mut layout = None;
        let mut category = None;
        let mut preferred = None;
        let mut element = false;
        let mut double = false;
        let mut typmod_in = false;
        let mut typmod_out = false;
        let mut alignment = false;
        let mut default = None;
        let mut fixed = false;
        let mut by_value = false;
        let mut unsupported_length = false;
        loop {
            let pos = self.tokens.get(self.cursor).map_or(1, |t| t.position);
            let option = self.identifier()?;
            if !matches!(
                option.as_str(),
                "input"
                    | "output"
                    | "internallength"
                    | "alignment"
                    | "typmod_in"
                    | "typmod_out"
                    | "element"
                    | "category"
                    | "preferred"
                    | "default"
                    | "passedbyvalue"
                    | "like"
                    | "storage"
                    | "collatable"
                    | "delimiter"
                    | "receive"
                    | "send"
                    | "analyze"
                    | "subscript"
            ) {
                let mut warning = SqlError::new(
                    "42601",
                    format!(r#"type attribute "{option}" not recognized"#),
                )
                .at(pos);
                warning.warning = true;
                self.warnings.push(warning);
                if self.eat("=") {
                    self.setting_value(false)?;
                }
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
                continue;
            }
            if option != "passedbyvalue" {
                self.expect("=")?;
            }
            match option.as_str() {
                "input" if input.is_none() => input = Some(self.relation_name()?),
                "output" if output.is_none() => output = Some(self.relation_name()?),
                "internallength" if layout.is_none() && self.eat("variable") => {
                    layout = Some(Layout::Text)
                }
                "internallength"
                    if layout.is_none()
                        && matches!(self.tokens.get(self.cursor).map(|t| &t.kind),Some(TokenKind::Number(n)) if n == "4") =>
                {
                    self.cursor += 1;
                    fixed = true;
                    layout = Some(Layout::Int4);
                }
                "internallength"
                    if layout.is_none()
                        && matches!(self.tokens.get(self.cursor).map(|t| &t.kind),Some(TokenKind::Number(n)) if n=="24") =>
                {
                    self.cursor += 1;
                    layout = Some(Layout::Widget);
                }
                "alignment" if !alignment && self.eat("double") => {
                    alignment = true;
                    double = true;
                }
                "typmod_in" if !typmod_in && self.eat("numerictypmodin") => typmod_in = true,
                "typmod_out" if !typmod_out && self.eat("numerictypmodout") => typmod_out = true,
                "internallength"
                    if layout.is_none()
                        && matches!(self.tokens.get(self.cursor).map(|t| &t.kind),Some(TokenKind::Number(n)) if n=="16") =>
                {
                    self.cursor += 1;
                    layout = Some(Layout::Int44);
                }
                "internallength"
                    if layout.is_none()
                        && !unsupported_length
                        && matches!(
                            self.tokens.get(self.cursor).map(|t| &t.kind),
                            Some(TokenKind::Number(_))
                        ) =>
                {
                    self.cursor += 1;
                    unsupported_length = true;
                }
                "element"
                    if !element && (self.eat("int4") || self.eat("int") || self.eat("integer")) =>
                {
                    element = true
                }
                "category" if category.is_none() => {
                    let value = self.setting_value(false)?;
                    if value.len() != 1 || !value.as_bytes()[0].is_ascii_graphic() {
                        return Err(SqlError::new("22023", "invalid type category"));
                    }
                    category = Some(value.as_bytes()[0]);
                }
                "preferred" if preferred.is_none() => {
                    preferred = Some(crate::sql::types::boolean(&self.setting_value(false)?)?)
                }
                "default" if default.is_none() => {
                    let Some(TokenKind::String(text) | TokenKind::Number(text)) =
                        self.tokens.get(self.cursor).map(|t| &t.kind)
                    else {
                        return Err(SqlError::new("0A000", "expected literal type default"));
                    };
                    default = Some(text.clone());
                    self.cursor += 1;
                }
                "passedbyvalue" if !by_value => by_value = true,
                "alignment" if !alignment && (self.eat("int4") || self.eat("integer")) => {
                    alignment = true
                }
                "storage" if layout.is_none() && self.eat("main") => layout = Some(Layout::Varchar),
                "like" if layout.is_none() => {
                    let pos = self.tokens.get(self.cursor).map(|t| t.position);
                    let like = self.datatype().map_err(|mut e| {
                        if e.code == "42704" && e.position.is_none() {
                            e.position = pos;
                        }
                        e
                    })?;
                    layout = Some(match like {
                        Type::Float4 | Type::Int4 => Layout::Int4,
                        Type::Float8 | Type::Int8 => Layout::Int8,
                        _ => return Err(SqlError::new("0A000", "unsupported base type layout")),
                    })
                }
                _ => {
                    return Err(SqlError::new(
                        "0A000",
                        "unsupported or duplicate base type option",
                    ));
                }
            }
            if self.eat(")") {
                break;
            }
            self.expect(",")?;
        }
        if unsupported_length || input.is_none() || output.is_none() {
            return Ok(Statement::CastDdl(Box::new(Ddl::Incomplete(
                name,
                input,
                output.is_some(),
            ))));
        }
        if element != (layout == Some(Layout::Int44)) {
            return Err(SqlError::new("0A000", "unsupported element layout"));
        }
        let preference =
            (category.is_some() || preferred.is_some()).then_some(crate::sql::base::Preference {
                category: category.unwrap_or(b'U'),
                preferred: preferred.unwrap_or(false),
            });
        let widget = layout == Some(Layout::Widget);
        if double != widget
            || typmod_in != widget
            || typmod_out != widget
            || widget && default.is_some()
        {
            return Err(SqlError::new(
                "0A000",
                "unsupported base type layout or type modifiers",
            ));
        }
        if fixed != by_value {
            return Err(SqlError::new(
                "0A000",
                "unsupported base type passing convention",
            ));
        }
        let layout = layout.unwrap_or(Layout::Text);
        let (Some(input), Some(output)) = (input, output) else {
            return Err(SqlError::new(
                "42P13",
                "expected input and output for base type",
            ));
        };
        Ok(Statement::CastDdl(Box::new(Ddl::Complete(
            name, input, output, layout, default, preference,
        ))))
    }
    pub(super) fn cast_ddl(&mut self, drop: bool) -> Result<Statement> {
        self.expect("(")?;
        let source = self.datatype()?;
        self.expect("as")?;
        let target = self.datatype()?;
        self.expect(")")?;
        if drop {
            self.eat("restrict");
            return Ok(Statement::CastDdl(Box::new(Ddl::Drop(source, target))));
        }
        let method = if self.eat("without") {
            self.expect("function")?;
            MethodSpec::Binary
        } else {
            self.expect("with")?;
            if self.eat("inout") {
                MethodSpec::InOut
            } else {
                self.expect("function")?;
                let name = self.relation_name()?;
                self.expect("(")?;
                let arg = self.datatype()?;
                self.expect(")")?;
                MethodSpec::Function(name, arg)
            }
        };
        let implicit = self.eat("as");
        if implicit {
            self.expect("implicit")?;
        }
        Ok(Statement::CastDdl(Box::new(Ddl::Create(
            source, target, method, implicit,
        ))))
    }
}
