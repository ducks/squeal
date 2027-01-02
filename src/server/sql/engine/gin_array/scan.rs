use super::*;

impl Definition {
    fn probe<'a>(&self, term: &'a Bound) -> Option<(usize, bool, &'a [Value])> {
        if self.hash || self.class.is_some() || self.equality.is_some() {
            return None;
        }
        let Kind::Binary(op, a, b) = &term.kind else {
            return None;
        };
        let (column, array) = match (op.as_str(), &a.kind, &b.kind) {
            ("@>" | "&&", Kind::Column(c), Kind::Literal(Value::Array(a)))
            | ("<@" | "&&", Kind::Literal(Value::Array(a)), Kind::Column(c)) => (*c, a),
            _ => return None,
        };
        let slot = self.columns().position(|c| c == column)?;
        Some((slot, op == "&&", &array.values))
    }

    pub(in crate::sql::engine) fn supports_array(&self, term: &Bound) -> bool {
        self.probe(term).is_some()
    }

    pub(in crate::sql::engine) fn array_positions(
        &self,
        conditions: &[&Bound],
        context: EvaluationContext,
        bits: &mut [u64],
    ) -> Result<()> {
        bits.fill(!0);
        let mut matches = vec![0; bits.len()];
        for term in conditions {
            let (slot, overlaps, values) = self
                .probe(term)
                .ok_or_else(|| limit("invalid GIN scan condition"))?;
            matches.fill(0);
            let mut mark = |pos: usize| -> Result<()> {
                context.check_timeout()?;
                matches[pos / 64] |= 1u64 << (pos % 64);
                Ok(())
            };
            if values.is_empty() && !overlaps {
                // Every non-null array contains the empty array.
                for (key, pos) in self.postings.iter() {
                    match key {
                        Key::Additional(n, inner)
                            if usize::from(*n) == slot && **inner != Key::NullItem =>
                        {
                            mark(*pos)?
                        }
                        Key::Additional(..) | Key::NullItem => {}
                        _ if slot == 0 => mark(*pos)?,
                        _ => {}
                    }
                }
            } else {
                let mut lists = Vec::new();
                for v in values {
                    context.check_timeout()?;
                    let key = match v {
                        Value::Integer(n) => Key::Integer(*n),
                        Value::Text(s) => Key::lexeme(s),
                        Value::Null if overlaps => continue,
                        Value::Null => {
                            bits.fill(0);
                            return Ok(());
                        }
                        _ => return Err(limit("invalid GIN scan key")),
                    };
                    let key = if slot == 0 {
                        key
                    } else {
                        Key::Additional(slot as u8, Box::new(key))
                    };
                    let start = self.postings.partition_point(|(k, _)| k < &key);
                    let end = self.postings.partition_point(|(k, _)| k <= &key);
                    let list = &self.postings[start..end];
                    if overlaps {
                        for (_, pos) in list {
                            mark(*pos)?;
                        }
                    } else {
                        lists.push(list);
                    }
                }
                // Walk only the rarest posting list, probing the remaining sorted lists by TID.
                if let Some((rare, others)) = lists.split_first_mut() {
                    for list in others.iter_mut() {
                        if list.len() < rare.len() {
                            std::mem::swap(rare, list);
                        }
                    }
                    for (_, pos) in *rare {
                        context.check_timeout()?;
                        if others
                            .iter()
                            .all(|list| list.binary_search_by_key(pos, |(_, p)| *p).is_ok())
                        {
                            mark(*pos)?;
                        }
                    }
                }
            }
            for (word, matched) in bits.iter_mut().zip(&matches) {
                *word &= matched;
            }
        }
        Ok(())
    }
}
