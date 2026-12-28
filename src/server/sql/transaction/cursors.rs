use super::*;
use crate::sql::parser::CursorCommand;

#[derive(Default)]
pub(super) struct Cursors {
    entries: BTreeMap<String, (u64, Output, usize)>,
    serial: u64,
}

impl Cursors {
    pub(super) fn mark(&self) -> u64 {
        self.serial
    }
    pub(super) fn rollback(&mut self, mark: u64) {
        // PostgreSQL keeps movement and CLOSE on pre-existing cursors.
        self.entries.retain(|_, (serial, _, _)| *serial <= mark);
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
                if bytes + self.entries.values().map(|(_, _, n)| n).sum::<usize>()
                    > 32 * 1024 * 1024
                {
                    return Err(SqlError::new("54000", "cursor storage limit exceeded"));
                }
                self.serial += 1;
                self.entries.insert(name, (self.serial, output, bytes));
                Ok(Output::command("DECLARE CURSOR"))
            }
            CursorCommand::Fetch(name, count) => {
                let (_, output, _) = self.entries.get_mut(&name).ok_or_else(|| missing(&name))?;
                let n = count.min(output.rows.len());
                Ok(Output {
                    is_query: true,
                    relations: output.relations.clone(),
                    columns: output.columns.clone(),
                    rows: output.rows.drain(..n).collect(),
                    tag: format!("FETCH {n}"),
                })
            }
            CursorCommand::Close(name) => {
                if let Some(name) = name {
                    self.entries.remove(&name).ok_or_else(|| missing(&name))?;
                } else {
                    self.entries.clear();
                }
                Ok(Output::command("CLOSE CURSOR"))
            }
        }
    }
}
