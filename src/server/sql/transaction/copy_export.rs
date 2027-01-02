use super::{Output, Ownership, Session, SqlError, Statement, parser};
use crate::sql::{EvaluationContext, copy_input::MAX_BYTES};

pub struct Export {
    pub path: Option<String>,
    output: Output,
    context: EvaluationContext<'static>,
    encoding: &'static str,
    binary: bool,
    csv: bool,
    csv_options: parser::CsvOptions,
    header: bool,
    columns: Vec<usize>,
    force: Vec<bool>,
    next: usize,
    failure: Option<SqlError>,
    notice_counts: Vec<usize>,
    sent: usize,
}

impl Session {
    pub async fn copy_export(&mut self, sql: &str) -> Option<Result<Export, SqlError>> {
        let path = self.evaluation_context().search_path;
        let parsed = parser::copy_export(sql, None, path, self.legacy_strings())?;
        if self.switched_role().is_some() {
            self.fail();
            return Some(Err(super::temporary::outside_role_scope()));
        }
        self.arm_statement();
        Some(self.export_query(sql, parsed).await)
    }

    async fn export_query(
        &mut self,
        sql: &str,
        parsed: Result<parser::Export, SqlError>,
    ) -> Result<Export, SqlError> {
        if !self.simple_batch && matches!(self.ownership, Ownership::Implicit(_)) {
            return Err(Self::unsynchronized_query());
        }
        self.notices.clear();
        let mut export = match parsed {
            Ok(export) => export,
            Err(error) => {
                let registry = self.enum_registry().await?;
                parser::copy_export(
                    sql,
                    Some(&registry),
                    self.evaluation_context().search_path,
                    self.legacy_strings(),
                )
                .ok_or(error)??
            }
        };
        let encoding = crate::sql::Settings::encoding_name(
            export.encoding.as_deref().unwrap_or(self.client_encoding()),
        )
        .ok_or_else(|| SqlError::new("0A000", "unsupported COPY output encoding"))?;
        // Keep one transaction and its catalog lock through the last frame.
        self.start_extended_command().await?;
        if let Some(table) = export.table.as_ref().filter(|t| !self.is_temporary(t)) {
            let path = self.settings.search_path().to_owned();
            let search_path = self.evaluation_context().search_path;
            self.prepare_extended(|catalog| {
                catalog.scope_statement(&mut export.statement, &path)?;
                let Statement::Select(query) = &export.statement else {
                    unreachable!()
                };
                let [parser::Source::Only(resolved, _)] = query.sources.as_slice() else {
                    return Err(SqlError::new("0A000", "unsupported COPY source"));
                };
                if search_path.public_visible(resolved.schema.as_deref()) {
                    catalog.check_copy_source(&resolved.name, &table.name)?;
                }
                Ok(())
            })
            .await?;
        }
        let mut failure = None;
        let constant = match &export.statement {
            Statement::Select(query) => query.sources.is_empty() && query.unions.is_empty(),
            write => {
                let path = self.evaluation_context().search_path;
                let (relation, returning) = match write {
                    Statement::Insert(name, _, _, columns, _, _)
                    | Statement::InsertSelect(name, _, _, columns, _) => {
                        (name, !columns.is_empty())
                    }
                    Statement::Mutation(name, _, _, scope, _) => {
                        (name, !scope.returning.is_empty())
                    }
                    _ => return Err(SqlError::new("0A000", "unsupported COPY query")),
                };
                if self.is_temporary(relation) {
                    self.local_catalog()
                        .ok_or_else(|| SqlError::new("42P01", "unknown temporary relation"))?
                        .check_copy_rules(write, returning, path)?;
                } else {
                    self.prepare_extended(|catalog| {
                        catalog.check_copy_rules(write, returning, path)
                    })
                    .await?;
                }
                if !returning {
                    return Err(SqlError::new(
                        "0A000",
                        "COPY query must have a RETURNING clause",
                    ));
                }
                false
            }
        };
        let capture = export.path.is_none() && !matches!(export.statement, Statement::Select(_));
        if capture {
            if let Ownership::Implicit(tx) | Ownership::Explicit(tx) = &self.ownership {
                tx.identity.start_copy_rows();
            }
        }
        let result = self
            .execute_statement_partial(export.statement, &mut failure)
            .await;
        let notice_counts = match &self.ownership {
            Ownership::Implicit(tx) | Ownership::Explicit(tx) if capture => {
                tx.identity.finish_copy_rows()
            }
            _ => Vec::new(),
        };
        let (output, _) = result?;
        if constant && output.rows.is_empty() {
            if let Some(error) = failure.take() {
                return Err(error);
            }
        }
        let indices = |names: Vec<String>| -> Result<Vec<usize>, SqlError> {
            let mut seen = vec![false; output.columns.len()];
            let mut result = Vec::new();
            for name in names {
                let index = output
                    .columns
                    .iter()
                    .position(|c| c.name == name)
                    .ok_or_else(|| {
                        let relation = export
                            .table
                            .as_ref()
                            .map(|t| format!(" of relation \"{}\"", t.name))
                            .unwrap_or_default();
                        SqlError::new(
                            "42703",
                            format!("column \"{name}\"{relation} does not exist"),
                        )
                    })?;
                if seen[index] {
                    return Err(SqlError::new(
                        "42701",
                        format!("column \"{name}\" specified more than once"),
                    ));
                }
                seen[index] = true;
                result.push(index);
            }
            Ok(result)
        };
        let columns: Vec<_> = match export.columns {
            None => (0..output.columns.len()).collect(),
            Some(names) => indices(names)?,
        };
        let mut force = vec![false; output.columns.len()];
        match export.options.quote {
            Some(parser::ForceQuote::All) => force.fill(true),
            Some(parser::ForceQuote::Names(names)) => {
                for index in indices(names)? {
                    if !columns.contains(&index) {
                        return Err(SqlError::new(
                            "42P10",
                            format!(
                                "FORCE_QUOTE column \"{}\" not referenced by COPY",
                                output.columns[index].name
                            ),
                        ));
                    }
                    force[index] = true;
                }
            }
            None => {}
        }
        Ok(Export {
            path: export.path,
            output,
            context: self.command_context(),
            encoding,
            binary: export.binary,
            csv: export.csv,
            csv_options: export.options.csv,
            header: export.options.header.unwrap_or(false),
            columns,
            force,
            next: 0,
            failure,
            notice_counts,
            sent: 0,
        })
    }
}

