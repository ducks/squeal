use super::*;
use crate::sql::parser::CursorCommand;

// Append each tuple into a shared value buffer. A parallel offset buffer
// supports backward FETCH and variable row widths without per-row allocations.
#[derive(Default)]
struct Tuples {
    values: Vec<Value>,
    ends: Vec<usize>,
    payload: usize,
}
impl Tuples {
    fn pack(rows: Vec<Vec<Value>>) -> Self {
        let mut packed = Self::default();
        for row in rows {
            packed.payload += row.iter().map(Value::bytes).sum::<usize>();
            packed.values.extend(row);
            packed.ends.push(packed.values.len());
        }
        packed
    }
    fn get(&self, index: usize) -> Option<&[Value]> {
        let end = *self.ends.get(index)?;
        let start = if index == 0 { 0 } else { self.ends[index - 1] };
        Some(&self.values[start..end])
    }
    fn total_bytes(&self) -> usize {
        self.values.capacity() * size_of::<Value>()
            + self.ends.capacity() * size_of::<usize>()
            + self.payload
    }
    fn unused_bytes(&self) -> usize {
        (self.values.capacity() - self.values.len()) * size_of::<Value>()
            + (self.ends.capacity() - self.ends.len()) * size_of::<usize>()
    }
}

// A held portal keeps its original tuples, including across rollback. Expand only
// the fetched copy against the current descriptor when attributes were appended.
fn expand_composites(
    rows: &mut [Vec<Value>],
    output: &Output,
    generations: &[u64],
    catalog: &Catalog,
    context: EvaluationContext,
    mismatch: &str,
    warnings: &mut Vec<SqlError>,
) -> Result<(), SqlError> {
    use crate::sql::types::Type;
    let mut extra_bytes = 0usize;
    for (index, col) in output.columns.iter().enumerate() {
        let Type::Composite(oid) = col.ty else {
            continue;
        };
        let Some(desc) = catalog.enum_types().base.composites.get(&oid) else {
            continue;
        };
        for row in rows.iter_mut() {
            let Some(value) = row.get_mut(index) else {
                continue;
            };
            let Value::Record(record) = value else {
                continue;
            };
            if catalog
                .enum_types()
                .base
                .attribute_changes
                .get(&oid)
                .is_some_and(|changes| {
                    changes
                        .iter()
                        .take(record.len())
                        .any(|stamp| *stamp > generations[index])
                })
            {
                let mut diagnostic = SqlError::new(
                    "22P07",
                    "row type of datum tuple was altered after the datum's creation",
                )
                .hint("See server log for additional details.");
                if mismatch != "error"
                    && !desc
                        .get(..record.len())
                        .is_some_and(|prefix| record.matches_descriptor(prefix))
                {
                    return Err(SqlError::new(
                        "0A000",
                        "cannot decode a changed composite field type with mismatch checking relaxed",
                    ));
                }
                match mismatch {
                    "disabled" => {}
                    "warn" => {
                        diagnostic.warning = true;
                        warnings.push(diagnostic);
                    }
                    _ => return Err(diagnostic),
                }
            }
            if record.len() >= desc.len() {
                continue;
            }
            let previous = record.bytes();
            let Value::Record(old) = std::mem::replace(value, Value::Null) else {
                unreachable!()
            };
            let mut fields = old.into_fields();
            fields.extend(
                desc[fields.len()..]
                    .iter()
                    .map(|(_, ty)| (*ty, Value::Null)),
            );
            let expanded = crate::sql::record::build(fields.into_iter().map(Ok), context)?;
            extra_bytes = extra_bytes.saturating_add(expanded.bytes().saturating_sub(previous));
            if extra_bytes > 32 * 1024 * 1024 {
                return Err(SqlError::new(
                    "54000",
                    "expanded composite cursor limit exceeded",
                ));
            }
            *value = expanded;
        }
    }
    Ok(())
}

struct Cursor {
    hold: bool,
    committed: bool,
    headers: Option<(u32, usize, Vec<usize>)>,
    serial: u64,
    output: Output,
    tuples: Tuples,
    generations: Vec<u64>,
    sorted: bool,
    bytes: usize,
    // Rows are 1-based. Zero and len + 1 are the two boundaries.
    position: std::sync::Arc<Mutex<usize>>,
}

