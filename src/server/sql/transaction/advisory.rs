use super::*;
use crate::sql::{
    Column, Type, Value,
    parser::{ExprKind, Item, Select, Source},
};
use std::sync::Weak;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Key {
    class: u32,
    object: u32,
    pair: bool,
    shared: bool,
}
impl Key {
    fn mode(self) -> &'static str {
        if self.shared {
            "ShareLock"
        } else {
            "ExclusiveLock"
        }
    }
    fn conflicts(self, other: Self) -> bool {
        self.class == other.class
            && self.object == other.object
            && self.pair == other.pair
            && !(self.shared && other.shared)
    }
}
pub(super) type Held = BTreeMap<Key, u32>;
#[derive(Default)]
pub(super) struct Hub(BTreeMap<i32, (Weak<()>, Held)>);

fn invalid() -> SqlError {
    SqlError::new("0A000", "unsupported advisory lock call")
}
fn limit() -> SqlError {
    SqlError::new("53200", "advisory lock capacity exceeded")
}

struct Call {
    label: String,
    key: Option<Key>,
    unlock: bool,
    transaction: bool,
    attempt: bool,
}
impl Call {
    fn parse(item: &Item) -> Result<Self, SqlError> {
        let Item::Expr(
            parser::Expr {
                kind: ExprKind::Call(name, args),
                ..
            },
            alias,
        ) = item
        else {
            return Err(invalid());
        };
        let label = alias.clone().unwrap_or_else(|| name.clone());
        if name == "pg_advisory_unlock_all" && args.is_empty() {
            return Ok(Self {
                label,
                key: None,
                unlock: true,
                transaction: false,
                attempt: false,
            });
        }
        let (attempt, action) = if let Some(s) = name.strip_prefix("pg_try_advisory_") {
            (true, s)
        } else {
            (
                false,
                name.strip_prefix("pg_advisory_").ok_or_else(invalid)?,
            )
        };
        let shared = action.ends_with("_shared");
        let action = action.strip_suffix("_shared").unwrap_or(action);
        if !matches!(action, "lock" | "xact_lock") && (attempt || action != "unlock") {
            return Err(invalid());
        }
        let number = |arg: &parser::Expr| match arg.kind {
            ExprKind::Literal(Value::Integer(i), Type::Int4 | Type::Int8) => Ok(i),
            _ => Err(invalid()),
        };
        let (class, object, pair) = match args.as_slice() {
            [single] => {
                let i = number(single)?;
                ((i >> 32) as u32, i as u32, false)
            }
            [a, b] => {
                let int = |e| i32::try_from(number(e)?).map_err(|_| invalid());
                (int(a)? as u32, int(b)? as u32, true)
            }
            _ => return Err(invalid()),
        };
        Ok(Self {
            label,
            key: Some(Key {
                class,
                object,
                pair,
                shared,
            }),
            unlock: action == "unlock",
            transaction: action == "xact_lock",
            attempt,
        })
    }
}

impl Hub {
    fn clean(&mut self) {
        self.0
            .retain(|_, (owner, locks)| owner.strong_count() > 0 && !locks.is_empty());
    }

    fn apply(
        &mut self,
        call: &Call,
        session: i32,
        owner: &Arc<()>,
        local: &mut Held,
        notices: &mut Vec<crate::sql::Notice>,
    ) -> Result<Value, SqlError> {
        let void = Value::Text(String::new());
        let Some(key) = call.key else {
            self.0.remove(&session);
            return Ok(void);
        };
        if call.unlock {
            if let Some((_, held)) = self.0.get_mut(&session) {
                if let Some(count) = held.get_mut(&key) {
                    *count -= 1;
                    if *count == 0 {
                        held.remove(&key);
                    }
                    return Ok(Value::Bool(true));
                }
            }
            notices.push(crate::sql::SqlError::new(
                "01000",
                format!("you don't own a lock of type {}", key.mode()),
            ));
            return Ok(Value::Bool(false));
        }
        // Explicit transactions exclusively own this database. Only other
        // sessions' surviving session locks can conflict here.
        if self
            .0
            .iter()
            .any(|(id, (_, held))| *id != session && held.keys().any(|other| key.conflicts(*other)))
        {
            if call.attempt {
                return Ok(Value::Bool(false));
            }
            return Err(SqlError::new(
                "55P03",
                "advisory lock is held by another session",
            ));
        }
        if self.0.values().map(|(_, locks)| locks.len()).sum::<usize>() + local.len() >= 4096 {
            return Err(limit());
        }
        let locks = if call.transaction {
            local
        } else {
            &mut self
                .0
                .entry(session)
                .or_insert_with(|| (Arc::downgrade(owner), Held::new()))
                .1
        };
        let count = locks.entry(key).or_default();
        *count = count.checked_add(1).ok_or_else(limit)?;
        Ok(if call.attempt {
            Value::Bool(true)
        } else {
            void
        })
    }

