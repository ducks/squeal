use super::*;
use crate::sql::parser::CursorCommand;

struct Cursor {
    headers: Option<(u32, usize, Vec<usize>)>,
    serial: u64,
    output: Output,
    bytes: usize,
    // Rows are 1-based. Zero and len + 1 are the two boundaries.
    position: usize,
}

#[derive(Default)]
pub(super) struct Cursors {
    entries: BTreeMap<String, Cursor>,
    serial: u64,
}

impl Cursors {
    pub(super) fn current(&self, name: &str) -> Result<(u32, u32, u16), SqlError> {
        let cursor = self
            .entries
            .get(name)
            .ok_or_else(|| SqlError::new("34000", format!("cursor \"{name}\" does not exist")))?;
        let Some((oid, slot, _)) = &cursor.headers else {
            return Err(SqlError::new(
                "24000",
                format!("cursor \"{name}\" is not a simply updatable scan"),
            ));
        };
        let Some(crate::sql::types::Value::Tid(b, o)) = cursor
            .output
            .rows
            .get(cursor.position.wrapping_sub(1))
            .and_then(|r| r.get(*slot))
        else {
            return Err(SqlError::new(
                "24000",
                format!("cursor \"{name}\" is not positioned on a row"),
            ));
        };
        Ok((*oid, *b, *o))
    }
    pub(super) fn mark(&self) -> u64 {
        self.serial
    }
    pub(super) fn rollback(&mut self, mark: u64) {
        // PostgreSQL keeps movement and CLOSE on pre-existing cursors.
        self.entries.retain(|_, c| c.serial <= mark);
    }

    pub(super) fn run(
        &mut self,
        command: CursorCommand,
        catalog: &Catalog,
        context: super::super::types::EvaluationContext,
    ) -> Result<Output, SqlError> {
        let missing =
            |name: &str| SqlError::new("34000", format!("cursor \"{name}\" does not exist"));
        match command {
            CursorCommand::Declare(name, query) => {
                if self.entries.contains_key(&name) {
                    return Err(SqlError::new(
                        "42P03",
                        format!("cursor \"{name}\" already exists"),
                    ));
                }
                if self.entries.len() >= 64 {
                    return Err(SqlError::new("54000", "too many cursors"));
                }
                let plan = engine::prepare_select_with_parameters_with_context(
                    *query,
                    catalog,
                    &[],
                    context.into(),
                )?;
                let (output, error) = plan.execute_partial(&[], context);
                if let Some(error) = error {
                    return Err(error);
                }
                let bytes = output.relations.bytes()
                    + output.columns.len() * 256
                    + output
                        .rows
                        .iter()
                        .map(|r| {
                            24 + r
                                .iter()
                                .map(|v| std::mem::size_of_val(v) + v.bytes())
                                .sum::<usize>()
                        })
                        .sum::<usize>();
                if bytes + self.entries.values().map(|c| c.bytes).sum::<usize>() > 32 * 1024 * 1024
                {
                    return Err(SqlError::new("54000", "cursor storage limit exceeded"));
                }
                self.serial += 1;
                self.entries.insert(
                    name,
                    Cursor {
                        headers: plan.cursor_headers(catalog),
                        serial: self.serial,
                        output,
                        bytes,
                        position: 0,
                    },
                );
                Ok(Output::command("DECLARE CURSOR"))
            }
            CursorCommand::Fetch {
                name,
                count,
                boundary,
                backward,
                move_only,
            } => {
                let cursor = self.entries.get_mut(&name).ok_or_else(|| missing(&name))?;
                let output = &cursor.output;
                let len = output.rows.len();
                let pos_before = cursor.position;
                let pos = if !boundary {
                    cursor.position
                } else if backward {
                    len + 1
                } else {
                    0
                };
                let (start, end) = if backward {
                    let end = pos.saturating_sub(1);
                    cursor.position = pos.saturating_sub(count);
                    (end.saturating_sub(count), end)
                } else {
                    cursor.position = pos.saturating_add(count).min(len + 1);
                    (pos.min(len), cursor.position.min(len))
                };
                let n = end - start;
                if move_only {
                    let moved = if boundary && cursor.position == pos_before {
                        0
                    } else {
                        n
                    };
                    return Ok(Output::command(format!("MOVE {moved}")));
                }
                let mut rows = output.rows[start..end].to_vec();
                if let Some((oid, tid, fields)) = &cursor.headers {
                    catalog.refresh_cids(*oid, *tid, fields, &mut rows)
                }
                if backward {
                    rows.reverse();
                }
                Ok(Output {
                    is_query: true,
                    relations: output.relations.clone(),
                    columns: output.columns.clone(),
                    rows,
                    tag: format!("FETCH {n}"),
                })
            }
            CursorCommand::Close(name) => {
                if let Some(name) = name {
                    self.entries.remove(&name).ok_or_else(|| missing(&name))?;
                } else {
                    self.entries.clear();
                    return Ok(Output::command("CLOSE CURSOR ALL"));
                }
                Ok(Output::command("CLOSE CURSOR"))
            }
        }
    }
}