#[derive(Default)]
pub(super) struct Cursors {
    entries: BTreeMap<String, Cursor>,
    serial: u64,
}

impl Cursors {
    pub(super) fn finish(&mut self, commit: bool) {
        self.entries
            .retain(|_, c| c.hold && (commit || c.committed));
        for c in self.entries.values_mut() {
            c.committed = true;
            c.headers = None;
        }
    }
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
            .tuples
            .get(cursor.position.lock().unwrap().wrapping_sub(1))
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
        mismatch: &str,
        warnings: &mut Vec<SqlError>,
    ) -> Result<Output, SqlError> {
        let missing =
            |name: &str| SqlError::new("34000", format!("cursor \"{name}\" does not exist"));
        match command {
            CursorCommand::Declare(name, query, hold) => {
                if self.entries.contains_key(&name) {
                    return Err(SqlError::new(
                        "42P03",
                        format!("cursor \"{name}\" already exists"),
                    ));
                }
                if self.entries.len() >= 64 {
                    return Err(SqlError::new("54000", "too many cursors"));
                }
                let sorted = !query.order.is_empty();
                let plan = engine::prepare_select_with_parameters_with_context(
                    *query,
                    catalog,
                    &[],
                    context.into(),
                )?;
                let (mut output, error) = plan.execute_partial(&[], context);
                if let Some(error) = error {
                    return Err(error);
                }
                let generations = output
                    .columns
                    .iter()
                    .map(|column| match column.ty {
                        crate::sql::types::Type::Composite(id) => catalog
                            .enum_types()
                            .base
                            .attribute_changes
                            .get(&id)
                            .and_then(|v| v.iter().max())
                            .copied()
                            .unwrap_or(0),
                        _ => 0,
                    })
                    .collect::<Vec<_>>();
                let tuples = Tuples::pack(std::mem::take(&mut output.rows));
                let bytes = output.relations.bytes()
                    + output.columns.len() * 256
                    + generations.capacity() * size_of::<u64>()
                    + tuples.total_bytes();
                if bytes + self.entries.values().map(|c| c.bytes).sum::<usize>() > 32 * 1024 * 1024
                {
                    return Err(SqlError::new("54000", "cursor storage limit exceeded"));
                }
                self.serial += 1;
                self.entries.insert(
                    name,
                    Cursor {
                        hold,
                        committed: false,
                        headers: plan.cursor_headers(catalog),
                        serial: self.serial,
                        output,
                        tuples,
                        generations,
                        sorted,
                        bytes,
                        position: Default::default(),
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
                let len = cursor.tuples.ends.len();
                let mut position = cursor.position.lock().unwrap();
                let pos_before = *position;
                let pos = if !boundary {
                    *position
                } else if backward {
                    len + 1
                } else {
                    0
                };
                let (start, end) = if backward {
                    let end = pos.saturating_sub(1);
                    *position = pos.saturating_sub(count);
                    (end.saturating_sub(count), end)
                } else {
                    *position = pos.saturating_add(count).min(len + 1);
                    (pos.min(len), (*position).min(len))
                };
                let n = end - start;
                if move_only {
                    let moved = if boundary && *position == pos_before {
                        0
                    } else {
                        n
                    };
                    return Ok(Output::command(format!("MOVE {moved}")));
                }
                let mut rows = (start..end)
                    .map(|index| cursor.tuples.get(index).expect("bounded fetch").to_vec())
                    .collect::<Vec<_>>();
                if let Some((oid, tid, fields)) = &cursor.headers {
                    catalog.refresh_cids(*oid, *tid, fields, &mut rows)
                }
                expand_composites(
                    &mut rows,
                    output,
                    &cursor.generations,
                    catalog,
                    context,
                    mismatch,
                    warnings,
                )?;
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

use crate::sql::{Value, parser::portal::Block, types::EvaluationContext};
use std::collections::BTreeSet;
use std::sync::Mutex;

#[derive(Default)]
struct State {
    positions: BTreeMap<String, (std::sync::Arc<Mutex<usize>>, usize)>,
    names: BTreeSet<String>,
    held: BTreeSet<String>,
    active: BTreeSet<String>,
    pending: Cursors,
}

// A statement sees both completed cursors and the portals being initialized.
// The mutex is released while running the inner SELECT, which can call back.
pub(crate) struct Frame<'a> {
    catalog: &'a Catalog,
    state: Mutex<State>,
}
impl std::fmt::Debug for Frame<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("cursor frame")
    }
}
impl<'a> Frame<'a> {
    pub(super) fn new(catalog: &'a Catalog, cursors: &Cursors, active: Option<&str>) -> Self {
        let state = State {
            positions: cursors
                .entries
                .iter()
                .map(|(n, c)| (n.clone(), (c.position.clone(), c.tuples.ends.len())))
                .collect(),
            held: cursors
                .entries
                .iter()
                .filter(|(_, c)| c.hold)
                .map(|(name, _)| name.clone())
                .collect(),
            names: cursors.entries.keys().cloned().collect(),
            active: active.into_iter().map(str::to_owned).collect(),
            ..Default::default()
        };
        Self {
            catalog,
            state: Mutex::new(state),
        }
    }
    // SPI fetch happens before XML conversion. Position changes on an existing
    // portal survive statement errors, unlike newly opened or closed portals.
    pub(in crate::sql) fn fetch_for_mapping(&self, name: &str, count: i64) -> Result<(), SqlError> {
        let state = self.state.lock().unwrap();
        let missing = || SqlError::new("34000", format!("cursor \"{name}\" does not exist"));
        if !state.names.contains(name) {
            return Err(missing());
        }
        let (position, len) = state.positions.get(name).ok_or_else(missing)?;
        let mut pos = position.lock().unwrap();
        *pos = pos.saturating_add_signed(count as isize).min(len + 1);
        Ok(())
    }
    pub(in crate::sql) fn rows(&self) -> Vec<Vec<Value>> {
        let state = self.state.lock().unwrap();
        state
            .names
            .union(&state.active)
            .map(|name| {
                vec![
                    Value::Text(name.clone()),
                    Value::Bool(state.held.contains(name)),
                    Value::Bool(false),
                    Value::Bool(true),
                ]
            })
            .collect()
    }
    pub(in crate::sql) fn close(&self, name: Option<String>) -> Result<(), SqlError> {
        let mut state = self.state.lock().unwrap();
        if let Some(name) = name {
            if state.active.contains(&name) {
                return Err(SqlError::new(
                    "24000",
                    format!("cannot drop portal \"{name}\" while it is being set up"),
                ));
            }
            if !state.names.remove(&name) {
                return Err(SqlError::new(
                    "34000",
                    format!("cursor \"{name}\" does not exist"),
                ));
            }
            state.pending.entries.remove(&name);
        } else {
            state.names.clear();
            state.pending.entries.clear();
        }
        Ok(())
    }
    pub(in crate::sql) fn open(
        &self,
        block: &Block,
        context: EvaluationContext,
    ) -> Result<(), SqlError> {
        let name = block.name.clone();
        {
            let mut state = self.state.lock().unwrap();
            if state.active.len() > 1
                || state.names.len() >= 64
                || name.len() > 63
                || name.is_empty()
            {
                return Err(SqlError::new("54000", "cursor setup limit exceeded"));
            }
            if state.names.contains(&name) || !state.active.insert(name.clone()) {
                return Err(SqlError::new(
                    "42P03",
                    format!("cursor \"{name}\" already exists"),
                ));
            }
        }
        let mut staged = Cursors::default();
        staged.run(
            CursorCommand::Declare(name.clone(), block.query.clone(), false),
            self.catalog,
            context,
            "error",
            &mut Vec::new(),
        )?;
        if let Some(fmt) = &block.notice {
            let result = staged.run(
                CursorCommand::Fetch {
                    name: name.clone(),
                    count: 1,
                    boundary: false,
                    backward: false,
                    move_only: false,
                },
                self.catalog,
                context,
                "error",
                &mut Vec::new(),
            )?;
            let text = match result.rows.first().and_then(|r| r.first()) {
                Some(Value::Integer(n)) => n.to_string(),
                None | Some(Value::Null) => "<NULL>".into(),
                _ => {
                    return Err(SqlError::new(
                        "0A000",
                        "unsupported cursor fetch destination",
                    ));
                }
            };
            context
                .txid
                .ok_or_else(|| SqlError::new("0A000", "cursor requires a transaction"))?
                .notice(&fmt.replacen('%', &text, 1))?;
        }
        let mut state = self.state.lock().unwrap();
        state.active.remove(&name);
        state.names.insert(name);
        state.positions.extend(
            staged
                .entries
                .iter()
                .map(|(n, c)| (n.clone(), (c.position.clone(), c.tuples.ends.len()))),
        );
        state.pending.entries.extend(staged.entries);
        Ok(())
    }
    pub(super) fn finish(self, cursors: &mut Cursors) -> Result<(), SqlError> {
        let state = self.state.into_inner().unwrap();
        if state
            .pending
            .entries
            .values()
            .chain(cursors.entries.values())
            .map(|c| c.bytes)
            .sum::<usize>()
            > 32 * 1024 * 1024
        {
            return Err(SqlError::new("54000", "cursor storage limit exceeded"));
        }
        cursors.entries.retain(|name, _| state.names.contains(name));
        for (name, mut cursor) in state.pending.entries {
            cursors.serial += 1;
            cursor.serial = cursors.serial;
            cursors.entries.insert(name, cursor);
        }
        Ok(())
    }
}

impl Cursors {
    pub(super) fn memory_rows(
        &self,
        prepared: &BTreeMap<String, sql_prepare::Entry>,
        currvals: &BTreeMap<u64, i64>,
    ) -> Vec<Vec<Value>> {
        use crate::sql::array::{Array, Dimension, Element};
        let mut rows = Vec::new();
        let mut add =
            |name: &str, kind: &str, path: &[i64], total: usize, blocks: usize, free: usize| {
                rows.push(vec![
                    Value::Text(name.into()),
                    Value::Null,
                    Value::Text(kind.into()),
                    Value::Integer(path.len() as i64),
                    Value::Array(Box::new(Array {
                        element: Element::Int4,
                        dimensions: vec![Dimension {
                            length: path.len(),
                            lower: 1,
                        }],
                        values: path.iter().copied().map(Value::Integer).collect(),
                    })),
                    Value::Integer(total as i64),
                    Value::Integer(blocks as i64),
                    Value::Integer(free as i64),
                    Value::Integer(0),
                    Value::Integer((total - free) as i64),
                ]);
            };
        // Session and cache counters account for inline storage. Heap allocations
        // owned by plan internals and B-tree node overhead are not included.
        add(
            "TopMemoryContext",
            "AllocSet",
            &[1],
            size_of::<Session>(),
            1,
            0,
        );
        add(
            "CacheMemoryContext",
            "AllocSet",
            &[1, 2],
            size_of_val(prepared) + size_of_val(currvals),
            1,
            0,
        );
        let plans = prepared
            .keys()
            .map(|name| name.capacity() + size_of::<(String, sql_prepare::Entry)>())
            .sum::<usize>();
        add(
            "Prepared statements",
            "AllocSet",
            &[1, 2, 3],
            plans,
            prepared.len(),
            0,
        );
        add(
            "Sequence cache",
            "AllocSet",
            &[1, 2, 4],
            currvals.len() * size_of::<(u64, i64)>(),
            currvals.len(),
            0,
        );
        for (i, cursor) in self.entries.values().enumerate() {
            let tuples = &cursor.tuples;
            let blocks =
                usize::from(tuples.values.capacity() > 0) + usize::from(tuples.ends.capacity() > 0);
            add(
                if cursor.sorted {
                    "Caller tuples"
                } else {
                    "Portal tuples"
                },
                "Bump",
                &[1, i as i64 + 5],
                tuples.total_bytes(),
                blocks,
                tuples.unused_bytes(),
            );
        }
        rows
    }
}
