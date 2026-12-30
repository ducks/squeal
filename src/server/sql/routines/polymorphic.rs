use super::{Result, Signature, SqlError, Type};
use crate::sql::{array::Element, enums::Registry, ranges::multirange};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Exact,
    Compatible,
}

fn family(ty: Type) -> Option<Family> {
    match ty {
        Type::AnyElement
        | Type::AnyArray
        | Type::AnyRange
        | Type::AnyMultiRange
        | Type::AnyEnum => Some(Family::Exact),
        Type::AnyCompatible
        | Type::AnyCompatibleArray
        | Type::AnyCompatibleRange
        | Type::AnyCompatibleMultiRange => Some(Family::Compatible),
        _ => None,
    }
}

pub(super) fn polymorphic(ty: Type) -> bool {
    family(ty).is_some()
}

fn mismatch() -> SqlError {
    SqlError::new("42883", "polymorphic argument types do not match")
}

// Widen only along supported implicit casts. A range itself is never widened.
fn promotes(from: Type, to: Type) -> bool {
    matches!(
        (from, to),
        (Type::Int2, Type::Int4 | Type::Int8)
            | (Type::Int4, Type::Int8)
            | (Type::Int2 | Type::Int4 | Type::Int8, Type::Numeric)
            | (
                Type::Int2 | Type::Int4 | Type::Int8 | Type::Numeric,
                Type::Float4 | Type::Float8
            )
            | (Type::Float4, Type::Float8)
            | (Type::Varchar(_) | Type::Name, Type::Text)
    )
}

#[derive(Default)]
struct Resolution {
    element: Option<Type>,
    range: Option<Type>,
    array: Option<Element>,
}

impl Resolution {
    fn observe(&mut self, group: Family, target: Type, actual: Type) -> Result<()> {
        if actual == Type::Unknown {
            return Ok(());
        }
        // A multirange fixes the component range identity, even when a
        // compatible family could otherwise widen the common element.
        let (target, actual) = match target {
            Type::AnyRange | Type::AnyCompatibleRange => (target, actual.domain_base()),
            Type::AnyMultiRange | Type::AnyCompatibleMultiRange => {
                let multi = actual.domain_base();
                if !matches!(multi, Type::Int4MultiRange | Type::MultiRange(_)) {
                    return Err(mismatch());
                }
                (Type::AnyRange, multirange::component_type(multi))
            }
            _ => (target, actual),
        };
        let element = match (target, actual.base_type()) {
            (Type::AnyArray | Type::AnyCompatibleArray, Type::Array(e)) => {
                self.array = Some(e);
                e.ty()
            }
            (
                Type::AnyRange | Type::AnyCompatibleRange,
                ty @ (Type::Int4Range | Type::Range(_)),
            ) => {
                if self.range.replace(ty).is_some_and(|old| old != ty) {
                    return Err(mismatch());
                }
                match ty {
                    Type::Range(kind) => kind.subtype(),
                    _ => Type::Int4,
                }
            }
            (Type::AnyEnum, ty @ Type::Enum(_)) => ty,
            (Type::AnyElement | Type::AnyCompatible, ty) => ty,
            _ => return Err(mismatch()),
        };
        self.element = Some(match self.element {
            None => element,
            Some(old) if old == element => old,
            Some(old) if group == Family::Compatible && promotes(old, element) => element,
            Some(old) if group == Family::Compatible && promotes(element, old) => old,
            _ => return Err(mismatch()),
        });
        Ok(())
    }

    fn resolve(&self, ty: Type, registry: Option<&Registry>) -> Result<Type> {
        let element = match self.element {
            Some(t) => t,
            None if family(ty) == Some(Family::Compatible) => Type::Text,
            None => {
                return Err(SqlError::new(
                    "42804",
                    "could not determine polymorphic type because input has type unknown",
                ));
            }
        };
        match ty {
            Type::AnyRange
            | Type::AnyCompatibleRange
            | Type::AnyMultiRange
            | Type::AnyCompatibleMultiRange => {
                let range = self.range.ok_or_else(|| SqlError::new("42804",format!("could not determine polymorphic type {} because input has type unknown", ty.name())))?;
                let subtype = match range {
                    Type::Range(kind) => kind.subtype(),
                    _ => Type::Int4,
                };
                if subtype != element {
                    return Err(mismatch());
                }
                if matches!(ty, Type::AnyMultiRange | Type::AnyCompatibleMultiRange) {
                    multirange::union_type(range, registry).ok_or_else(mismatch)
                } else {
                    Ok(range)
                }
            }
            Type::AnyArray | Type::AnyCompatibleArray => self
                .array
                .filter(|e| e.ty() == element)
                .or_else(|| Element::from_type(element))
                .map(Type::Array)
                .ok_or_else(mismatch),
            Type::AnyEnum if !matches!(element, Type::Enum(_)) => Err(mismatch()),
            _ => Ok(element),
        }
    }
}

impl Signature {
    pub(super) fn polymorphic(&self) -> bool {
        self.args.iter().any(|(_, ty)| polymorphic(*ty))
    }

    pub(super) fn validate_result(&self, result: Type) -> Result<()> {
        let Some(group) = family(result) else {
            return Ok(());
        };
        let range_type = |ty| {
            matches!(
                ty,
                Type::AnyRange
                    | Type::AnyCompatibleRange
                    | Type::AnyMultiRange
                    | Type::AnyCompatibleMultiRange
            )
        };
        let range = range_type(result);
        if self
            .args
            .iter()
            .any(|(_, ty)| family(*ty) == Some(group) && (!range || range_type(*ty)))
        {
            return Ok(());
        }
        let choices = match (group, range) {
            (Family::Exact, true) => "anyrange or anymultirange",
            (Family::Compatible, true) => "anycompatiblerange or anycompatiblemultirange",
            (Family::Exact, false) => {
                "anyelement, anyarray, anynonarray, anyenum, anyrange, or anymultirange"
            }
            (Family::Compatible, false) => {
                "anycompatible, anycompatiblearray, anycompatiblenonarray, anycompatiblerange, or anycompatiblemultirange"
            }
        };
        Err(
            SqlError::new("42P13", "cannot determine result data type").detail(format!(
                "A result of type {} requires at least one input of type {choices}.",
                result.name()
            )),
        )
    }

    pub(in crate::sql) fn specialize(
        &self,
        types: &[Type],
        registry: Option<&Registry>,
    ) -> Result<Self> {
        let mut result = self.clone();
        for group in [Family::Exact, Family::Compatible] {
            let mut resolution = Resolution::default();
            for ((_, target), ty) in self.args.iter().zip(types) {
                if family(*target) == Some(group) {
                    resolution.observe(group, *target, *ty)?;
                }
            }
            for target in result
                .args
                .iter_mut()
                .map(|a| &mut a.1)
                .chain([&mut result.result])
                .chain(result.outputs.iter_mut().map(|o| &mut o.ty))
            {
                if family(*target) == Some(group) {
                    *target = resolution.resolve(*target, registry)?;
                }
            }
        }
        Ok(result)
    }
}
