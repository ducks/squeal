use super::types::*;

pub const MAX_LENGTH: u32 = 10 * 1024 * 1024;

pub fn input(mut value: String, length: Option<u32>, explicit: bool) -> Result<String> {
    if let Some(length) = length {
        if let Some((end, _)) = value.char_indices().nth(length as usize) {
            if !explicit && !value[end..].bytes().all(|byte| byte == b' ') {
                return Err(SqlError::new(
                    "22001",
                    format!("value too long for type character varying({length})"),
                ));
            }
            value.truncate(end);
        }
    }
    Ok(value)
}

pub fn valid(value: &str, length: Option<u32>) -> bool {
    !value.contains('\0') && length.is_none_or(|length| value.chars().count() <= length as usize)
}

pub fn character(mut value: String, width: u32, explicit: bool) -> Result<Value> {
    if width > MAX_LENGTH {
        return Err(SqlError::new("54000", "character width limit exceeded"));
    }
    let width = width as usize;
    if let Some((end, _)) = value.char_indices().nth(width) {
        if !explicit && !value[end..].bytes().all(|b| b == b' ') {
            return Err(SqlError::new(
                "22001",
                format!("value too long for type character({width})"),
            ));
        }
        value.truncate(end);
    } else {
        value.extend(std::iter::repeat_n(' ', width - value.chars().count()));
    }
    Ok(Value::Scalar(super::discovery::Kind::Bpchar, value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Catalog, run};

    #[test]
    fn assignment_and_explicit_cast_have_distinct_character_limits() {
        assert_eq!(input("é東京😀".into(), Some(3), true).unwrap(), "é東京");
        assert_eq!(input("é東  ".into(), Some(2), false).unwrap(), "é東");
        assert_eq!(
            input("é東\t".into(), Some(2), false).unwrap_err().code,
            "22001"
        );
        let mut catalog = Catalog::default();
        run("CREATE TABLE labels (label varchar(2))", &mut catalog).unwrap();
        run(
            "INSERT INTO labels VALUES ('é東'), ('abcd'::varchar(2))",
            &mut catalog,
        )
        .unwrap();
        assert_eq!(
            run("INSERT INTO labels VALUES ('ok'), ('bad')", &mut catalog)
                .err()
                .unwrap()
                .code,
            "22001"
        );
        let output = run("SELECT label FROM labels ORDER BY label", &mut catalog).unwrap();
        assert_eq!(output.columns[0].ty, Type::Varchar(Some(2)));
        assert_eq!(output.rows.len(), 2);
        assert_eq!(Type::Varchar(Some(2)).typmod(), 6);
    }

    #[test]
    fn fixed_width_storage_requires_exact_character_count() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE labels (label char(2))", &mut catalog).unwrap();
        run("INSERT INTO labels VALUES ('雪')", &mut catalog).unwrap();
        catalog.validate().unwrap();
        let ty = Type::Character(2);
        assert_eq!(ty.typmod(), 6);
        for width in [0, 1, 3, MAX_LENGTH + 1] {
            let mut json = serde_json::to_value(&catalog).unwrap();
            json["tables"]["labels"]["columns"][0]["ty"]["Character"] = width.into();
            let corrupt: Catalog = serde_json::from_value(json).unwrap();
            assert!(corrupt.validate().is_err());
        }
    }

    #[test]
    fn corrupt_bounds_and_oversize_values_are_rejected_on_load() {
        let mut catalog = Catalog::default();
        run("CREATE TABLE labels (label varchar(2))", &mut catalog).unwrap();
        run("INSERT INTO labels VALUES ('ok')", &mut catalog).unwrap();
        for limit in [0, MAX_LENGTH + 1, u32::MAX] {
            let mut json = serde_json::to_value(&catalog).unwrap();
            json["tables"]["labels"]["columns"][0]["ty"]["Varchar"] = limit.into();
            let corrupt: Catalog = serde_json::from_value(json).unwrap();
            assert!(corrupt.validate().is_err());
        }
        let mut json = serde_json::to_value(&catalog).unwrap();
        json["tables"]["labels"]["rows"][0][0]["Text"] = "oversize".into();
        let corrupt: Catalog = serde_json::from_value(json).unwrap();
        assert!(corrupt.validate().is_err());
    }
}