impl Export {
    pub fn before_row(&mut self, session: &mut Session) -> Vec<SqlError> {
        if self.header {
            return Vec::new();
        }
        let Some(&end) = self.notice_counts.get(self.next) else {
            return Vec::new();
        };
        let count = (end - self.sent).min(session.notices.len());
        self.sent = end;
        session.notices.drain(..count).collect()
    }

    pub fn width(&self) -> usize {
        self.columns.len()
    }

    pub fn command(&self) -> Output {
        Output::command(format!("COPY {}", self.next))
    }

    pub fn file_data(&mut self) -> Result<Vec<u8>, SqlError> {
        let mut data = Vec::new();
        if self.binary {
            append(&mut data, b"PGCOPY\n\xff\r\n\0\0\0\0\0\0\0\0\0")?;
            let width = i16::try_from(self.width())
                .map_err(|_| SqlError::new("54000", "too many COPY columns"))?;
            for row in &self.output.rows {
                self.context.check_timeout()?;
                append(&mut data, &width.to_be_bytes())?;
                for &i in &self.columns {
                    binary_field(&mut data, self.output.columns[i].ty, &row[i])?;
                }
                self.next += 1;
            }
            if let Some(error) = self.failure.take() {
                return Err(error);
            }
            append(&mut data, &(-1i16).to_be_bytes())?;
            return Ok(data);
        }
        while let Some(frame) = self.next_frame()? {
            append(&mut data, &frame)?;
        }
        Ok(data)
    }

