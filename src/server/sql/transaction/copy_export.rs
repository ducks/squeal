use super::{Output, Ownership, Session, SqlError, Statement, parser};
use crate::sql::{EvaluationContext, copy_input::MAX_BYTES};

type Export = (String, Vec<u8>, Output);

impl Session {
    pub async fn copy_export(&mut self, sql: &str) -> Option<Result<Export, SqlError>> {
        let path = self.evaluation_context().search_path;
        let parsed = parser::copy_export(sql, None, path)?;
        Some(self.export_query(sql, parsed).await)
    }

    async fn export_query(
        &mut self,
        sql: &str,
        parsed: Result<parser::Export, SqlError>,
    ) -> Result<Export, SqlError> {
        if matches!(self.ownership, Ownership::Implicit(_)) {
            return Err(SqlError::new(
                "0A000",
                "simple Query during an unsynchronized extended cycle is not supported",
            ));
        }
        self.notices.clear();
        let export = match parsed {
            Ok(export) => export,
            Err(error) => {
                let registry = self.enum_registry().await?;
                parser::copy_export(sql, Some(&registry), self.evaluation_context().search_path)
                    .ok_or(error)??
            }
        };
        let encoding = crate::sql::Settings::encoding_name(
            export.encoding.as_deref().unwrap_or(self.client_encoding()),
        )
        .ok_or_else(|| SqlError::new("0A000", "unsupported COPY output encoding"))?;
        let (output, _) = self
            .execute_statement(Statement::Select(export.select))
            .await?;
        let data = csv(&output, self.command_context())?;
        let data = if crate::sql::encoding::utf8(encoding) {
            data
        } else {
            let text = std::str::from_utf8(&data)
                .map_err(|_| SqlError::new("22021", "invalid UTF8 in COPY output"))?;
            let bytes = crate::sql::encoding::encode(text, encoding)?;
            if bytes.len() > MAX_BYTES {
                return Err(SqlError::new("54000", "COPY output exceeds 8 MiB limit"));
            }
            bytes
        };
        Ok((
            export.path,
            data,
            Output::command(format!("COPY {}", output.rows.len())),
        ))
    }
}

fn csv(output: &Output, context: EvaluationContext) -> Result<Vec<u8>, SqlError> {
    let mut data = Vec::new();
    let context = context.with_relations(&output.relations);
    for row in &output.rows {
        for (index, value) in row.iter().enumerate() {
            if index != 0 {
                append(&mut data, b",")?;
            }
            let Some(text) = value.wire_with_context(context) else {
                continue;
            };
            field(&mut data, &text, row.len() == 1)?;
        }
        append(&mut data, b"\n")?;
    }
    Ok(data)
}

fn append(data: &mut Vec<u8>, bytes: &[u8]) -> Result<(), SqlError> {
    if bytes.len() > MAX_BYTES.saturating_sub(data.len()) {
        return Err(SqlError::new("54000", "COPY output exceeds 8 MiB limit"));
    }
    data.extend_from_slice(bytes);
    Ok(())
}

fn field(data: &mut Vec<u8>, text: &str, single: bool) -> Result<(), SqlError> {
    let quote =
        text.is_empty() || (single && text == r"\.") || text.contains([',', '"', '\n', '\r']);
    if !quote {
        return append(data, text.as_bytes());
    }
    append(data, b"\"")?;
    for part in text.split_inclusive('"') {
        append(data, part.as_bytes())?;
        if part.ends_with('"') {
            append(data, b"\"")?;
        }
    }
    append(data, b"\"")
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

    #[tokio::test]
    async fn copy_export_escapes_csv_and_reports_rows() {
        let mut session = session();
        let sql = r#"/* copy */ COPY (SELECT E'\u3042', '', NULL, 'a,b', 'a"b"', E'x\ny', E'z\r', '\.') TO '/data/a''b.csv' WITH (FORMAT csv, ENCODING 'UTF8');"#;
        let (path, bytes, command) = session.copy_export(sql).await.unwrap().unwrap();
        assert_eq!(path, "/data/a'b.csv");
        assert_eq!(
            bytes,
            "あ,\"\",,\"a,b\",\"a\"\"b\"\"\",\"x\ny\",\"z\r\",\\.\n".as_bytes()
        );
        assert_eq!(command.tag, "COPY 1");
        assert!(command.columns.is_empty() && command.rows.is_empty());
        let (_, bytes, _) = session
            .copy_export(r"COPY (SELECT '\.') TO '/data/one' WITH (FORMAT csv)")
            .await
            .unwrap()
            .unwrap();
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
        let (_, bytes, command) = session.copy_export(sql).await.unwrap().unwrap();
        assert_eq!(bytes, b"1\n3\n");
        assert_eq!(command.tag, "COPY 2");
        session.query("ROLLBACK").await.unwrap();
        let (_, bytes, command) = session.copy_export(sql).await.unwrap().unwrap();
        assert!(bytes.is_empty());
        assert_eq!(command.tag, "COPY 0");
        assert!(session.copy_export("COPY data FROM STDIN").await.is_none());
        assert!(session.copy_export("SELECT 1").await.is_none());
        for invalid in [
            "COPY (SELECT n FROM absent) TO '/data/n' WITH (FORMAT csv)",
            "COPY (SELECT 1) TO STDOUT WITH (FORMAT csv)",
            "COPY (SELECT 1) TO '/data/n' WITH (FORMAT text)",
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
        assert_eq!(field(&mut data, "\"", true).unwrap_err().code, "54000");
        assert_eq!(data.len(), MAX_BYTES);
    }
}
