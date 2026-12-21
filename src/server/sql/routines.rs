use super::types::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const MAX_ROUTINES: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub schema: String,
    pub namespace: u32,
    pub name: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registry {
    version: u8,
    pub definitions: BTreeMap<u32, Definition>,
}

impl Default for Registry {
    fn default() -> Self {
        Self {
            version: 1,
            definitions: BTreeMap::new(),
        }
    }
}

impl Registry {
    pub fn resolve(&self, schema: &str, name: &str) -> Option<u32> {
        self.definitions.iter().find_map(|(oid, definition)| {
            (definition.schema == schema && definition.name == name).then_some(*oid)
        })
    }

    pub fn bytes(&self) -> usize {
        1024 + self
            .definitions
            .values()
            .map(|d| 2048 + 4 * (d.schema.len() + d.name.len() + d.body.len()))
            .sum::<usize>()
    }

    pub fn validate(&self) -> Result<()> {
        let mut names = BTreeSet::new();
        if self.version != 1 || self.definitions.len() > MAX_ROUTINES {
            return Err(SqlError::new("54000", "invalid stored function registry"));
        }
        for (oid, definition) in &self.definitions {
            if *oid < 16384
                || definition.namespace == 0
                || [&definition.schema, &definition.name]
                    .iter()
                    .any(|s| s.is_empty() || s.len() > 63 || s.contains('\0'))
                || definition.body.len() > super::plpgsql::MAX_BODY_BYTES
                || definition.body.contains('\0')
                || !names.insert((&definition.schema, &definition.name))
            {
                return Err(SqlError::new("54000", "invalid stored function definition"));
            }
        }
        Ok(())
    }

    #[allow(dead_code)] // Consumed by the following trigger/writer integration.
    pub(super) fn invoke(
        &self,
        oid: u32,
        columns: &[super::Column],
        row: &[Value],
        context: EvaluationContext<'_>,
    ) -> Result<super::plpgsql::Action> {
        let definition = self
            .definitions
            .get(&oid)
            .ok_or_else(|| SqlError::new("42704", "trigger function identity no longer exists"))?;
        super::plpgsql::Program::compile(&definition.body)?.invoke(columns, row, context)
    }
}