    fn rows(&self, session: i32, local: &Held, db: u32) -> Vec<Vec<Value>> {
        let mut keys = std::collections::BTreeSet::new();
        for (&id, (_, held)) in &self.0 {
            keys.extend(held.keys().map(|k| (id, *k)));
        }
        keys.extend(local.keys().map(|k| (session, *k)));
        keys.into_iter()
            .map(|(id, k)| {
                vec![
                    Value::Text("advisory".into()),
                    Value::Integer(db.into()),
                    Value::Integer(k.class.into()),
                    Value::Integer(k.object.into()),
                    Value::Integer(if k.pair { 2 } else { 1 }),
                    Value::Integer(id.into()),
                    Value::Text(k.mode().into()),
                    Value::Bool(true),
                    Value::Null,
                    Value::Null,
                    Value::Null,
                ]
            })
            .collect()
    }
}

impl Session {
    pub(super) async fn advisory_select(
        &mut self,
        query: &Select,
    ) -> Result<Option<Output>, SqlError> {
        let view = query.sources.iter().any(|s|matches!(s,Source::Table(name,_) if name.name=="pg_locks" && name.catalog_visible()));
        let calls=query.items.iter().any(|item|matches!(item,Item::Expr(parser::Expr{kind:ExprKind::Call(n,_),..},_) if n.starts_with("pg_advisory_")||n.starts_with("pg_try_advisory_")));
        if !view && !calls {
            return Ok(None);
        }
        if calls
            && (!query.sources.is_empty()
                || query.filter.is_some()
                || query.distinct
                || query.having.is_some()
                || !query.order.is_empty()
                || !query.group_by.is_empty()
                || query.limit.is_some()
                || query.offset.is_some()
                || !query.unions.is_empty())
        {
            return Err(invalid());
        }
        let idle = matches!(self.ownership, Ownership::Idle);
        self.start_extended_command().await?;
        let context = self.command_context();
        let (Ownership::Implicit(tx) | Ownership::Explicit(tx)) = &mut self.ownership else {
            unreachable!()
        };
        tx.executed = true;
        let hub = &mut tx.committed.advisory;
        hub.clean();
        let output = if view {
            let mut catalog = tx.temporary.as_ref().map_or_else(
                || tx.working.clone(),
                |local| tx.working.with_temporary_classes(local),
            );
            let mut rows = hub.rows(self.endpoint.id, &tx.held, catalog.database_oid);
            for &(relation, mode) in &tx.relations {
                rows.push(vec![
                    Value::Text("relation".into()),
                    Value::Integer(catalog.database_oid.into()),
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Integer(self.endpoint.id.into()),
                    Value::Text(mode.into()),
                    Value::Bool(true),
                    Value::Integer(relation.into()),
                    Value::Null,
                    Value::Null,
                ]);
            }
            for (relation, tid) in tx.reads.iter().flatten() {
                rows.push(vec![
                    Value::Text(if tid.is_some() { "tuple" } else { "relation" }.into()),
                    Value::Integer(catalog.database_oid.into()),
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Integer(self.endpoint.id.into()),
                    Value::Text("SIReadLock".into()),
                    Value::Bool(true),
                    Value::Integer((*relation).into()),
                    tid.map_or(Value::Null, |(b, _)| Value::Integer(b.into())),
                    tid.map_or(Value::Null, |(_, o)| Value::Integer(o.into())),
                ]);
            }
            let virtual_id = Value::Text(tx.identity.virtual_id(self.endpoint.id));
            for row in &mut rows {
                row.push(Value::Null);
                row.push(if row[5] == Value::Integer(self.endpoint.id.into()) {
                    virtual_id.clone()
                } else {
                    Value::Null
                });
            }
            rows.push(vec![
                Value::Text("virtualxid".into()),
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Integer(self.endpoint.id.into()),
                Value::Text("ExclusiveLock".into()),
                Value::Bool(true),
                Value::Null,
                Value::Null,
                Value::Null,
                virtual_id.clone(),
                virtual_id,
            ]);
            catalog.set_lock_snapshot(rows);
            let plan = engine::prepare_select_with_parameters_with_context(
                query.clone(),
                &catalog,
                &[],
                context.into(),
            )?;
            let (output, error) = plan.execute_partial(&[], context);
            if let Some(error) = error {
                return Err(error);
            }
            output
        } else {
            let calls = query
                .items
                .iter()
                .map(Call::parse)
                .collect::<Result<Vec<_>, _>>()?;
            let mut columns = Vec::new();
            let mut row = Vec::new();
            for call in calls {
                let v = hub.apply(
                    &call,
                    self.endpoint.id,
                    &self.lock_owner,
                    &mut tx.held,
                    &mut self.notices,
                )?;
                columns.push(Column {
                    name: call.label,
                    qualifier: None,
                    ty: if matches!(v, Value::Bool(_)) {
                        Type::Bool
                    } else {
                        Type::Void
                    },
                });
                row.push(v);
            }
            Output {
                is_query: true,
                columns,
                rows: vec![row],
                relations: Default::default(),
                tag: "SELECT 1".into(),
            }
        };
        if idle {
            self.sync().await?;
        }
        Ok(Some(output))
    }
}
