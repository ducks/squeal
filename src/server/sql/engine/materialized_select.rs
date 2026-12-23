use super::*;

pub(super) type Row = (Vec<Value>, Vec<Value>, Option<Vec<Value>>);

pub(super) struct Rows<'a> {
    pub(super) relations: super::super::regclass::RelationNames,
    pub(super) projections: &'a [Bound],
    pub(super) parameters: &'a [Value],
    pub(super) context: EvaluationContext<'a>,
    pub(super) deferred: Vec<bool>,
    pub(super) input: std::vec::IntoIter<Row>,
    pub(super) position: usize,
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) bytes: usize,
    pub(super) failure: Option<SqlError>,
}

impl Rows<'_> {
    pub(super) fn next(&mut self) -> Result<Option<Vec<Value>>> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        let result = self.advance();
        if let Err(error) = &result {
            self.failure = Some(error.clone());
        }
        result
    }

    fn advance(&mut self) -> Result<Option<Vec<Value>>> {
        let context = self.context.with_relations(&self.relations);
        while self.position < self.end {
            let Some((mut row, _, source)) = self.input.next() else {
                return Ok(None);
            };
            let position = self.position;
            self.position += 1;
            if let Some(source) = source {
                for (index, expression) in self.projections.iter().enumerate() {
                    if self.deferred[index] {
                        let value = bind::evaluate(expression, &source, self.parameters, context)?;
                        self.bytes = self
                            .bytes
                            .checked_sub(Value::Null.bytes())
                            .and_then(|bytes| bytes.checked_add(value.bytes()))
                            .filter(|bytes| *bytes <= MAX_BYTES)
                            .ok_or_else(|| limit("query result memory limit exceeded"))?;
                        row[index] = value;
                    }
                }
            }
            // OFFSET consumes deferred expressions; LIMIT stops at the end of its page.
            if position >= self.start {
                return Ok(Some(row));
            }
        }
        Ok(None)
    }
}
