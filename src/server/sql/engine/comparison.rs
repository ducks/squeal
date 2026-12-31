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

// OID, name, merge/hash capability, then operand, result, peer and routine OIDs.
#[derive(Clone, Copy)]
pub(super) struct Builtin(pub u32, pub &'static str, pub bool, pub bool, pub [u32; 8]);

pub(super) fn table(catalog: &Catalog) -> Table {
    let fields = [
        ("oid", Type::Oid),
        ("oprname", Type::Name),
        ("oprnamespace", Type::Oid),
        ("oprowner", Type::Oid),
        ("oprkind", Type::Char),
        ("oprcanmerge", Type::Bool),
        ("oprcanhash", Type::Bool),
        ("oprleft", Type::Oid),
        ("oprright", Type::Oid),
        ("oprresult", Type::Oid),
        ("oprcom", Type::Oid),
        ("oprnegate", Type::Oid),
        ("oprcode", Type::Regproc),
        ("oprrest", Type::Regproc),
        ("oprjoin", Type::Regproc),
        ("tableoid", Type::Oid),
        ("ctid", crate::sql::tid::TYPE),
    ];
    let table_oid = Value::Integer(2617);
    let builtin = operator_data::OPERATORS
        .iter()
        .map(|&Builtin(id, name, merge, hash, links)| (id, name, 11, 10, merge, hash, links));
    let custom = catalog.routines.comparisons.iter().map(|(&id, op)| {
        (
            id,
            op.name.as_str(),
            2200,
            10,
            false,
            false,
            [
                20,
                20,
                16,
                op.commutator,
                op.negator,
                crate::sql::operator::comparison(&op.function),
                0,
                0,
            ],
        )
    });
    let mut rows = Vec::new();
    for (
        id,
        name,
        namespace,
        owner,
        merge,
        hash,
        [
            left,
            right,
            result,
            commutator,
            negator,
            code,
            restrict,
            join,
        ],
    ) in builtin.chain(custom)
    {
        rows.push(vec![
            Value::Integer(id.into()),
            Value::Text(name.into()),
            Value::Integer(namespace),
            Value::Integer(owner),
            Value::Byte(if left == 0 { b'l' } else { b'b' }),
            Value::Bool(merge),
            Value::Bool(hash),
            Value::Integer(left.into()),
            Value::Integer(right.into()),
            Value::Integer(result.into()),
            Value::Integer(commutator.into()),
            Value::Integer(negator.into()),
            Value::Procedure(code),
            Value::Procedure(restrict),
            Value::Procedure(join),
            table_oid.clone(),
            Value::Tid(0, (rows.len() + 1) as u16),
        ]);
    }
    for (&id, o) in &catalog.routines.operators {
        let oid = |v: u32| Value::Integer(v.into());
        let prefix = o.args[0] == Type::Unknown;
        rows.push(vec![
            oid(id),
            Value::Text(o.name.clone()),
            oid(2200),
            oid(o.owner),
            Value::Byte(if prefix { b'l' } else { b'b' }),
            Value::Bool(o.merges),
            Value::Bool(o.hashes),
            oid(if prefix { 0 } else { o.args[0].oid() as u32 }),
            oid(o.args[1].oid() as u32),
            oid(o.result(&catalog.routines).map_or(0, |t| t.oid() as u32)),
            oid(o.links[0]),
            oid(o.links[1]),
            Value::Procedure(o.code),
            Value::Procedure(o.planner[0]),
            Value::Procedure(o.planner[1]),
            table_oid.clone(),
            Value::Tid(0, (rows.len() + 1) as u16),
        ]);
    }
    column_catalogs::relation("pg_operator", &fields, rows)
}
