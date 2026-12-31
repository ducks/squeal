use super::operator_data::{CLASSES, FAMILIES, OPERATORS, PROCEDURES, STRATEGIES};
use std::collections::BTreeSet;

pub(in crate::sql) fn validate(oid: u32) -> Option<bool> {
    let (_, _, class) = CLASSES.iter().find(|(_, _, c)| c[0] == oid)?;
    Some(valid(*class, PROCEDURES, STRATEGIES))
}

fn valid(
    [_, method, family, input, _]: [u32; 5],
    procedures: &[[u32; 6]],
    strategies: &[[u32; 8]],
) -> bool {
    if !FAMILIES.iter().any(|&(f, m, _)| f == family && m == method) {
        return false;
    }
    let (required, max): (&[u32], u32) = match method {
        403 => (&[1], 6),
        405 => (&[1], 2),
        783 => (&[1, 2, 5, 6, 7], 12),
        2742 => (&[2, 3], 7),
        3580 => (&[1, 2, 3, 4], 15),
        4000 => (&[1, 2, 3, 4, 5], 7),
        _ => return false,
    };
    let mut support = BTreeSet::new();
    for &[_, f, l, r, n, proc_oid] in procedures {
        if (f, l, r) == (family, input, input)
            && (proc_oid == 0 || !(1..=max).contains(&n) || !support.insert(n))
        {
            return false;
        }
    }
    if !required.iter().all(|n| support.contains(n))
        || (method == 2742 && !support.contains(&4) && !support.contains(&6))
    {
        return false;
    }
    let mut seen = BTreeSet::new();
    let mut search = false;
    for &[_, f, l, r, n, op, m, sort] in strategies {
        if f != family || l != input {
            continue;
        }
        if m != method || n == 0 || !seen.insert((r, n)) {
            return false;
        }
        let Some(operator) = OPERATORS.iter().find(|o| o.0 == op) else {
            return false;
        };
        let [left, right, result, ..] = operator.4;
        if (left, right) != (l, r) {
            return false;
        }
        if sort == 0 {
            if result != 16 {
                return false;
            }
            search = true;
        } else if !matches!(method, 783 | 4000)
            || (method == 783 && !support.contains(&8))
            || !CLASSES
                .iter()
                .any(|(_, _, c)| c[1] == 403 && c[2] == sort && c[3] == result)
        {
            return false;
        }
    }
    search
        && match method {
            403 => (1..=5).all(|n| seen.contains(&(input, n))),
            405 => seen.contains(&(input, 1)),
            _ => true,
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_broken_class_links() {
        let class = CLASSES.iter().find(|(_, _, c)| c[1] == 403).unwrap().2;
        assert!(valid(class, PROCEDURES, STRATEGIES));
        assert!(!valid(class, &[], STRATEGIES));
        assert!(!valid(class, PROCEDURES, &[]));
        let mut broken = STRATEGIES.to_vec();
        broken
            .iter_mut()
            .find(|s| s[1] == class[2] && s[2] == class[3])
            .unwrap()[5] = 0;
        assert!(!valid(class, PROCEDURES, &broken));
        let mut wrong = class;
        wrong[1] = 405;
        assert!(!valid(wrong, PROCEDURES, STRATEGIES));
        assert_eq!(validate(0), None);
    }
}
