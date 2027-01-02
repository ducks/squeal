mod planner;
mod timeout;

use super::types::{Result, SqlError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsCommand {
    Set {
        local: bool,
        name: String,
        value: Option<String>,
    },
    Show {
        name: String,
    },
    Reset {
        name: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScanSettings {
    pub parallel_workers: u16,
    pub gather_workers: u16,
    pub min_table_blocks: u32,
    pub setup_cost: u64,
    pub tuple_cost: u64,
    // Session preference only. The interpreter has no JIT provider.
    jit_above_cost: u64,
    pub maintenance_workers: u16,
    pub min_index_blocks: u32,
    pub temp_buffers: u32,
    pub work_mem_kb: u32,
    pub maintenance_work_mem_kb: u32,
    pub gin_fuzzy_search_limit: u32,
    pub hashagg: bool,
    pub hashjoin: bool,
    pub seqscan: bool,
    pub indexscan: bool,
    pub indexonlyscan: bool,
    pub bitmapscan: bool,
}

impl ScanSettings {
    // Keep SHOW and planned worker counts independent of the cap. Clamp
    // actual worker requests at execution, falling back to serial paths.
    pub(crate) fn execution(self) -> Self {
        Self {
            gather_workers: self.gather_workers.min(self.parallel_workers),
            maintenance_workers: self.maintenance_workers.min(self.parallel_workers),
            ..self
        }
    }
    pub(super) fn value(self, name: &str) -> Option<String> {
        let kb = match name {
            "max_parallel_workers" => return Some(self.parallel_workers.to_string()),
            "max_parallel_workers_per_gather" => return Some(self.gather_workers.to_string()),
            "min_parallel_table_scan_size" => u64::from(self.min_table_blocks) * 8,
            "parallel_setup_cost" => return Some(f64::from_bits(self.setup_cost).to_string()),
            "jit_above_cost" => {
                // PostgreSQL shows real GUCs with %g (six significant digits).
                return Some(super::float8::render(
                    super::float8::Float8::new(f64::from_bits(self.jit_above_cost)),
                    -9,
                ));
            }
            "parallel_tuple_cost" => return Some(f64::from_bits(self.tuple_cost).to_string()),
            "max_parallel_maintenance_workers" => {
                return Some(self.maintenance_workers.to_string());
            }
            "min_parallel_index_scan_size" => u64::from(self.min_index_blocks) * 8,
            "gin_fuzzy_search_limit" => return Some(self.gin_fuzzy_search_limit.to_string()),
            "block_size" => return Some("8192".into()),
            "temp_buffers" => u64::from(self.temp_buffers) * 8,
            "work_mem" => u64::from(self.work_mem_kb),
            "maintenance_work_mem" => u64::from(self.maintenance_work_mem_kb),
            _ => return None,
        };
        let (n, unit) = if kb == 0 {
            (0, "")
        } else if kb % 1048576 == 0 {
            (kb / 1048576, "GB")
        } else if kb % 1024 == 0 {
            (kb / 1024, "MB")
        } else {
            (kb, "kB")
        };
        Some(format!("{n}{unit}"))
    }
}

impl Default for ScanSettings {
    fn default() -> Self {
        Self {
            parallel_workers: 8,
            gather_workers: 2,
            min_table_blocks: 1024,
            setup_cost: 1000f64.to_bits(),
            tuple_cost: 0.1f64.to_bits(),
            jit_above_cost: 100000f64.to_bits(),
            maintenance_workers: 2,
            min_index_blocks: 64,
            temp_buffers: 1024,
            work_mem_kb: 4096,
            maintenance_work_mem_kb: 65536,
            gin_fuzzy_search_limit: 0,
            hashagg: true,
            hashjoin: true,
            seqscan: true,
            indexscan: true,
            indexonlyscan: true,
            bitmapscan: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub(super) authorization: Option<(String, u32)>,
    pub(super) role: Option<(String, u32)>,
    pub(super) scans: ScanSettings,
    preferences: std::collections::BTreeMap<&'static str, bool>,
    synchronous_commit: String,
    default_tablespace: String,
    pub(super) default_method: String,
    xmloption: String,
    row_security: bool,
    allow_in_place_tablespaces: bool,
    check_function_bodies: bool,
    self_grant: String,
    password_encryption: &'static str,
    scram_iterations: String,
    md5_password_warnings: bool,
    client_encoding: &'static str,
    pub(super) plan_cache_mode: &'static str,
    pub(super) composite_type_mismatch: &'static str,
    client_min_messages: String,
    lc_numeric: &'static str,
    pub(super) standard_conforming_strings: String,
    pub(super) escape_string_warning: bool,
    interval_style: String,
    timezone: String,
    abbreviation_set: super::timezone::Abbreviations,
    date_style: String,
    pub(super) search_path: String,
    extra_float_digits: String,
    bytea_output: String,
    statement_timeout: timeout::Timeout,
    lock_timeout: timeout::Timeout,
    idle_transaction_timeout: timeout::Timeout,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            scans: ScanSettings::default(),
            preferences: Default::default(),
            authorization: None,
            role: None,
            synchronous_commit: "on".into(),
            default_tablespace: String::new(),
            default_method: "heap".into(),
            xmloption: "content".into(),
            row_security: true,
            allow_in_place_tablespaces: false,
            check_function_bodies: true,
            self_grant: String::new(),
            password_encryption: "scram-sha-256",
            scram_iterations: "4096".into(),
            md5_password_warnings: true,
            client_encoding: "UTF8",
            plan_cache_mode: "auto",
            composite_type_mismatch: "error",
            client_min_messages: "notice".into(),
            lc_numeric: "C",
            extra_float_digits: "1".into(),
            bytea_output: "hex".into(),
            statement_timeout: Default::default(),
            lock_timeout: Default::default(),
            idle_transaction_timeout: Default::default(),
            standard_conforming_strings: "on".into(),
            escape_string_warning: true,
            interval_style: "postgres".into(),
            timezone: "UTC".into(),
            abbreviation_set: Default::default(),
            date_style: "ISO, MDY".into(),
            search_path: "\"$user\", public".into(),
        }
    }
}

impl Settings {
    pub fn supports_client_encoding(value: &str) -> bool {
        Self::encoding_name(value).is_some()
    }

    pub(super) fn client_encoding(&self) -> &'static str {
        self.client_encoding
    }

    pub(super) fn encoding_name(value: &str) -> Option<&'static str> {
        // pg_char_to_encoding bounds the original name before stripping punctuation.
        if value.is_empty() || value.len() >= 64 || value.contains('\0') {
            return None;
        }
        let alias: String = value
            .bytes()
            .filter(|byte| byte.is_ascii_alphanumeric())
            .map(|byte| byte.to_ascii_lowercase() as char)
            .collect();
        match alias.as_str() {
            // PostgreSQL preserves this exact alias for older JDBC clients.
            "unicode" if value == "UNICODE" => Some("UNICODE"),
            "utf8" | "unicode" => Some("UTF8"),
            "latin1" | "iso88591" => Some("LATIN1"),
            "eucjp" => Some("EUC_JP"),
            _ => None,
        }
    }

    pub fn idle_transaction_timeout_millis(&self) -> u32 {
        self.idle_transaction_timeout.millis
    }
    pub fn statement_timeout_millis(&self) -> u32 {
        self.statement_timeout.millis
    }
    pub fn lock_timeout_millis(&self) -> u32 {
        self.lock_timeout.millis
    }
    pub fn evaluation_context(&self) -> super::types::EvaluationContext<'static> {
        use super::date::{Order, Style};
        let (style, order) = self
            .date_style
            .split_once(", ")
            .expect("validated DateStyle");
        let order = match order {
            "DMY" => Order::Dmy,
            "YMD" => Order::Ymd,
            _ => Order::Mdy,
        };
        super::types::EvaluationContext {
            isolation: Default::default(),
            backend_pid: 0,
            temp_namespace: 0,
            objects: None,
            resolver: None,
            role_oid: self
                .role
                .as_ref()
                .or(self.authorization.as_ref())
                .map(|r| r.1)
                .filter(|oid| *oid != 10),
            search_path: if matches!(self.search_path.trim(), "" | "\"\"" | "pg_catalog") {
                super::SearchPath::Empty
            } else {
                super::SearchPath::Public
            },
            sql_depth: 0,
            txid: None,
            restricted: false,
            path_text: None,
            default_method: None,
            portals: None,
            dynamic: None,
            sql_calls: None,
            row_number: None,
            memberships: None,
            working_rows: None,
            relations: None,
            enums: None,
            routines: None,
            allow_in_place_tablespaces: self.allow_in_place_tablespaces,
            scans: self.scans,
            check_function_bodies: self.check_function_bodies,
            self_grant: u8::from(self.self_grant.contains("set"))
                + 2 * u8::from(self.self_grant.contains("inherit")),
            password_policy: super::password::Policy {
                md5: self.password_encryption == "md5",
                warn: self.md5_password_warnings,
                iterations: self
                    .scram_iterations
                    .parse()
                    .expect("validated SCRAM iteration count"),
            },
            statement_deadline: None,
            statement_timestamp: None,
            transaction_timestamp: None,
            timezone: super::timezone::TimeZone::from_setting(&self.timezone)
                .expect("validated timezone setting"),
            bytea_escape: self.bytea_output == "escape",
            standard_interval: self.interval_style == "sql_standard",
            iso_interval: self.interval_style == "iso_8601",
            abbreviation_set: self.abbreviation_set,
            verbose_interval: self.interval_style == "postgres_verbose",
            date_order: order,
            date_style: match style {
                "Postgres" => Style::Postgres(order),
                "SQL" => Style::Sql(order),
                "German" => Style::German,
                _ => Style::Iso,
            },
            extra_float_digits: self
                .extra_float_digits
                .parse()
                .expect("validated numeric setting"),
        }
    }
    pub fn canonical_name(name: &str) -> Result<&'static str> {
        match name.to_ascii_lowercase().as_str() {
            "max_identifier_length" => Ok("max_identifier_length"),
            "synchronous_commit" => Ok("synchronous_commit"),
            "default_tablespace" => Ok("default_tablespace"),
            "default_toast_compression" => Ok("default_toast_compression"),
            "default_table_access_method" => Ok("default_table_access_method"),
            "plan_cache_mode" => Ok("plan_cache_mode"),
            "composite_type_mismatch" => Ok("composite_type_mismatch"),
            "client_min_messages" => Ok("client_min_messages"),
            "lc_numeric" => Ok("lc_numeric"),
            "client_encoding" => Ok("client_encoding"),
            "check_function_bodies" => Ok("check_function_bodies"),
            "xmloption" => Ok("xmloption"),
            "allow_in_place_tablespaces" => Ok("allow_in_place_tablespaces"),
            "max_parallel_workers" => Ok("max_parallel_workers"),
            "max_parallel_workers_per_gather" => Ok("max_parallel_workers_per_gather"),
            "min_parallel_table_scan_size" => Ok("min_parallel_table_scan_size"),
            "parallel_setup_cost" => Ok("parallel_setup_cost"),
            "jit_above_cost" => Ok("jit_above_cost"),
            "parallel_tuple_cost" => Ok("parallel_tuple_cost"),
            "max_parallel_maintenance_workers" => Ok("max_parallel_maintenance_workers"),
            "min_parallel_index_scan_size" => Ok("min_parallel_index_scan_size"),
            "gin_fuzzy_search_limit" => Ok("gin_fuzzy_search_limit"),
            "block_size" => Ok("block_size"),
            "temp_buffers" => Ok("temp_buffers"),
            "work_mem" => Ok("work_mem"),
            "maintenance_work_mem" => Ok("maintenance_work_mem"),
            key if planner::preference(key).is_some() => Ok(planner::preference(key).unwrap().0),
            "row_security" => Ok("row_security"),
            "standard_conforming_strings" => Ok("standard_conforming_strings"),
            "escape_string_warning" => Ok("escape_string_warning"),
            "intervalstyle" => Ok("IntervalStyle"),
            "timezone" => Ok("TimeZone"),
            "timezone_abbreviations" => Ok("timezone_abbreviations"),
            "datestyle" => Ok("DateStyle"),
            "search_path" => Ok("search_path"),
            "createrole_self_grant" => Ok("createrole_self_grant"),
            "password_encryption" => Ok("password_encryption"),
            "scram_iterations" => Ok("scram_iterations"),
            "md5_password_warnings" => Ok("md5_password_warnings"),
            "extra_float_digits" => Ok("extra_float_digits"),
            "bytea_output" => Ok("bytea_output"),
            "statement_timeout" => Ok("statement_timeout"),
            "transaction_timeout" => Ok("transaction_timeout"),
            "lock_timeout" => Ok("lock_timeout"),
            "idle_in_transaction_session_timeout" => Ok("idle_in_transaction_session_timeout"),
            _ => Err(SqlError::new(
                "42704",
                format!("unrecognized configuration parameter \"{name}\""),
            )),
        }
    }

    pub fn get(&self, name: &str) -> Result<(&'static str, String)> {
        let canonical = Self::canonical_name(name)?;
        let value = match canonical {
            "max_identifier_length" => {
                return Ok((canonical, (super::types::Type::Name.size() - 1).to_string()));
            }
            "synchronous_commit" => &self.synchronous_commit,
            "default_tablespace" => &self.default_tablespace,
            "default_toast_compression" => "pglz",
            "default_table_access_method" => &self.default_method,
            "plan_cache_mode" => self.plan_cache_mode,
            "composite_type_mismatch" => self.composite_type_mismatch,
            "client_min_messages" => &self.client_min_messages,
            "lc_numeric" => self.lc_numeric,
            "client_encoding" => self.client_encoding,
            "xmloption" => &self.xmloption,
            "allow_in_place_tablespaces" => {
                if self.allow_in_place_tablespaces {
                    "on"
                } else {
                    "off"
                }
            }
            "max_parallel_workers"
            | "max_parallel_workers_per_gather"
            | "min_parallel_table_scan_size"
            | "parallel_setup_cost"
            | "parallel_tuple_cost"
            | "jit_above_cost"
            | "max_parallel_maintenance_workers"
            | "min_parallel_index_scan_size"
            | "gin_fuzzy_search_limit"
            | "maintenance_work_mem"
            | "block_size"
            | "temp_buffers"
            | "work_mem" => {
                return Ok((
                    canonical,
                    self.scans.value(canonical).expect("planner parameter"),
                ));
            }
            "enable_hashjoin" => {
                if self.scans.hashjoin {
                    "on"
                } else {
                    "off"
                }
            }
            "enable_hashagg" => {
                if self.scans.hashagg {
                    "on"
                } else {
                    "off"
                }
            }
            "enable_seqscan" => {
                if self.scans.seqscan {
                    "on"
                } else {
                    "off"
                }
            }
            "enable_indexscan" => {
                if self.scans.indexscan {
                    "on"
                } else {
                    "off"
                }
            }
            "enable_indexonlyscan" => {
                if self.scans.indexonlyscan {
                    "on"
                } else {
                    "off"
                }
            }
            "enable_bitmapscan" => {
                if self.scans.bitmapscan {
                    "on"
                } else {
                    "off"
                }
            }
            key if planner::preference(key).is_some() => {
                if self
                    .preferences
                    .get(key)
                    .copied()
                    .unwrap_or_else(|| planner::preference(key).unwrap().3)
                {
                    "on"
                } else {
                    "off"
                }
            }
            "row_security" => {
                if self.row_security {
                    "on"
                } else {
                    "off"
                }
            }
            "check_function_bodies" => {
                if self.check_function_bodies {
                    "on"
                } else {
                    "off"
                }
            }
            "standard_conforming_strings" => &self.standard_conforming_strings,
            "escape_string_warning" => {
                if self.escape_string_warning {
                    "on"
                } else {
                    "off"
                }
            }
            "IntervalStyle" => &self.interval_style,
            "TimeZone" => &self.timezone,
            "timezone_abbreviations" => self.abbreviation_set.name(),
            "DateStyle" => &self.date_style,
            "search_path" => &self.search_path,
            "createrole_self_grant" => &self.self_grant,
            "password_encryption" => self.password_encryption,
            "scram_iterations" => &self.scram_iterations,
            "md5_password_warnings" => {
                if self.md5_password_warnings {
                    "on"
                } else {
                    "off"
                }
            }
            "extra_float_digits" => &self.extra_float_digits,
            "bytea_output" => &self.bytea_output,
            "statement_timeout" => &self.statement_timeout.display,
            "transaction_timeout" => "0",
            "lock_timeout" => &self.lock_timeout.display,
            "idle_in_transaction_session_timeout" => &self.idle_transaction_timeout.display,
            _ => unreachable!("canonical settings name"),
        };
        Ok((canonical, value.to_owned()))
    }

    pub fn assign(&mut self, name: &str, value: &str) -> Result<()> {
        let name = Self::canonical_name(name)?;
        let lower = value.trim().to_ascii_lowercase();
        let invalid = || {
            SqlError::new(
                "22023",
                format!("invalid value for parameter \"{name}\": \"{value}\""),
            )
        };
        match name {
            "max_identifier_length" => {
                return Err(SqlError::new(
                    "55P02",
                    "parameter \"max_identifier_length\" cannot be changed",
                ));
            }
            "synchronous_commit" => {
                // Durable commits always flush local WAL before acknowledgement.
                self.synchronous_commit = match value.to_ascii_lowercase().as_str() {
                    "on" | "true" | "yes" | "1" => "on",
                    "local" => "local",
                    "remote_write" | "remote_apply" | "off" | "false" | "no" | "0" => {
                        return Err(SqlError::new(
                            "0A000",
                            "only synchronous local commits are supported",
                        ));
                    }
                    _ => {
                        return Err(invalid().hint(
                            "Available values: local, remote_write, remote_apply, on, off.",
                        ));
                    }
                }
                .into();
            }
            "jit_above_cost" => {
                let n = value.trim().parse::<f64>().map_err(|_| invalid())?;
                if !(-1.0..=f64::MAX).contains(&n) {
                    return Err(invalid());
                }
                self.scans.jit_above_cost = n.to_bits();
            }
            "parallel_setup_cost" | "parallel_tuple_cost" => {
                let n = value.trim().parse::<f64>().map_err(|_| invalid())?;
                if !(0.0..=f64::from(f32::MAX)).contains(&n) {
                    return Err(invalid());
                }
                if name == "parallel_setup_cost" {
                    self.scans.setup_cost = n.to_bits()
                } else {
                    self.scans.tuple_cost = n.to_bits()
                }
            }
            "gin_fuzzy_search_limit" => {
                let n = value.trim().parse::<i32>().map_err(|_| invalid())?;
                self.scans.gin_fuzzy_search_limit = u32::try_from(n).map_err(|_| invalid())?;
            }
            "max_parallel_workers"
            | "max_parallel_workers_per_gather"
            | "max_parallel_maintenance_workers" => {
                let workers = value.trim().parse::<i64>().map_err(|_| invalid())?;
                if !(0..=1024).contains(&workers) {
                    return Err(SqlError::new(
                        "22023",
                        format!(
                            "{workers} is outside the valid range for parameter \"{name}\" (0 .. 1024)"
                        ),
                    ));
                }
                if name == "max_parallel_workers" {
                    self.scans.parallel_workers = workers as u16
                } else if name == "max_parallel_workers_per_gather" {
                    self.scans.gather_workers = workers as u16
                } else {
                    self.scans.maintenance_workers = workers as u16;
                }
            }
            "block_size" => {
                return Err(SqlError::new(
                    "55P02",
                    "parameter \"block_size\" cannot be changed",
                ));
            }
            "min_parallel_table_scan_size"
            | "min_parallel_index_scan_size"
            | "maintenance_work_mem"
            | "temp_buffers"
            | "work_mem" => {
                let value = value.trim();
                let blocks = name.starts_with("min_parallel_") || name == "temp_buffers";
                let (digits, multiplier) = if let Some(n) = value.strip_suffix("MB") {
                    (n, 1024)
                } else if let Some(n) = value.strip_suffix("GB") {
                    (n, 1048576)
                } else {
                    let suffix = value.strip_suffix("kB");
                    (
                        suffix.unwrap_or(value),
                        if blocks && suffix.is_none() { 8 } else { 1 },
                    )
                };
                let kb = digits
                    .trim()
                    .parse::<i64>()
                    .ok()
                    .and_then(|n| n.checked_mul(multiplier))
                    .ok_or_else(invalid)?;
                if blocks {
                    if name == "temp_buffers" {
                        let pages = (kb as f64 / 8.0).round_ties_even() as i64;
                        if !(100..=1073741823).contains(&pages) {
                            return Err(SqlError::new(
                                "22023",
                                format!(
                                    "{pages} 8kB is outside the valid range for parameter \"{name}\" (100 8kB .. 1073741823 8kB)"
                                ),
                            ));
                        }
                        self.scans.temp_buffers = pages as u32;
                        return Ok(());
                    }
                    if !(0..=2147483647i64 * 8).contains(&kb) {
                        return Err(invalid());
                    }
                    let blocks = (kb as f64 / 8.0).round_ties_even() as u32;
                    if name == "min_parallel_table_scan_size" {
                        self.scans.min_table_blocks = blocks
                    } else {
                        self.scans.min_index_blocks = blocks
                    }
                    return Ok(());
                }
                let maintenance = name == "maintenance_work_mem";
                let min = 64;
                if !(min..=2147483647).contains(&kb) {
                    return Err(SqlError::new(
                        "22023",
                        format!(
                            "{kb} kB is outside the valid range for parameter \"{name}\" ({min} kB .. 2147483647 kB)"
                        ),
                    ));
                }
                if maintenance {
                    self.scans.maintenance_work_mem_kb = kb as u32;
                } else {
                    self.scans.work_mem_kb = kb as u32;
                }
            }
            "default_tablespace" => {
                // Both choices use the database's sole native storage location.
                if !matches!(value, "" | "pg_default") {
                    return Err(SqlError::new(
                        "0A000",
                        "only database-default storage placement is supported",
                    ));
                }
                self.default_tablespace = value.into();
            }
            "default_toast_compression" => {
                if !value.eq_ignore_ascii_case("pglz") {
                    return Err(invalid().hint("Available values: pglz."));
                }
            }
            "default_table_access_method" => {
                if value.is_empty() {
                    return Err(
                        invalid().detail("\"default_table_access_method\" cannot be empty.")
                    );
                }
                if value != "heap" {
                    if super::type_metadata::ACCESS_METHODS
                        .iter()
                        .any(|m| m.1 == value && m.3 == b'i')
                    {
                        return Err(SqlError::new(
                            "55000",
                            format!("access method \"{value}\" is not of type TABLE"),
                        ));
                    }
                    return Err(invalid()
                        .detail(format!("Table access method \"{value}\" does not exist.")));
                }
                self.default_method = value.to_owned();
            }
            "xmloption" => {
                let mode = value.to_ascii_lowercase();
                if !matches!(mode.as_str(), "content" | "document") {
                    return Err(invalid().hint("Available values: content, document."));
                }
                self.xmloption = mode;
            }
            key if matches!(
                key,
                "allow_in_place_tablespaces"
                    | "md5_password_warnings"
                    | "check_function_bodies"
                    | "row_security"
                    | "standard_conforming_strings"
                    | "escape_string_warning"
            ) || planner::preference(key).is_some() =>
            {
                let parsed = match value.to_ascii_lowercase().as_str() {
                    "t" | "tr" | "tru" | "true" | "y" | "ye" | "yes" | "on" | "1" => true,
                    "f" | "fa" | "fal" | "fals" | "false" | "n" | "no" | "of" | "off" | "0" => {
                        false
                    }
                    _ => {
                        return Err(SqlError::new(
                            "22023",
                            format!("parameter \"{name}\" requires a Boolean value"),
                        ));
                    }
                };
                match name {
                    "allow_in_place_tablespaces" => self.allow_in_place_tablespaces = parsed,
                    "md5_password_warnings" => self.md5_password_warnings = parsed,
                    "check_function_bodies" => self.check_function_bodies = parsed,
                    "row_security" => self.row_security = parsed,
                    "standard_conforming_strings" => {
                        self.standard_conforming_strings = if parsed { "on" } else { "off" }.into()
                    }
                    "escape_string_warning" => self.escape_string_warning = parsed,
                    "enable_hashagg" => self.scans.hashagg = parsed,
                    "enable_hashjoin" => self.scans.hashjoin = parsed,
                    "enable_seqscan" => self.scans.seqscan = parsed,
                    "enable_indexscan" => self.scans.indexscan = parsed,
                    "enable_indexonlyscan" => self.scans.indexonlyscan = parsed,
                    "enable_bitmapscan" => self.scans.bitmapscan = parsed,
                    _ => {
                        self.preferences.insert(name, parsed);
                    }
                }
            }
            "client_encoding" => {
                self.client_encoding = Self::encoding_name(value).ok_or_else(|| {
                    SqlError::new(
                        "0A000",
                        "only UTF8, LATIN1 and EUC_JP client encodings are supported",
                    )
                })?;
            }
            "transaction_timeout" => {
                if timeout::Timeout::parse(name, value)?.millis != 0 {
                    return Err(SqlError::new(
                        "0A000",
                        "enabled transaction_timeout is not supported",
                    ));
                }
            }
            "lock_timeout" => self.lock_timeout = timeout::Timeout::parse(name, value)?,
            "idle_in_transaction_session_timeout" => {
                self.idle_transaction_timeout = timeout::Timeout::parse(name, value)?
            }
            "statement_timeout" => self.statement_timeout = timeout::Timeout::parse(name, value)?,
            "bytea_output" => {
                if !["hex", "escape"].contains(&lower.as_str()) {
                    return Err(invalid().hint("Available values: escape, hex."));
                }
                self.bytea_output = lower;
            }
            "createrole_self_grant" => {
                let mut flags = Vec::new();
                if !lower.is_empty() {
                    for s in lower.split(',').map(str::trim) {
                        if !matches!(s, "set" | "inherit") || flags.contains(&s) {
                            return Err(invalid());
                        }
                        flags.push(s)
                    }
                }
                self.self_grant = flags.join(", ")
            }
            "password_encryption" => {
                self.password_encryption = match lower.as_str() {
                    "md5" => "md5",
                    "scram-sha-256" => "scram-sha-256",
                    _ => return Err(invalid().hint("Available values: md5, scram-sha-256.")),
                }
            }
            "scram_iterations" => {
                let n = value
                    .parse::<u32>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(invalid)?;
                if n > super::password::MAX_ITERATIONS {
                    return Err(SqlError::new("54000", "SCRAM iteration limit exceeded"));
                }
                self.scram_iterations = n.to_string();
            }
            "extra_float_digits" => {
                let number: i32 = value.trim().parse().map_err(|_| {
                    SqlError::new(
                        "22023",
                        format!("invalid value for parameter \"extra_float_digits\": \"{value}\""),
                    )
                })?;
                if !(-15..=3).contains(&number) {
                    return Err(SqlError::new(
                        "22023",
                        format!(
                            "{number} is outside the valid range for parameter \"extra_float_digits\" (-15 .. 3)"
                        ),
                    ));
                }
                self.extra_float_digits = number.to_string();
            }

            "lc_numeric" => {
                // Both supported locales use the formatter's decimal point and comma grouping.
                self.lc_numeric = match value {
                    "C" => "C",
                    "POSIX" => "POSIX",
                    _ => return Err(invalid()),
                };
            }
            "composite_type_mismatch" => {
                if self
                    .role
                    .as_ref()
                    .or(self.authorization.as_ref())
                    .is_some_and(|(_, id)| *id != 10)
                {
                    return Err(SqlError::new(
                        "42501",
                        "permission denied to set parameter \"composite_type_mismatch\"",
                    ));
                }
                self.composite_type_mismatch = match lower.as_str() {
                    "error" => "error",
                    "warn" => "warn",
                    "disabled" => "disabled",
                    _ => return Err(invalid().hint("Available values: error, warn, disabled.")),
                }
            }
            "plan_cache_mode" => {
                self.plan_cache_mode = match lower.as_str() {
                    "auto" => "auto",
                    "force_custom_plan" => "force_custom_plan",
                    "force_generic_plan" => "force_generic_plan",
                    _ => {
                        return Err(invalid().hint(
                            "Available values: auto, force_generic_plan, force_custom_plan.",
                        ));
                    }
                }
            }
            "client_min_messages" => {
                if ![
                    "debug5", "debug4", "debug3", "debug2", "debug1", "debug", "log", "info",
                    "notice", "warning", "error",
                ]
                .contains(&lower.as_str())
                {
                    return Err(invalid());
                }
                self.client_min_messages = if lower == "debug" {
                    "debug2".into()
                } else {
                    lower
                };
            }
            "IntervalStyle" => {
                if !["postgres", "postgres_verbose", "sql_standard", "iso_8601"]
                    .contains(&lower.as_str())
                {
                    return Err(invalid());
                }
                self.interval_style = lower;
            }
            "timezone_abbreviations" => {
                self.abbreviation_set = match value {
                    "Default" => super::timezone::Abbreviations::Default,
                    "Australia" => super::timezone::Abbreviations::Australia,
                    "India" => super::timezone::Abbreviations::India,
                    _ => return Err(invalid()),
                };
            }
            "TimeZone" => {
                self.timezone = super::timezone::TimeZone::from_setting(value.trim())
                    .ok_or_else(|| {
                        if lower.parse::<f64>().is_ok_and(|n| !n.is_finite()) {
                            invalid().detail("UTC timezone offset is out of range.")
                        } else {
                            SqlError::new("0A000", "unsupported session time zone")
                        }
                    })?
                    .setting();
            }
            "DateStyle" => {
                let mut style = None;
                let mut order = None;
                for part in lower.split(',').map(str::trim) {
                    let (slot, option) = match part {
                        "iso" => (&mut style, "ISO"),
                        "postgres" => (&mut style, "Postgres"),
                        "sql" => (&mut style, "SQL"),
                        "german" => (&mut style, "German"),
                        "mdy" | "us" | "noneuro" | "noneuropean" => (&mut order, "MDY"),
                        "dmy" | "euro" | "european" => (&mut order, "DMY"),
                        "ymd" => (&mut order, "YMD"),
                        _ => return Err(invalid()),
                    };
                    if slot.replace(option).is_some_and(|old| old != option) {
                        return Err(invalid());
                    }
                }
                let (previous_style, previous_order) = self
                    .date_style
                    .split_once(", ")
                    .expect("validated DateStyle");
                let order = order.unwrap_or(if style == Some("German") {
                    "DMY"
                } else {
                    previous_order
                });
                let style = style.unwrap_or(previous_style);
                self.date_style = format!("{style}, {order}");
            }
            "search_path" => {
                let normalized = value
                    .split(',')
                    .map(str::trim)
                    .collect::<Vec<_>>()
                    .join(", ");
                let named = normalized.split(", ").count() <= 2
                    && normalized.split(", ").all(|s| {
                        !s.is_empty()
                            && s.len() <= 63
                            && s.chars()
                                .all(|c| c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit())
                            && !s.starts_with("pg_")
                    });
                if !named
                    && ![
                        "",
                        "\"\"",
                        "pg_catalog",
                        "public",
                        "\"$user\", public",
                        "pg_temp",
                        "pg_temp, public",
                        "public, pg_temp",
                    ]
                    .contains(&normalized.as_str())
                {
                    return Err(SqlError::new("0A000", "unsupported search_path list"));
                }
                self.search_path = if normalized.is_empty() {
                    value.to_owned()
                } else {
                    normalized
                };
            }
            _ => unreachable!("canonical settings name"),
        }
        Ok(())
    }

    pub fn reset(&mut self, name: Option<&str>, defaults: &Self) -> Result<()> {
        if let Some(name) = name {
            let (_, value) = defaults.get(name)?;
            self.assign(name, &value)
        } else {
            // RESET ALL leaves both the session identity and SET ROLE intact.
            *self = Self {
                role: self.role.clone(),
                authorization: self.authorization.clone(),
                ..defaults.clone()
            };
            Ok(())
        }
    }

    pub fn parameter_status(&self) -> Vec<(&'static str, &str)> {
        vec![
            ("client_encoding", self.client_encoding),
            ("DateStyle", &self.date_style),
            ("IntervalStyle", &self.interval_style),
            ("TimeZone", &self.timezone),
            (
                "standard_conforming_strings",
                &self.standard_conforming_strings,
            ),
            ("search_path", &self.search_path),
        ]
    }

    pub fn allows_notice(&self, severity: &str) -> bool {
        if ["INFO", "ERROR", "FATAL", "PANIC"].contains(&severity) {
            return true;
        }
        fn rank(value: &str) -> u8 {
            match value {
                "debug5" => 0,
                "debug4" => 1,
                "debug3" => 2,
                "debug2" => 3,
                "debug1" | "debug" => 4,
                "log" => 5,
                "info" => 6,
                "notice" => 7,
                "warning" => 8,
                _ => 9,
            }
        }
        rank(&severity.to_ascii_lowercase()) >= rank(&self.client_min_messages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_defaults_reject_alternatives_without_changing_state() {
        let mut settings = Settings::default();
        assert_eq!(settings.get("default_tablespace").unwrap().1, "");
        assert_eq!(
            settings.get("default_table_access_method").unwrap().1,
            "heap"
        );
        settings.assign("default_tablespace", "pg_default").unwrap();
        let before = settings.clone();
        for value in [
            "pg_global",
            "missing",
            "PG_DEFAULT",
            " pg_default",
            "pg_default ",
        ] {
            assert_eq!(
                settings
                    .assign("default_tablespace", value)
                    .unwrap_err()
                    .code,
                "0A000"
            );
            assert_eq!(settings, before);
        }
        for value in ["btree", "missing", "HEAP", " heap", "heap "] {
            assert_eq!(
                settings
                    .assign("default_table_access_method", value)
                    .unwrap_err()
                    .code,
                if value == "btree" { "55000" } else { "22023" }
            );
            assert_eq!(settings, before);
        }
        assert_eq!(
            settings
                .assign("default_table_access_method", "")
                .unwrap_err()
                .code,
            "22023"
        );
        assert_eq!(settings, before);
        assert!(
            !settings
                .parameter_status()
                .iter()
                .any(|(name, _)| name.starts_with("default_"))
        );
    }

    #[test]
    fn setting_syntax_retains_scope_defaults_and_literal_values() {
        use super::super::parser::{Statement, parse};
        let cases = [
            (
                "SET LOCAL TimeZone TO 'UTC'",
                SettingsCommand::Set {
                    local: true,
                    name: "timezone".into(),
                    value: Some("UTC".into()),
                },
            ),
            (
                "SET SESSION IntervalStyle = DEFAULT",
                SettingsCommand::Set {
                    local: false,
                    name: "intervalstyle".into(),
                    value: None,
                },
            ),
            (
                "SET TIME ZONE 'America/Los_Angeles'",
                SettingsCommand::Set {
                    local: false,
                    name: "timezone".into(),
                    value: Some("America/Los_Angeles".into()),
                },
            ),
            (
                "SET search_path TO \"$user\", public",
                SettingsCommand::Set {
                    local: false,
                    name: "search_path".into(),
                    value: Some("\"$user\", public".into()),
                },
            ),
            (
                "SHOW DateStyle",
                SettingsCommand::Show {
                    name: "datestyle".into(),
                },
            ),
            ("RESET ALL", SettingsCommand::Reset { name: None }),
        ];
        for (sql, expected) in cases {
            let Statement::Setting(command) = parse(sql).unwrap() else {
                panic!("expected setting statement");
            };
            assert_eq!(command, expected);
        }
        assert!(parse("SET timezone = 'UTC'; DROP TABLE t").is_err());
        let Statement::Setting(SettingsCommand::Set { value, .. }) =
            parse("SET timezone = 'UTC; DROP TABLE t'").unwrap()
        else {
            panic!("expected literal setting");
        };
        assert_eq!(value.as_deref(), Some("UTC; DROP TABLE t"));
    }

    #[test]
    fn validated_settings_preserve_state_on_error_and_reset_to_startup_defaults() {
        let mut defaults = Settings::default();
        defaults.assign("TimeZone", "America/Los_Angeles").unwrap();
        let mut current = defaults.clone();
        current.assign("TimeZone", "UTC").unwrap();
        current.assign("DateStyle", "Postgres, MDY").unwrap();
        let before = current.clone();
        assert_eq!(
            current.assign("DateStyle", "DMY, MDY").unwrap_err().code,
            "22023"
        );
        assert_eq!(
            current
                .assign("standard_conforming_strings", "invalid")
                .unwrap_err()
                .code,
            "22023"
        );
        assert_eq!(
            current.assign("IntervalStyle", "invalid").unwrap_err().code,
            "22023"
        );
        assert_eq!(
            current.assign("missing_setting", "on").unwrap_err().code,
            "42704"
        );
        assert_eq!(current, before);
        current.reset(Some("timezone"), &defaults).unwrap();
        assert_eq!(
            current.get("TIMEZONE").unwrap(),
            ("TimeZone", "America/Los_Angeles".into())
        );
        current.reset(None, &defaults).unwrap();
        assert_eq!(current, defaults);
    }

    #[test]
    fn statement_timeout_tracks_valid_durations_and_resets() {
        let mut settings = Settings::default();
        for (input, millis) in [("0", 0), ("+0", 0), ("0ms", 0), ("1h", 3600000), ("25", 25)] {
            settings.assign("STATEMENT_TIMEOUT", input).unwrap();
            assert_eq!(settings.statement_timeout_millis(), millis);
        }
        let before = settings.clone();
        for value in ["-1", "", "+", "NaN", "off", "0; SELECT 1"] {
            assert_eq!(
                settings
                    .assign("statement_timeout", value)
                    .unwrap_err()
                    .code,
                "22023"
            );
            assert_eq!(settings, before);
        }
        settings
            .reset(Some("statement_timeout"), &Settings::default())
            .unwrap();
        assert_eq!(settings.get("statement_timeout").unwrap().1, "0");
        assert!(
            !settings
                .parameter_status()
                .iter()
                .any(|(name, _)| *name == "statement_timeout")
        );
    }

    #[test]
    fn transaction_timeout_rejects_enabled_values_without_changing_settings() {
        let mut settings = Settings::default();
        settings.assign("lock_timeout", "100ms").unwrap();
        settings
            .assign("idle_in_transaction_session_timeout", "200ms")
            .unwrap();
        let original = settings.clone();
        for value in ["0", "+0", "0ms", "0s", "0x0", "500us", "-500us"] {
            settings.assign("transaction_timeout", value).unwrap();
            assert_eq!(settings.get("transaction_timeout").unwrap().1, "0");
        }
        for value in ["1", "1s", "501us", "2147483647"] {
            assert_eq!(
                settings
                    .assign("transaction_timeout", value)
                    .unwrap_err()
                    .code,
                "0A000"
            );
        }
        assert_eq!(
            settings
                .assign("transaction_timeout", "-1")
                .unwrap_err()
                .code,
            "22023"
        );
        settings
            .reset(Some("transaction_timeout"), &Settings::default())
            .unwrap();
        assert_eq!(settings, original);
    }

    #[test]
    fn utf8_encoding_aliases_are_bounded_and_rejection_preserves_state() {
        let mut settings = Settings::default();
        for value in [
            "UTF8",
            "utf-8",
            "UNICODE",
            "u_t_f_8",
            " Utf 8 ",
            "u.n.i.c.o.d.e",
        ] {
            assert!(Settings::supports_client_encoding(value));
            settings.assign("CLIENT_ENCODING", value).unwrap();
            assert_eq!(
                settings.get("client_encoding").unwrap().1,
                if value == "UNICODE" {
                    "UNICODE"
                } else {
                    "UTF8"
                }
            );
        }
        assert!(Settings::supports_client_encoding(&format!(
            "UTF8{}",
            "-".repeat(59)
        )));
        let before = settings.clone();
        for value in ["LATIN2", "SQL_ASCII", "UTF16", "", "nonsense", "UTF8\0junk"] {
            assert!(!Settings::supports_client_encoding(value));
            assert_eq!(
                settings.assign("client_encoding", value).unwrap_err().code,
                "0A000"
            );
            assert_eq!(settings, before);
        }
        assert!(!Settings::supports_client_encoding(&format!(
            "UTF8{}",
            "-".repeat(60)
        )));
        settings
            .reset(Some("client_encoding"), &Settings::default())
            .unwrap();
        assert_eq!(settings, before);
        assert!(
            settings
                .parameter_status()
                .contains(&("client_encoding", "UTF8"))
        );
    }

    #[test]
    fn message_threshold_filters_notices_but_never_errors_or_info() {
        let mut settings = Settings::default();
        assert!(settings.allows_notice("NOTICE"));
        assert!(!settings.allows_notice("DEBUG"));
        settings.assign("client_min_messages", "warning").unwrap();
        assert!(!settings.allows_notice("NOTICE"));
        assert!(settings.allows_notice("WARNING"));
        settings.assign("client_min_messages", "error").unwrap();
        assert!(!settings.allows_notice("WARNING"));
        for severity in ["INFO", "ERROR", "FATAL", "PANIC"] {
            assert!(settings.allows_notice(severity));
        }
        assert!(
            settings
                .parameter_status()
                .iter()
                .any(|(name, _)| *name == "search_path")
        );
        assert!(
            !settings
                .parameter_status()
                .iter()
                .any(|(name, _)| *name == "client_min_messages")
        );
    }
}
