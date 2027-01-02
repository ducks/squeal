use super::*;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(super) enum Buffering {
    On,
    Off,
    Auto,
}

impl Definition {
    pub(super) fn apply_options(&mut self, options: Vec<(String, String)>) -> Result<()> {
        for (key, value) in options {
            match key.as_str() {
                "buffering" if self.buffering.is_none() => {
                    self.buffering = Some(match value.to_ascii_lowercase().as_str() {
                        "on" => Buffering::On,
                        "off" => Buffering::Off,
                        "auto" => Buffering::Auto,
                        _ => {
                            return Err(SqlError::new(
                                "22023",
                                format!(r#"invalid value for enum option "buffering": {value}"#),
                            )
                            .detail(r#"Valid values are "on", "off", and "auto"."#));
                        }
                    })
                }
                "fillfactor" if self.fillfactor.is_none() => {
                    let n = value.parse::<i32>().map_err(|_| {
                        SqlError::new(
                            "22023",
                            format!(r#"invalid value for integer option "fillfactor": {value}"#),
                        )
                    })?;
                    if !(10..=100).contains(&n) {
                        return Err(SqlError::new(
                            "22023",
                            format!(r#"value {n} out of bounds for option "fillfactor""#),
                        )
                        .detail(r#"Valid values are between "10" and "100"."#));
                    }
                    self.fillfactor = Some(n as u8);
                }
                "buffering" | "fillfactor" => {
                    return Err(SqlError::new(
                        "22023",
                        format!(r#"parameter "{key}" specified more than once"#),
                    ));
                }
                _ => {
                    return Err(SqlError::new(
                        "22023",
                        format!(r#"unrecognized parameter "{key}""#),
                    ));
                }
            }
        }
        Ok(())
    }
    pub(super) fn fanout(&self) -> usize {
        (FANOUT * usize::from(self.fillfactor.unwrap_or(100)) / 100).max(2)
    }
    pub(super) fn buffered(&self, rows: usize) -> bool {
        match self.buffering.unwrap_or(Buffering::Auto) {
            Buffering::On => true,
            Buffering::Off => false,
            Buffering::Auto => rows > FANOUT.pow(3),
        }
    }
    pub(in crate::sql::engine) fn option_suffix(&self) -> String {
        let mut options = Vec::new();
        if let Some(v) = self.buffering {
            let setting = match v {
                Buffering::On => "on",
                Buffering::Off => "off",
                Buffering::Auto => "auto",
            };
            options.push(format!("buffering='{setting}'"));
        }
        if let Some(factor) = self.fillfactor {
            options.push(format!("fillfactor='{factor}'"));
        }
        if options.is_empty() {
            return String::new();
        }
        format!(" WITH ({})", options.join(", "))
    }
}