    // PostgreSQL sends one CopyData per record, including the optional header.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, SqlError> {
        self.context.check_timeout()?;
        let header = std::mem::take(&mut self.header);
        if !header && self.next == self.output.rows.len() {
            return self.failure.take().map_or(Ok(None), Err);
        }
        let mut data = Vec::new();
        let context = self.context.with_relations(&self.output.relations);
        for (position, &i) in self.columns.iter().enumerate() {
            let column = &self.output.columns[i];
            if position > 0 {
                append(&mut data, if self.csv { b"," } else { b"\t" })?;
            }
            let value = if header {
                Some(column.name.clone())
            } else {
                self.output.rows[self.next][i].wire_with_context(context)
            };
            match value {
                None if self.csv => (),
                None => append(&mut data, b"\\N")?,
                Some(s) if self.csv => field(
                    &mut data,
                    &s,
                    self.width() == 1,
                    !header && self.force[i],
                    self.csv_options,
                )?,
                Some(s) => text_field(&mut data, &s)?,
            }
        }
        append(&mut data, b"\n")?;
        if !header {
            self.next += 1;
        }
        if !crate::sql::encoding::utf8(self.encoding) {
            let text = std::str::from_utf8(&data)
                .map_err(|_| SqlError::new("22021", "invalid UTF8 in COPY output"))?;
            data = crate::sql::encoding::encode(text, self.encoding)?;
            if data.len() > MAX_BYTES {
                return Err(SqlError::new("54000", "COPY output exceeds 8 MiB limit"));
            }
        }
        Ok(Some(data))
    }
}

fn binary_field(
    data: &mut Vec<u8>,
    ty: crate::sql::Type,
    value: &crate::sql::Value,
) -> Result<(), SqlError> {
    use crate::sql::{Type, Value, discovery::Kind, geometry};
    let field = |data: &mut Vec<u8>, bytes: &[u8]| {
        let len = i32::try_from(bytes.len())
            .map_err(|_| SqlError::new("54000", "COPY field too long"))?;
        append(data, &len.to_be_bytes())?;
        append(data, bytes)
    };
    match (ty, value) {
        (_, Value::Null) => append(data, &(-1i32).to_be_bytes()),
        (Type::Bool, Value::Bool(v)) => field(data, &[u8::from(*v)]),
        (Type::Int2, Value::Integer(v)) => field(data, &(*v as i16).to_be_bytes()),
        (Type::Int4, Value::Integer(v)) => field(data, &(*v as i32).to_be_bytes()),
        (Type::Int8, Value::Integer(v)) => field(data, &v.to_be_bytes()),
        (Type::Float4, Value::Float4(v)) => field(data, &v.bits().to_be_bytes()),
        (Type::Float8, Value::Float8(v)) => field(data, &v.bits().to_be_bytes()),
        (Type::Text | Type::Varchar(_) | Type::Name, Value::Text(v)) => field(data, v.as_bytes()),
        (_, Value::Scalar(Kind::Point, text)) => {
            let [x, y] = geometry::point_coordinates(text)?;
            append(data, &16i32.to_be_bytes())?;
            append(data, &x.bits().to_be_bytes())?;
            append(data, &y.bits().to_be_bytes())
        }
        _ => Err(SqlError::new("0A000", "unsupported binary COPY type")),
    }
}

fn text_field(data: &mut Vec<u8>, text: &str) -> Result<(), SqlError> {
    let mut start = 0;
    for (i, byte) in text.bytes().enumerate() {
        let escape = match byte {
            b'\\' => b"\\\\",
            8 => b"\\b",
            12 => b"\\f",
            b'\n' => b"\\n",
            b'\r' => b"\\r",
            b'\t' => b"\\t",
            11 => b"\\v",
            _ => continue,
        };
        append(data, &text.as_bytes()[start..i])?;
        append(data, escape)?;
        start = i + 1;
    }
    append(data, &text.as_bytes()[start..])
}

fn append(data: &mut Vec<u8>, bytes: &[u8]) -> Result<(), SqlError> {
    if bytes.len() > MAX_BYTES.saturating_sub(data.len()) {
        return Err(SqlError::new("54000", "COPY output exceeds 8 MiB limit"));
    }
    data.extend_from_slice(bytes);
    Ok(())
}

