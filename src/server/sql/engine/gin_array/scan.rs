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
        let target = context.scans.gin_fuzzy_search_limit as usize;
        let mut shortest = usize::MAX;
        let mut entries = 0usize;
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
                shortest = 0;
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
                    if target > 0 {
                        let pending = list
                            .iter()
                            .filter(|(_, pos)| self.pending.binary_search(&(*pos as u32)).is_ok())
                            .count();
                        shortest = shortest.min(list.len() - pending);
                        entries += 1;
                    }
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
        // Sample common postings only if every search entry exceeds the
        // combined target. Pending rows bypass fuzzy reduction. Their
        // canonical postings already participated in the exact bitmap.
        let budget = target.saturating_mul(entries);
        if budget > 0 && shortest > budget {
            use std::hash::{BuildHasher, RandomState};
            let state = RandomState::new();
            for (block, word) in bits.iter_mut().enumerate() {
                context.check_timeout()?;
                let mut remaining = *word;
                while remaining != 0 {
                    let offset = remaining.trailing_zeros();
                    let pos = (block * 64 + offset as usize) as u32;
                    if self.pending.binary_search(&pos).is_err()
                        && state.hash_one(pos) % shortest as u64 >= budget as u64
                    {
                        *word &= !(1u64 << offset);
                    }
                    remaining &= remaining - 1;
                }
            }
        }
        Ok(())
    }
}
