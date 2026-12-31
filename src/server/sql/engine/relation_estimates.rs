use super::*;

// Keep imported values separate from the bounded sample size used for
// column estimates. PostgreSQL permits fractional tuples and signed pages.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Estimates {
    pub pages: i32,
    pub tuples: f32,
    pub visible: i32,
    pub frozen: i32,
}

impl Estimates {
    fn valid(self) -> bool {
        self.tuples.is_finite() && self.tuples >= -1.0
    }
}

impl Catalog {
    pub(super) fn estimates(&self, oid: u32, name: &str, index: bool) -> Estimates {
        if let Some(stats) = self.relation_estimates.get(&oid) {
            return *stats;
        }
        let rows = self.tables.get(name).and_then(|t| t.estimated_rows);
        Estimates {
            pages: if index {
                1
            } else if rows.is_some() && self.partitioned(name) {
                -1
            } else {
                i32::from(rows.is_some_and(|n| n > 0))
            },
            tuples: rows.map_or(if index { 0.0 } else { -1.0 }, |n| n as f32),
            visible: 0,
            frozen: 0,
        }
    }

    pub(in crate::sql) fn set_relation_stats(
        &mut self,
        oid: u32,
        pages: Option<i32>,
        tuples: Option<f32>,
        visible: Option<i32>,
        frozen: Option<i32>,
    ) -> Result<()> {
        let name = self
            .relation_oids
            .iter()
            .find_map(|(n, &id)| (id == oid).then_some(n))
            .ok_or_else(|| limit("missing relation for statistics"))?;
        if self.views.contains_key(name) || self.sequences.contains_key(name) {
            return Err(limit("invalid relation kind for statistics"));
        }
        let index = !self.tables.contains_key(name)
            && !self
                .tables
                .iter()
                .any(|(owner, t)| self.partitioned(owner) && t.index_names().any(|i| i == name));
        let old = self.estimates(oid, name, index);
        let updated = Estimates {
            pages: pages.unwrap_or(old.pages),
            tuples: tuples.unwrap_or(old.tuples),
            visible: visible.unwrap_or(old.visible),
            frozen: frozen.unwrap_or(old.frozen),
        };
        if !updated.valid() {
            return Err(limit("invalid relation tuple estimate"));
        }
        self.relation_estimates.insert(oid, updated);
        self.class_catalog.take();
        Ok(())
    }

    pub(super) fn validate_estimates(&self) -> Result<()> {
        if self.relation_estimates.is_empty() {
            return Ok(());
        }
        let mut found = 0;
        for (name, oid) in &self.relation_oids {
            if let Some(stats) = self.relation_estimates.get(oid) {
                if !stats.valid()
                    || self.views.contains_key(name)
                    || self.sequences.contains_key(name)
                {
                    return Err(limit("invalid stored relation statistics"));
                }
                found += 1;
            }
        }
        if found != self.relation_estimates.len() {
            return Err(limit("orphan stored relation statistics"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::run;
    #[test]
    fn relation_estimates_follow_identity_and_refresh() {
        let mut c = Catalog::default();
        run("CREATE TABLE t(i int)", &mut c).unwrap();
        run("CREATE INDEX ix ON t(i)", &mut c).unwrap();
        let table = c.relation_oids["t"];
        let index = c.relation_oids["ix"];
        let sql =
            "SELECT relpages,reltuples,relallvisible,relallfrozen FROM pg_class WHERE relname='t'";
        run(sql, &mut c).unwrap();
        c.set_relation_stats(table, Some(-8), Some(4.5), Some(3), Some(2))
            .unwrap();
        c.set_relation_stats(table, Some(17), None, None, None)
            .unwrap();
        c.set_relation_stats(index, Some(90), None, None, None)
            .unwrap();
        assert!(
            c.set_relation_stats(table, None, Some(f32::INFINITY), None, None)
                .is_err()
        );
        assert_eq!(
            run(sql, &mut c).unwrap().rows[0],
            vec![
                Value::Integer(17),
                Value::Float4(crate::sql::float4::Float4::new(4.5)),
                Value::Integer(3),
                Value::Integer(2)
            ]
        );
        let mut restored: Catalog =
            serde_json::from_slice(&serde_json::to_vec(&c).unwrap()).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored.relation_estimates[&index].pages, 90);
        run("DROP INDEX ix", &mut restored).unwrap();
        run("DROP TABLE t", &mut restored).unwrap();
        assert!(restored.relation_estimates.is_empty());
        let mut truncated = c.clone();
        run("TRUNCATE t", &mut truncated).unwrap();
        assert!(!truncated.relation_estimates.contains_key(&table));
        assert_eq!(truncated.relation_estimates[&index].tuples, -1.0);
        let mut corrupt = c.clone();
        corrupt
            .relation_estimates
            .insert(0, c.relation_estimates[&index]);
        assert!(corrupt.validate().is_err());
        run("ANALYZE t", &mut c).unwrap();
        assert!(c.relation_estimates.is_empty());
    }
}
