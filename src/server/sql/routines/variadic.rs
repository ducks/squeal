use super::*;
use crate::sql::{array::Element, array_constructor};

impl Signature {
    pub(in crate::sql) fn variadic_element(&self) -> Option<Type> {
        if !self.variadic {
            return None;
        }
        match self.args.last()?.1 {
            Type::AnyArray => Some(Type::AnyElement),
            Type::AnyCompatibleArray => Some(Type::AnyCompatible),
            Type::Array(element) => Some(element.ty()),
            _ => None,
        }
    }

    pub(super) fn validate_variadic(&self) -> Result<()> {
        if !self.variadic {
            return Ok(());
        }
        if self.variadic_element().is_none() {
            return Err(SqlError::new(
                "42P13",
                "VARIADIC parameter must be an array",
            ));
        }
        if self.plpgsql
            || self.internal
            || self.module.is_some()
            || self.setof
            || !self.procedure && !self.outputs.is_empty()
        {
            return Err(SqlError::new("0A000", "unsupported variadic signature"));
        }
        Ok(())
    }

    pub(super) fn expand(&self, n: usize) -> Option<Self> {
        if n < self.args.len() || n > MAX_ARGS {
            return None;
        }
        let mut expanded = self.clone();
        expanded.args.pop();
        expanded.args.resize(n, (None, self.variadic_element()?));
        Some(expanded)
    }

    pub(super) fn pack(&self, mut args: Vec<Bound>, context: BindingContext) -> Result<Vec<Bound>> {
        let expanded = self
            .expand(args.len())
            .ok_or_else(|| SqlError::new("42883", "invalid variadic arity"))?;
        let actual: Vec<_> = args.iter().map(|a| a.ty).collect();
        let resolved = expanded.specialize(&actual, context.enums)?;
        let first = self.args.len() - 1;
        let element = Element::resolve(resolved.args[first].1, context.enums)
            .ok_or_else(|| SqlError::new("0A000", "unsupported variadic array element"))?;
        let tail = args.split_off(first);
        let positions = vec![1; tail.len()];
        args.push(array_constructor::bind(
            tail,
            &positions,
            Some(element),
            1,
            context,
        )?);
        Ok(args)
    }
}
