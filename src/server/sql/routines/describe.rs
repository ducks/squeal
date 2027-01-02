use super::*;
use crate::sql::{column_functions::format_type, functions::Function, regclass::quote};

impl Definition {
    pub(in crate::sql) fn describe(
        &self,
        function: Function,
        context: EvaluationContext,
    ) -> Result<Value> {
        if function == Function::RoutineIsVisible {
            return Ok(Value::Bool(
                self.schema == "public" && context.search_path.public_visible(None),
            ));
        }
        let sig = self.sql.as_ref();
        let procedure = sig.is_some_and(|s| s.procedure);
        let result = || -> Result<String> {
            if let Some(s) = sig {
                let prefix = if s.setof { "SETOF " } else { "" };
                let ty = format_type(s.result.oid() as u32, None, context)?;
                Ok(format!("{prefix}{ty}"))
            } else if self.event {
                Ok("event_trigger".into())
            } else {
                Ok("trigger".into())
            }
        };
        if function == Function::RoutineResult {
            return if procedure {
                Ok(Value::Null)
            } else {
                result().map(Value::Text)
            };
        }
        let mut args = Vec::new();
        if let Some(s) = sig {
            let mut input = 0usize;
            for (name, ty, mode) in s.declared_args() {
                let prefix = match mode {
                    b't' => continue,
                    b'b' => "INOUT ",
                    b'v' => "VARIADIC ",
                    b'o' => "OUT ",
                    _ if procedure => "IN ",
                    _ => "",
                };
                let n = if name.is_empty() {
                    String::new()
                } else {
                    format!("{} ", quote(name))
                };
                let ty = format_type(ty.oid() as u32, None, context)?;
                let mut arg = format!("{prefix}{n}{ty}");
                if mode != b'o' {
                    if let Some(index) = input.checked_sub(s.args.len() - s.defaults.len()) {
                        arg.push_str(&format!(" DEFAULT {}", s.defaults[index]));
                    }
                    if let Some(index) = input.checked_sub(s.args.len() - s.literals.len()) {
                        arg.push_str(&format!(
                            " DEFAULT '{}'::{ty}",
                            s.literals[index].replace('\'', "''")
                        ));
                    }
                    input += 1;
                }
                args.push(arg);
            }
        }
        let args = args.join(", ");
        if function == Function::RoutineArguments {
            return Ok(Value::Text(args));
        }
        if sig.is_some_and(|s| {
            s.internal || s.module.is_some() || s.return_body || s.setof || s.output_name.is_some()
        }) {
            return Err(SqlError::new("0A000", "unsupported function declaration"));
        }
        let kind = if procedure { "PROCEDURE" } else { "FUNCTION" };
        let mut sql = format!(
            "CREATE OR REPLACE {kind} {}.{}({args})\n",
            quote(&self.schema),
            quote(&self.name)
        );
        if !procedure {
            sql.push_str(&format!(" RETURNS {}\n", result()?));
        }
        let language = if sig.is_none_or(|s| s.plpgsql) {
            "plpgsql"
        } else {
            "sql"
        };
        sql.push_str(&format!(" LANGUAGE {language}\n"));
        let mut options = Vec::new();
        if let Some(sig) = sig {
            match sig.volatility {
                b'i' => options.push("IMMUTABLE"),
                b's' => options.push("STABLE"),
                _ => {}
            }
            match sig.parallel {
                b's' => options.push("PARALLEL SAFE"),
                b'r' => options.push("PARALLEL RESTRICTED"),
                _ => {}
            }
            if sig.strict {
                options.push("STRICT");
            }
            if sig.leakproof {
                options.push("LEAKPROOF");
            }
        }
        if !options.is_empty() {
            sql.push_str(&format!(" {}\n", options.join(" ")));
        }
        if sig.is_some_and(|s| s.atomic_targets.is_some()) {
            return Ok(Value::Text(format!(
                "{sql}BEGIN ATOMIC\n{}END\n",
                self.body
            )));
        }
        let mut tag = format!("${}$", kind.to_ascii_lowercase());
        while self.body.contains(&tag) {
            tag.insert(tag.len() - 1, 'x');
        }
        sql.push_str(&format!("AS {tag}{}{tag}\n", self.body));
        Ok(Value::Text(sql))
    }
}
