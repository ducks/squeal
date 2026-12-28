use super::*;
use crate::sql::routines::Comparison;

impl Catalog {
    pub(super) fn create_comparison(
        &mut self,
        name: String,
        function: String,
        commutator: Option<String>,
        negator: Option<String>,
    ) -> Result<()> {
        let oid = self.reserve_relation_oid()?;
        let ops = &mut self.routines.comparisons;
        if ops.values().any(|op| op.name == name) {
            return Err(SqlError::new("42723", "operator already exists"));
        }
        ops.insert(
            oid,
            Comparison {
                name,
                function,
                commutator: 0,
                negator: 0,
            },
        );
        for (inverse, peer) in [(false, commutator), (true, negator)] {
            let Some(peer) = peer else { continue };
            let (&target, other) =
                ops.iter_mut()
                    .find(|(_, d)| d.name == peer)
                    .ok_or_else(|| {
                        SqlError::new("0A000", "forward operator declarations are unsupported")
                    })?;
            let backlink = if inverse {
                &mut other.negator
            } else {
                &mut other.commutator
            };
            if *backlink != 0 {
                return Err(SqlError::new(
                    "42P13",
                    "operator already has a reverse link",
                ));
            }
            *backlink = oid;
            let current = ops.get_mut(&oid).unwrap();
            if inverse {
                current.negator = target
            } else {
                current.commutator = target
            }
        }
        Ok(())
    }
    pub(super) fn drop_comparison(&mut self, name: &str) -> Result<()> {
        let ops = &mut self.routines.comparisons;
        let id = ops
            .iter()
            .find(|(_, d)| d.name == name)
            .map(|(&k, _)| k)
            .ok_or_else(|| SqlError::new("42883", "operator does not exist"))?;
        ops.remove(&id);
        for op in ops.values_mut() {
            if op.negator == id {
                op.negator = 0
            }
            if op.commutator == id {
                op.commutator = 0
            }
        }
        Ok(())
    }
}

pub(super) fn table(catalog: &Catalog) -> Table {
    let fields = [
        ("oid", Type::Oid),
        ("oprname", Type::Name),
        ("oprleft", Type::Oid),
        ("oprright", Type::Oid),
        ("oprcom", Type::Oid),
        ("oprnegate", Type::Oid),
        ("ctid", crate::sql::tid::TYPE),
    ];
    // Built-in bigint comparisons from pg_operator.dat share the catalog
    // with comparisons added through CREATE OPERATOR.
    let builtin = [
        (410, "=", 410, 411),
        (411, "<>", 411, 410),
        (412, "<", 413, 415),
        (413, ">", 412, 414),
        (414, "<=", 415, 413),
        (415, ">=", 414, 412),
    ];
    let custom = catalog
        .routines
        .comparisons
        .iter()
        .map(|(&id, op)| (id, op.name.as_str(), op.commutator, op.negator));
    let rows = builtin
        .into_iter()
        .chain(custom)
        .enumerate()
        .map(|(i, (id, name, commutator, negator))| {
            vec![
                Value::Integer(id.into()),
                Value::Text(name.into()),
                Value::Integer(20),
                Value::Integer(20),
                Value::Integer(commutator.into()),
                Value::Integer(negator.into()),
                Value::Tid(0, (i + 1) as u16),
            ]
        })
        .collect();
    column_catalogs::relation("pg_operator", &fields, rows)
}