fn field(
    data: &mut Vec<u8>,
    text: &str,
    single: bool,
    force: bool,
    csv: parser::CsvOptions,
) -> Result<(), SqlError> {
    let quote = force
        || text.is_empty()
        || (single && text == r"\.")
        || text.contains([',', char::from(csv.quote), '\n', '\r']);
    if !quote {
        return append(data, text.as_bytes());
    }
    append(data, &[csv.quote])?;
    let mut start = 0;
    for (i, byte) in text.bytes().enumerate() {
        if byte == csv.quote || byte == csv.escape {
            append(data, &text.as_bytes()[start..i])?;
            append(data, &[csv.escape])?;
            start = i;
        }
    }
    append(data, &text.as_bytes()[start..])?;
    append(data, &[csv.quote])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::Database;
    use std::sync::Arc;
    use tokio::sync::Mutex;

    fn session() -> Session {
        Session::new(Arc::new(Mutex::new(Database::memory())))
    }

    async fn file(session: &mut Session, sql: &str) -> (String, Vec<u8>, Output) {
        let mut export = session.copy_export(sql).await.unwrap().unwrap();
        let bytes = export.file_data().unwrap();
        session.finish_statement();
        session.sync().await.unwrap();
        (export.path.take().unwrap(), bytes, export.command())
    }

    #[tokio::test]
    async fn copy_export_escapes_csv_and_reports_rows() {
        let mut session = session();
        let sql = r#"/* copy */ COPY (SELECT E'\u3042', '', NULL, 'a,b', 'a"b"', E'x\ny', E'z\r', '\.') TO '/data/a''b.csv' WITH (FORMAT csv, ENCODING 'UTF8');"#;
        let (path, bytes, command) = file(&mut session, sql).await;
        assert_eq!(path, "/data/a'b.csv");
        assert_eq!(
            bytes,
            "あ,\"\",,\"a,b\",\"a\"\"b\"\"\",\"x\ny\",\"z\r\",\\.\n".as_bytes()
        );
        assert_eq!(command.tag, "COPY 1");
        assert!(command.columns.is_empty() && command.rows.is_empty());
        let (_, bytes, _) = file(
            &mut session,
            r"COPY (SELECT '\.') TO '/data/one' WITH (FORMAT csv)",
        )
        .await;
        assert_eq!(bytes, b"\"\\.\"\n");
    }

    #[tokio::test]
    async fn copy_export_reads_transaction_and_propagates_errors() {
        let mut session = session();
        session.query("CREATE TABLE data (n int)").await.unwrap();
        session.query("BEGIN").await.unwrap();
        session
            .query("INSERT INTO data VALUES (3),(1)")
            .await
            .unwrap();
        let sql = "COPY (SELECT n FROM data ORDER BY n) TO '/data/n' WITH (FORMAT csv)";
        let (_, bytes, command) = file(&mut session, sql).await;
        assert_eq!(bytes, b"1\n3\n");
        assert_eq!(command.tag, "COPY 2");
        session.query("ROLLBACK").await.unwrap();
        let (_, bytes, command) = file(&mut session, sql).await;
        assert!(bytes.is_empty());
        assert_eq!(command.tag, "COPY 0");
        assert!(session.copy_export("COPY data FROM STDIN").await.is_none());
        assert!(session.copy_export("SELECT 1").await.is_none());
        for invalid in [
            "COPY (SELECT n FROM absent) TO '/data/n' WITH (FORMAT csv)",
            "COPY (SELECT 1) TO STDOUT WITH (FORMAT binary)",
            "COPY (SELECT 1) TO '/data/n' WITH (FORMAT text, QUOTE '!')",
            "COPY (SELECT 1) TO '/data/n' WITH (FORMAT csv, ENCODING 'UTF16')",
            "COPY (SELECT 1) TO '/data/n' WITH (FORMAT csv); DELETE FROM data",
        ] {
            assert!(
                session.copy_export(invalid).await.unwrap().is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn copy_export_bounds_escape_expansion() {
        let mut data = vec![0; MAX_BYTES - 3];
        assert_eq!(
            field(&mut data, "\"", true, false, parser::CsvOptions::default())
                .unwrap_err()
                .code,
            "54000"
        );
        assert_eq!(data.len(), MAX_BYTES);
    }
}
