mod process;
mod source;

use anyhow::{Context, Result, bail, ensure};
use process::{Invocation, Process, command, run};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Deserialize)]
struct PinFile {
    postgresql: Pin,
}
#[derive(Deserialize, Serialize)]
struct Pin {
    version: String,
    source_sha256: String,
    source_directory: String,
    schedule: String,
}
#[derive(Deserialize)]
struct Manifest {
    version: String,
    source_sha256: String,
    source: String,
    files: BTreeMap<String, String>,
}
#[derive(Serialize)]
struct TestResult {
    name: String,
    status: String,
    raw_status: String,
    qualified_pass: bool,
    unmet_prerequisites: Vec<String>,
    score_exclusion_reason: Option<String>,
    dependency_audit: String,
    possible_c_dependency: bool,
    schedule_stage: usize,
    prerequisite_tests: Vec<String>,
    squeal_blockers: Vec<String>,
}
#[derive(Serialize)]
struct Report {
    format_version: u32,
    engine: String,
    origin: String,
    success: bool,
    error: Option<String>,
    upstream: Pin,
    engine_revision: String,
    dirty: bool,
    profile: String,
    selected: Vec<String>,
    tests: Vec<TestResult>,
    source_verified: bool,
    tool_manifest_sha256: Option<String>,
    locale: String,
    encoding: String,
    timezone: String,
    date_style: String,
    interval_style: String,
    endpoint: Option<String>,
    server_program: Option<String>,
    server_args: Vec<String>,
    elapsed_ms: u128,
    invocations: Vec<Invocation>,
    squeal_upstream_passes: usize,
    raw_output_matches: usize,
    regression_completed: bool,
    regression_working_directory: Option<String>,
    database_provisioning: String,
    storage_mode: String,
    server_sha256: Option<String>,
}

struct Options {
    reference: Option<PathBuf>,
    engine: String,
    profile: String,
    timeout: Duration,
    negative: bool,
    in_memory: bool,
    server: Option<PathBuf>,
}

fn options() -> Result<Options> {
    let mut args = std::env::args().skip(1);
    ensure!(
        args.next().as_deref() == Some("run"),
        "usage: squeal-regress run --engine reference|squeal [--profile standalone|NAME|test_setup|core|core-diagnostic|transactions-probe] [--reference-build PATH] [--timeout-secs N] [--negative-control] [--in-memory] [--server PATH]"
    );
    let mut opt = Options {
        reference: None,
        engine: String::new(),
        profile: "boolean".into(),
        timeout: Duration::from_secs(120),
        negative: false,
        in_memory: false,
        server: None,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--reference-build" => {
                opt.reference = Some(PathBuf::from(
                    args.next().context("missing reference build path")?,
                ))
            }
            "--engine" => opt.engine = args.next().context("missing engine")?,
            "--profile" => opt.profile = args.next().context("missing profile")?,
            "--timeout-secs" => {
                opt.timeout = Duration::from_secs(args.next().context("missing timeout")?.parse()?)
            }
            "--in-memory" => opt.in_memory = true,
            "--negative-control" => opt.negative = true,
            "--server" => {
                opt.server = Some(PathBuf::from(args.next().context("missing server path")?))
            }
            _ => bail!("unknown argument: {arg}; external endpoints are not supported"),
        }
    }
    ensure!(
        ["reference", "squeal"].contains(&opt.engine.as_str()),
        "choose --engine reference or --engine squeal explicitly"
    );
    ensure!(
        standalone_audit(&opt.profile).is_some()
            || [
                "standalone",
                "test_setup",
                "core",
                "core-diagnostic",
                "transactions-probe"
            ]
            .contains(&opt.profile.as_str()),
        "unknown profile"
    );
    ensure!(
        opt.profile != "core-diagnostic" || opt.engine == "squeal",
        "core-diagnostic requires --engine squeal"
    );
    ensure!(
        !opt.in_memory || opt.engine == "squeal",
        "--in-memory requires --engine squeal"
    );
    ensure!(!opt.timeout.is_zero(), "timeout must be positive");
    ensure!(
        !opt.negative || standalone_audit(&opt.profile).is_some(),
        "negative control supports only individual standalone profiles"
    );
    ensure!(
        opt.engine != "squeal" || opt.server.is_some(),
        "Squeal mode requires an explicit --server executable"
    );
    Ok(opt)
}

fn digest(path: &Path) -> Result<String> {
    let mut file = File::open(path).with_context(|| format!("read {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let size = file.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        hasher.update(&buffer[..size]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(root)
        .output()?;
    ensure!(output.status.success(), "git failed");
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn standalone_audit(name: &str) -> Option<&'static str> {
    Some(match name {
        "drop_if_exists" => {
            "standalone: creates its own DROP targets using installed core resources"
        }
        "oidjoins" => {
            "standalone: reads only system catalog relationships, scheduled late for coverage"
        }
        "indirect_toast" => {
            "standalone: registers a pinned regression export and creates its own heap and trigger"
        }
        "xid" => "standalone: builds its own xid8 and snapshot tables",
        "portals_inflight" => "standalone: creates its range partitions and opens its own cursors",
        "gin" => "standalone: creates its own array tables, GIN indexes and PL/pgSQL functions",
        "create_type" => {
            "standalone: creates types, functions and tables with the pinned regression module and built-in catalogs"
        }
        "tuplesort" => "standalone: generates its own UUID and integer tables and indexes",
        "gist" => "standalone: generates all spatial and range data and creates every GiST index",
        "index_including_gist" => "standalone: builds and probes GiST indexes on its own box table",
        "alter_operator" => {
            "standalone: creates its own operator and support functions and checks their dependencies"
        }
        "collate.utf8" => {
            "standalone: uses builtin collations, local aliases and local text tables in UTF8"
        }
        "typed_table" => "standalone: creates its own type, typed tables and functions",
        "index_including" => "standalone: creates its own covering index tables and constraints",
        "inet" => "standalone: defines its own network address and index fixtures",
        "reloptions" => {
            "standalone: creates storage option fixtures and repairs its own catalog entries"
        }
        "hash_func" => "standalone: uses built-in hashes on literals and catalog values",
        "lock" => "standalone: creates its own schema, roles and locking fixtures",
        "functional_deps" => "standalone: uses local tables, views and a prepared statement",
        "xmlmap" => {
            "standalone: declares its own objects and tests mapping errors on the pinned no-libxml build"
        }
        "namespace" => "standalone: creates its own schemas and objects for namespace checks",
        "sysviews" => "standalone: reads built-in views using its own session objects",
        "partition_info" => {
            "standalone: creates and attaches the partition hierarchy and its indexes"
        }
        "replica_identity" => {
            "standalone: creates its own tables, indexes and constraints and reads built-in catalogs"
        }
        "copydml" => {
            "standalone: creates its own serial table, rules, trigger function and row triggers"
        }
        "case" => {
            "standalone: creates all tables, functions, operators and types used in conditional expressions"
        }
        "mvcc" => "standalone: rolls back all changes to a new table and index",
        "maintain_every" => "standalone: uses its own role and temporary inheritance hierarchy",
        "vacuum_parallel" => "standalone: builds and vacuums a new indexed table",
        "event_trigger_login" => {
            "standalone: creates a local event trigger and reconnects to the current database"
        }
        "hash_index" => {
            "standalone: loads hash.data from the pinned input directory into local tables"
        }
        "predicate" => "standalone: creates its own hierarchy and NOT NULL constraints",
        "uuid" => "standalone: generates UUID values and uses its own table and index",
        "money" => "standalone: exercises monetary operators on local values",
        "advisory_lock" => "standalone: uses this database and locks acquired by its own session",
        "bit" => "standalone: creates its own bit and varbit tables and inspects local defaults",
        "create_cast" => {
            "standalone: creates its scalar type and queries dependencies of its own casts"
        }
        "create_schema" => {
            "standalone: creates a local role and schema elements and describes each table"
        }
        "enum" => "standalone: defines its own enum types, domain, functions and related tables",
        "float4" => {
            "standalone: creates the real table and temporary conversion type used for round trips"
        }
        "roleattributes" => "standalone: creates its own roles and reads their attributes",
        "password" => {
            "standalone: creates local roles and examines password storage under session settings"
        }
        "box" => "standalone: builds its own box tables and compares spatial scans",
        "polygon" => "standalone: creates polygons and indexes from literals and generated rows",
        "tid" => "standalone: exercises tuple pointers with its own heap and views",
        "tidrangescan" => "standalone: builds a local heap for tuple range scans",
        "regproc" => "standalone: resolves registered aliases against builtin objects",
        "misc_sanity" => "standalone: checks bootstrap metadata and catalog invariants",
        "combocid" => "standalone: uses a session-local heap and transaction commands",
        "spgist" => "standalone: builds its own point, box, text and domain tables",
        "txid" => "standalone: exercises local transactions and snapshot literals",
        "drop_operator" => "standalone: creates and removes pairs of bigint comparison operators",
        "bitmapops" => "standalone: generates its own table and indexes and vacuums them",
        "security_label" => "standalone: creates and drops its own roles, domain and relations",
        "psql_crosstab" => "standalone: client pivots use only locally created tables",
        "create_table_like" => {
            "standalone: creates all LIKE sources, inheritance parents and foreign definitions and reads built-in catalogs"
        }
        "compression_pglz" => {
            "standalone: binds two private functions from the pinned regression library"
        }
        "create_function_c" => {
            "standalone: uses the pinned regression library and built-in diagnostics"
        }
        "boolean" => "standalone: creates and drops BOOLTBL1-4, no external tables or C modules",
        "async" => "standalone: session notification commands and built-in queue functions",
        "comments" => "standalone: six literal SELECTs with aliases and SQL comments",
        "md5" => "standalone: fourteen literal SELECTs over text and bytea",
        "circle" => "standalone: creates CIRCLE_TBL, uses its own rows and built-in geometry",
        "name" => "standalone: creates and drops NAME_TBL, uses a local anonymous block",
        "macaddr" => "standalone: creates and drops macaddr_data and its own indexes",
        "macaddr8" => "standalone: creates and drops macaddr8_data and its own indexes",
        "unicode" => "standalone: UTF8 database and built-in functions over literal VALUES",
        "delete" => "standalone: creates and drops delete_test with its own serial key and data",
        "infinite_recurse" => "standalone: creates its own recursive function and checks version()",
        "select_having" => "standalone: creates and drops test_having with its own ten rows",
        "select_implicit" => {
            "standalone: creates test_missing_target and supplies every row locally"
        }
        "init_privs" => "standalone: inspects initial ACLs and grants on built-in catalogs only",
        "copyencoding" => {
            "standalone: creates its own table and CSV file in the private results directory"
        }
        "json_encoding" => {
            "standalone: UTF8 literal JSON and JSONB expressions with no relation dependencies"
        }
        "psql_pipeline" => {
            "standalone: creates its own tables and exercises psql pipeline boundaries"
        }
        "pg_lsn" => {
            "standalone: creates PG_LSN_TBL and uses independent integer series for the plan"
        }
        "timetz" => {
            "standalone: creates its own table and a transaction-local view with explicit zone conversions"
        }
        "date" => "standalone: creates DATE_TBL and checks calendar values using session settings",
        "timestamp" => {
            "standalone: creates TIMESTAMP_TBL and uses built-in calendar functions and local series"
        }
        "time" => "standalone: creates TIME_TBL and uses built-in clock values and time zones",
        "dbsize" => "standalone: size formatting and parsing over literal input and VALUES",
        "create_misc" => {
            "standalone: creates its inheritance hierarchy and inspects its own pg_class rows"
        }
        "jsonpath" => "standalone: path literals and input validation over a literal array",
        "jsonpath_encoding" => "standalone: UTF8 JSONPath literals without relation dependencies",
        "create_aggregate" => {
            "standalone: builds local types, support functions and aggregates using only builtin inputs"
        }
        "truncate" => "standalone: creates its own tables, sequences, functions and triggers",
        "random" => {
            "standalone: defines local statistical test functions and generates samples without fixture tables"
        }
        "tsdicts" => {
            "standalone: builds its own dictionaries and configurations using installed resources"
        }
        "tstypes" => "standalone: text search expressions use builtins and literal inputs",
        "sanity_check" => "standalone: checks catalog invariants with no prerequisite user objects",
        "copyselect" => "standalone: creates the tables, view and data used by COPY queries",
        "numa" => "standalone: queries the built-in NUMA capability and allocations view",
        "oid" => {
            "standalone: creates and drops OID_TBL and validates literal OID and oidvector inputs"
        }
        "lseg" => "standalone: creates LSEG_TBL and uses built-in point and segment constructors",
        "line" => "standalone: creates LINE_TBL and uses built-in point and line operations",
        "path" => "standalone: creates PATH_TBL and reads only its own rows and literal inputs",
        "euc_kr" => {
            "standalone: UTF8 database, built-in conversion and POSITION over literal bytes"
        }
        _ => return None,
    })
}

fn dependencies(name: &str, prior: &[String]) -> (&'static str, Vec<String>) {
    if let Some(audit) = standalone_audit(name) {
        return (audit, vec![]);
    }
    if name == "compression" {
        return (
            "requires test_setup: defines fipshash(text) for generated compression inputs",
            vec!["test_setup".into()],
        );
    }
    if name == "amutils" {
        return (
            "requires geometry, create_index, create_index_spgist, hash_index, brin and their table fixtures",
            [
                "test_setup",
                "lseg",
                "line",
                "box",
                "path",
                "polygon",
                "circle",
                "geometry",
                "create_index",
                "create_index_spgist",
                "hash_index",
                "brin",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        );
    }
    if name == "create_index_spgist" {
        return (
            "requires test_setup: derives point and text heaps from tenk1 and road",
            vec!["test_setup".into()],
        );
    }
    if name == "create_index" {
        return (
            "requires test_setup: builds indexes on the numeric, road and geometric fixtures",
            vec!["test_setup".into()],
        );
    }
    if matches!(
        name,
        "select"
            | "select_distinct"
            | "select_distinct_on"
            | "btree_index"
            | "brin"
            | "brin_multi"
            | "brin_bloom"
            | "limit"
    ) {
        return (
            "requires test_setup and create_index: indexed regression fixtures and plan comparisons",
            vec!["test_setup".into(), "create_index".into()],
        );
    }
    if name == "plancache" {
        return (
            "requires test_setup: reads int8_tbl and tenk1 for temporary relations",
            vec!["test_setup".into()],
        );
    }
    if name == "create_procedure" {
        return (
            "requires test_setup: uses the int8_tbl row type for an INOUT parameter",
            vec!["test_setup".into()],
        );
    }
    if matches!(name, "create_operator" | "create_role") {
        return (
            "requires test_setup: public schema CREATE privilege for delegated roles",
            vec!["test_setup".into()],
        );
    }
    if name == "tablesample" {
        return (
            "requires test_setup: person and tenk1 for inheritance and lateral samples",
            vec!["test_setup".into()],
        );
    }
    if name == "float8" {
        return (
            "requires test_setup: original float8_tbl after temporary table drop",
            vec!["test_setup".into()],
        );
    }
    if name == "dependency" {
        return (
            "requires test_setup: public schema CREATE for delegated table owners",
            vec!["test_setup".into()],
        );
    }
    if name == "database" {
        return (
            "requires test_setup: in-place tablespace",
            vec!["test_setup".into()],
        );
    }
    if name == "select_into" {
        return (
            "requires test_setup: onek, onek2 and int8_tbl",
            vec!["test_setup".into()],
        );
    }
    if name == "hash_part" {
        return (
            "requires test_setup: uses tenk1 and its registered hash operator classes",
            vec!["test_setup".into()],
        );
    }
    if name == "prepare" {
        return (
            "requires test_setup: queries tenk1 and road with session prepared statements",
            vec!["test_setup".into()],
        );
    }
    if name == "write_parallel" {
        return (
            "requires test_setup: builds grouped snapshots from tenk1",
            vec!["test_setup".into()],
        );
    }
    if name == "numerology" {
        return (
            "requires test_setup: reads the integer and real fixtures",
            vec!["test_setup".into()],
        );
    }
    if name == "tidscan" {
        return (
            "requires test_setup: probes tenk1 and a local heap by tuple address",
            vec!["test_setup".into()],
        );
    }
    if name == "point" {
        return (
            "requires test_setup: reads POINT_TBL and creates its own temporary GiST index",
            vec!["test_setup".into()],
        );
    }
    if name == "errors" {
        return (
            "requires test_setup: checks emp, student and stud_emp inheritance and name collisions",
            vec!["test_setup".into()],
        );
    }
    if name == "largeobject" {
        return (
            "requires test_setup for fipshash(bytea)",
            vec!["test_setup".into()],
        );
    }
    if name == "misc" {
        return (
            "requires test_setup for onek, onek2, person, emp and stud_emp",
            vec!["test_setup".into()],
        );
    }
    if name == "tsrf" {
        return (
            "requires test_setup: CASE and COALESCE expressions reference int8_tbl",
            vec!["test_setup".into()],
        );
    }
    if name == "portals_p2" {
        return (
            "requires test_setup: SELECT reads only onek and onek2 from setup",
            vec!["test_setup".into()],
        );
    }
    (
        "conservative: all prior schedule stages required; minimal standalone prerequisites not established",
        prior.to_vec(),
    )
}

fn inventory(source: &Path, schedule: &str) -> Result<Vec<TestResult>> {
    let mut tests = Vec::new();
    let mut prior: Vec<String> = Vec::new();
    let mut stage = 0;
    for line in fs::read_to_string(source.join(schedule))?.lines() {
        if let Some(names) = line.strip_prefix("test:") {
            stage += 1;
            for name in names.split_whitespace() {
                let sql_bytes = fs::read(
                    source
                        .join("src/test/regress/sql")
                        .join(format!("{name}.sql")),
                )
                .with_context(|| format!("read scheduled test {name}"))?;
                // Some upstream fixtures deliberately contain non-UTF8 encoded SQL.
                let sql = String::from_utf8_lossy(&sql_bytes);
                let c_module = sql.contains("regresslib")
                    || sql.contains("LANGUAGE C")
                    || sql.contains("LANGUAGE c");
                let mut blockers =
                    vec!["No Squeal compatibility pass recorded for this test".into()];
                if c_module {
                    blockers.push("PostgreSQL C module ABI unsupported".into());
                }
                if name.starts_with("collate") {
                    blockers.push("Collation providers unsupported".into());
                }
                if ["publication", "subscription"].contains(&name) {
                    blockers.push("Logical replication unsupported".into());
                }
                if name.starts_with("xml") {
                    blockers.push("XML facilities unsupported".into());
                }
                let (audit, prerequisite_tests) = dependencies(name, &prior);
                tests.push(TestResult {
                    name: name.into(),
                    status: "not_run".into(),
                    raw_status: "not_run".into(),
                    qualified_pass: false,
                    unmet_prerequisites: vec![],
                    score_exclusion_reason: None,
                    dependency_audit: audit.into(),
                    possible_c_dependency: c_module,
                    schedule_stage: stage,
                    prerequisite_tests,
                    squeal_blockers: blockers,
                });
            }
            prior.extend(names.split_whitespace().map(str::to_owned));
        }
    }
    ensure!(!tests.is_empty(), "empty upstream inventory");
    Ok(tests)
}

fn checked_run(
    cmd: std::process::Command,
    log: &Path,
    timeout: Duration,
    report: &mut Report,
) -> Result<()> {
    let status = run(cmd, log, timeout, &mut report.invocations)?;
    ensure!(
        status.success(),
        "command failed ({status}); see {}",
        log.display()
    );
    Ok(())
}

fn verify_reference(base: &Path, report: &mut Report) -> Result<Manifest> {
    let path = base.join("manifest.json");
    let manifest: Manifest = serde_json::from_str(
        &fs::read_to_string(&path).context("run make build-reference first")?,
    )?;
    ensure!(
        manifest.version == report.upstream.version
            && manifest.source_sha256 == report.upstream.source_sha256,
        "reference build version/source mismatch"
    );
    for (relative, expected) in &manifest.files {
        let relative_path = Path::new(relative);
        ensure!(
            !relative_path.is_absolute()
                && !relative_path
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir)),
            "invalid manifest path"
        );
        ensure!(
            digest(&base.join(relative))? == *expected,
            "reference file modified: {relative}"
        );
    }
    let mut actual_paths = std::collections::BTreeSet::new();
    for directory in [
        base.join("install"),
        base.join(&manifest.source).join("src/test/regress"),
        base.join("build/src/test/regress"),
    ] {
        collect_files(&directory, base, &mut actual_paths)?;
    }
    ensure!(
        actual_paths == manifest.files.keys().cloned().collect(),
        "reference contains added or removed files"
    );
    report.tool_manifest_sha256 = Some(digest(&path)?);
    Ok(manifest)
}

fn collect_files(
    directory: &Path,
    base: &Path,
    files: &mut std::collections::BTreeSet<String>,
) -> Result<()> {
    for item in fs::read_dir(directory)? {
        let path = item?.path();
        if path.is_dir() {
            collect_files(&path, base, files)?;
        } else if path.is_file() {
            files.insert(path.strip_prefix(base)?.to_string_lossy().into_owned());
        }
    }
    Ok(())
}

fn parse_result(line: &str) -> Option<(&str, &str)> {
    let fields: Vec<_> = line.split_whitespace().collect();
    match fields.as_slice() {
        ["ok", number, "-" | "+", name, ..] if number.parse::<usize>().is_ok() => {
            Some((name, "passed"))
        }
        ["not", "ok", number, "-" | "+", name, ..] if number.parse::<usize>().is_ok() => {
            Some((name, "failed"))
        }
        _ => None,
    }
}

fn apply_results(text: &str, report: &mut Report) -> Result<()> {
    for (name, status) in text.lines().filter_map(parse_result) {
        ensure!(
            report.selected.iter().any(|selected| selected == name),
            "unexpected TAP result: {name}"
        );
        let test = report
            .tests
            .iter_mut()
            .find(|t| t.name == name)
            .context("TAP test missing from inventory")?;
        ensure!(test.raw_status == "not_run", "duplicate TAP result: {name}");
        test.raw_status = status.into();
    }
    Ok(())
}

fn qualify_results(report: &mut Report) {
    use std::collections::BTreeSet;
    let mut qualified = BTreeSet::new();
    let scoring_origin =
        ["unchanged_upstream", "unchanged_upstream_diagnostic"].contains(&report.origin.as_str());
    for test in &mut report.tests {
        if !report.selected.contains(&test.name) {
            continue;
        }
        test.unmet_prerequisites = test
            .prerequisite_tests
            .iter()
            .filter(|name| !qualified.contains(*name))
            .cloned()
            .collect();
        test.score_exclusion_reason = if test.raw_status == "not_run" {
            Some("not_observed: no completed TAP result; inspect run error and invocations".into())
        } else if !report.source_verified {
            Some("source_not_verified".into())
        } else if !report.regression_completed {
            Some("runner_incomplete: raw outcomes retained but no compatibility credit".into())
        } else if !scoring_origin {
            Some("non_scoring_profile".into())
        } else if !test.unmet_prerequisites.is_empty() {
            Some("missing_prerequisites: recorded conservative closure did not qualify".into())
        } else if test.raw_status != "passed" {
            Some("output_mismatch: cause not inferred from SQL diagnostics".into())
        } else {
            None
        };
        test.qualified_pass = test.score_exclusion_reason.is_none();
        test.status = if test.qualified_pass {
            qualified.insert(test.name.clone());
            if report.engine == "squeal" {
                test.squeal_blockers.clear();
            }
            "passed"
        } else if test.raw_status == "failed" && test.unmet_prerequisites.is_empty() {
            "failed"
        } else {
            "blocked"
        }
        .into();
    }
    report.raw_output_matches = report
        .tests
        .iter()
        .filter(|t| t.raw_status == "passed")
        .count();
    report.squeal_upstream_passes = if report.engine == "squeal" {
        qualified.len()
    } else {
        0
    };
}

fn execute(root: &Path, output: &Path, opt: &Options, report: &mut Report) -> Result<()> {
    let base = opt
        .reference
        .clone()
        .unwrap_or_else(|| root.join(".cache/reference"));
    let base = base.canonicalize().context("reference directory missing")?;
    let manifest = verify_reference(&base, report)?;
    source::verify(
        &root
            .join(".cache")
            .join(format!("{}.tar.bz2", report.upstream.source_directory)),
        &report.upstream.source_sha256,
        &base.join(&manifest.source),
        &report.upstream.source_directory,
    )?;
    report.source_verified = true;
    fs::copy(
        base.join("manifest.json"),
        output.join("reference-manifest.json"),
    )?;
    let source = base.join(&manifest.source);
    report.tests = inventory(&source, &report.upstream.schedule)?;
    let bin = base.join("install/bin");
    let home = output.join("home");
    fs::create_dir(&home)?;
    let data = output.join("data");
    let regress_output = output.join("regress");
    fs::create_dir(&regress_output)?;
    for tool in ["postgres", "psql", "initdb"] {
        let log = output.join(format!("{tool}-version.log"));
        checked_run(
            command(&bin.join(tool), &["--version".into()], &home),
            &log,
            opt.timeout,
            report,
        )?;
        ensure!(
            fs::read_to_string(log)?.split_whitespace().last()
                == Some(report.upstream.version.as_str()),
            "{tool} version mismatch"
        );
    }
    let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let endpoint = format!("127.0.0.1:{port}");
    report.endpoint = Some(endpoint.clone());
    let server = opt.server.clone().unwrap_or_else(|| bin.join("postgres"));
    let server = if server.is_absolute() {
        server
    } else {
        root.join(server)
    };
    let args = if opt.engine == "reference" {
        checked_run(
            command(
                &bin.join("initdb"),
                &[
                    "-D".into(),
                    data.display().to_string(),
                    "--no-locale".into(),
                    "--encoding=UTF8".into(),
                    "--auth=trust".into(),
                    "--username=squeal_regress".into(),
                ],
                &home,
            ),
            &output.join("initdb.log"),
            opt.timeout,
            report,
        )?;
        vec![
            "-D".into(),
            data.display().to_string(),
            "-h".into(),
            "127.0.0.1".into(),
            "-p".into(),
            port.to_string(),
            "-c".into(),
            "unix_socket_directories=".into(),
            "-c".into(),
            "timezone=UTC".into(),
        ]
    } else {
        let mut args = vec![
            "--listen".into(),
            endpoint.clone(),
            "--database".into(),
            "regression".into(),
        ];
        if !opt.in_memory {
            args.extend(["--data-dir".into(), data.display().to_string()]);
        }
        if matches!(
            opt.profile.as_str(),
            "core"
                | "core-diagnostic"
                | "test_setup"
                | "standalone"
                | "create_function_c"
                | "create_type"
                | "compression_pglz"
                | "indirect_toast"
        ) {
            args.push("--regress-module".into());
            args.push(
                base.join("build/src/test/regress/regress.so")
                    .display()
                    .to_string(),
            );
        }
        if matches!(
            opt.profile.as_str(),
            "core" | "core-diagnostic" | "test_setup" | "standalone" | "hash_index"
        ) {
            args.push("--copy-from-dir".into());
            args.push(source.join("src/test/regress/data").display().to_string());
        }
        if matches!(
            opt.profile.as_str(),
            "core" | "core-diagnostic" | "standalone" | "copyencoding"
        ) {
            let scratch = regress_output.join("results");
            fs::create_dir(&scratch)?;
            args.push("--copy-scratch-dir".into());
            args.push(scratch.display().to_string());
        }
        args
    };
    report.server_program = Some(server.display().to_string());
    if server.is_file() {
        report.server_sha256 = Some(digest(&server)?);
    }
    report.server_args = args.clone();
    let mut server_process = Process::spawn(
        &mut command(&server, &args, &home),
        &output.join("server.log"),
    )?;
    let started = Instant::now();
    loop {
        if let Some(status) = server_process.poll()? {
            bail!("server exited during startup: {status}");
        }
        if TcpStream::connect_timeout(&endpoint.parse()?, Duration::from_millis(100)).is_ok() {
            break;
        }
        ensure!(started.elapsed() < opt.timeout, "server startup timeout");
        ensure!(!process::INTERRUPTED.load(Ordering::Relaxed), "interrupted");
        std::thread::sleep(Duration::from_millis(50));
    }
    // A TCP listener alone is not proof of a ready PostgreSQL-compatible session.
    let readiness_started = Instant::now();
    loop {
        let mut ready = command(
            &bin.join("psql"),
            &[
                "-X".into(),
                "-w".into(),
                "-h".into(),
                "127.0.0.1".into(),
                "-p".into(),
                port.to_string(),
                "-U".into(),
                "squeal_regress".into(),
                "-d".into(),
                "postgres".into(),
                "-At".into(),
                "-v".into(),
                "ON_ERROR_STOP=1".into(),
                "-c".into(),
                "SELECT 1".into(),
            ],
            &home,
        );
        ready.current_dir(output);
        let result = checked_run(ready, &output.join("ready.log"), opt.timeout, report);
        if result.is_ok() {
            break;
        }
        let response = fs::read_to_string(output.join("ready.log"))?;
        if !response.contains("the database system is starting up")
            || readiness_started.elapsed() >= opt.timeout
        {
            result?;
        }
        fs::copy(
            output.join("ready.log"),
            output.join(format!("ready-retry-{}.log", report.invocations.len())),
        )?;
        ensure!(
            server_process.poll()?.is_none(),
            "server exited during readiness"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    ensure!(
        fs::read_to_string(output.join("ready.log"))?.trim() == "1",
        "unexpected readiness response"
    );
    if opt.negative {
        let expected = regress_output.join("expected");
        fs::create_dir(&expected)?;
        let filename = format!("{}.out", opt.profile);
        let mut content =
            fs::read_to_string(source.join("src/test/regress/expected").join(&filename))?;
        content.push_str("\nSQUEAL NEGATIVE CONTROL: EXPECTED MISMATCH\n");
        fs::write(expected.join(filename), content)?;
    }
    let mut args = vec![
        format!("--bindir={}", bin.display()),
        format!("--inputdir={}", source.join("src/test/regress").display()),
        format!("--outputdir={}", regress_output.display()),
        format!(
            "--expecteddir={}",
            if opt.negative {
                regress_output.clone()
            } else {
                source.join("src/test/regress")
            }
            .display()
        ),
        format!("--dlpath={}", base.join("build/src/test/regress").display()),
        "--host=127.0.0.1".into(),
        format!("--port={port}"),
        "--user=squeal_regress".into(),
        "--dbname=regression".into(),
        "--encoding=UTF8".into(),
    ];
    if opt.engine == "squeal" {
        args.push("--use-existing".into());
    }
    if ["core", "core-diagnostic"].contains(&opt.profile.as_str()) {
        args.push(format!(
            "--schedule={}",
            source.join(&report.upstream.schedule).display()
        ));
    } else {
        args.extend(report.selected.iter().cloned());
    }
    let log = output.join("pg_regress.log");
    let mut regression_command = command(
        &base.join("build/src/test/regress/pg_regress"),
        &args,
        &home,
    );
    regression_command.current_dir(&regress_output);
    report.regression_working_directory = Some(regress_output.display().to_string());
    let result = run(
        regression_command,
        &log,
        opt.timeout,
        &mut report.invocations,
    );
    apply_results(&fs::read_to_string(&log)?, report)?;
    let status = result?;
    ensure!(
        server_process.poll()?.is_none(),
        "server crashed during regression run"
    );
    server_process.stop()?;
    report.regression_completed = matches!(status.code(), Some(0 | 1))
        && report.selected.iter().all(|name| {
            report
                .tests
                .iter()
                .any(|test| &test.name == name && test.raw_status != "not_run")
        });
    ensure!(
        status.success(),
        "pg_regress failed ({status}); inspect retained regression.diffs"
    );
    ensure!(
        report.selected.iter().all(|name| report
            .tests
            .iter()
            .any(|t| &t.name == name && t.raw_status == "passed")),
        "upstream output missing selected test results"
    );
    ensure!(!opt.negative, "negative control unexpectedly passed");
    Ok(())
}

fn selection(profile: &str, tests: &[TestResult]) -> Vec<String> {
    if ["core", "core-diagnostic"].contains(&profile) {
        tests.iter().map(|t| t.name.clone()).collect()
    } else if profile == "standalone" {
        tests
            .iter()
            .filter(|t| standalone_audit(&t.name).is_some())
            .map(|t| t.name.clone())
            .collect()
    } else {
        vec![
            if profile == "transactions-probe" {
                "transactions"
            } else {
                profile
            }
            .into(),
        ]
    }
}

fn main() -> Result<()> {
    let opt = options()?;
    ctrlc::set_handler(|| process::INTERRUPTED.store(true, Ordering::Relaxed))?;
    let root = std::env::current_dir()?.canonicalize()?;
    let pin: PinFile = toml::from_str(&fs::read_to_string(root.join("upstream.toml"))?)?;
    let tests = inventory(
        &root.join(".cache").join(&pin.postgresql.source_directory),
        &pin.postgresql.schedule,
    )?;
    let selected = selection(&opt.profile, &tests);
    let name = format!(
        "{}-{}-{}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
        std::process::id(),
        opt.engine
    );
    let output = root.join("evidence/runs").join(name);
    fs::create_dir_all(&output)?;
    println!("Run artifacts: {}", output.display());
    let mut report = Report {
        format_version: 2,
        engine: opt.engine.clone(),
        origin: if opt.negative {
            "negative_control"
        } else if opt.profile == "transactions-probe" {
            "upstream_diagnostic_missing_prerequisites"
        } else if opt.engine == "squeal" && ["core", "core-diagnostic", "test_setup"].contains(&opt.profile.as_str()) {
            "unchanged_upstream_diagnostic"
        } else {
            "unchanged_upstream"
        }
        .into(),
        success: false,
        error: None,
        upstream: pin.postgresql,
        engine_revision: git(&root, &["rev-parse", "HEAD"])?,
        dirty: !git(&root, &["status", "--porcelain"])?.is_empty(),
        profile: opt.profile.clone(),
        selected,
        tests,
        source_verified: false,
        tool_manifest_sha256: None,
        locale: "C".into(),
        encoding: "UTF8".into(),
        timezone: "America/Los_Angeles".into(),
        date_style: "Postgres, MDY".into(),
        interval_style: "postgres_verbose".into(),
        endpoint: None,
        server_program: None,
        server_args: Vec::new(),
        elapsed_ms: 0,
        invocations: Vec::new(),
        squeal_upstream_passes: 0,
        raw_output_matches: 0,
        regression_completed: false,
        regression_working_directory: None,
        database_provisioning: if opt.profile == "transactions-probe" { "Diagnostic only: empty database, upstream prerequisites including tenk1 not provisioned; never an exact compatibility score" } else if opt.engine == "squeal" && ["core", "core-diagnostic", "test_setup"].contains(&opt.profile.as_str()) { "Server CLI creates empty postgres and regression catalogs; pg_regress attempts unchanged fixture setup; per-test eligibility requires successful conservative prerequisite closure" } else if opt.engine == "squeal" { "Server CLI creates empty postgres and regression catalogs; pg_regress --use-existing; no external fixture tables; selected profile has audited standalone prerequisites" } else { "pg_regress creates and configures regression database" }.into(),
        storage_mode: if opt.in_memory { "Squeal in-memory database, no durability evidence" } else if opt.engine == "squeal" { "Squeal storage v1; synced snapshot WAL and checkpoints; filesystem-sync assumptions" } else { "reference PostgreSQL disposable data directory" }.into(),
        server_sha256: None,
    };
    let started = Instant::now();
    let result = execute(&root, &output, &opt, &mut report);
    report.elapsed_ms = started.elapsed().as_millis();
    match &result {
        Ok(()) => report.success = true,
        Err(error) => {
            report.error = Some(format!("{error:#}"));
        }
    }
    qualify_results(&mut report);
    fs::write(
        output.join("report.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    println!(
        "{}: {} raw output matches of {} scheduled tests; Squeal dependency-qualified passes: {}",
        opt.engine,
        report.raw_output_matches,
        report.tests.len(),
        report.squeal_upstream_passes
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_report(records: &[(&str, &[&str])]) -> Report {
        Report {
            format_version: 2,
            engine: "squeal".into(),
            origin: "unchanged_upstream_diagnostic".into(),
            success: false,
            error: Some("pg_regress exited 1 after output mismatches".into()),
            upstream: Pin {
                version: "18.7".into(),
                source_sha256: String::new(),
                source_directory: String::new(),
                schedule: String::new(),
            },
            engine_revision: String::new(),
            dirty: false,
            profile: "core-diagnostic".into(),
            selected: records.iter().map(|(name, _)| (*name).into()).collect(),
            tests: records
                .iter()
                .map(|(name, deps)| TestResult {
                    name: (*name).into(),
                    status: "not_run".into(),
                    raw_status: "not_run".into(),
                    qualified_pass: false,
                    unmet_prerequisites: vec![],
                    score_exclusion_reason: None,
                    dependency_audit: "test dependency graph".into(),
                    possible_c_dependency: false,
                    schedule_stage: 0,
                    prerequisite_tests: deps.iter().map(|name| (*name).into()).collect(),
                    squeal_blockers: vec!["no pass recorded".into()],
                })
                .collect(),
            source_verified: true,
            tool_manifest_sha256: None,
            locale: "C".into(),
            encoding: "UTF8".into(),
            timezone: "UTC".into(),
            date_style: String::new(),
            interval_style: String::new(),
            endpoint: None,
            server_program: None,
            server_args: vec![],
            elapsed_ms: 0,
            invocations: vec![],
            squeal_upstream_passes: 0,
            raw_output_matches: 0,
            regression_completed: true,
            regression_working_directory: None,
            database_provisioning: String::new(),
            storage_mode: String::new(),
            server_sha256: None,
        }
    }

    #[test]
    fn qualifies_independent_passes_without_qualifying_failed_dependencies() {
        let mut report = test_report(&[
            ("setup", &[]),
            ("dependent", &["setup"]),
            ("transitive", &["dependent"]),
            ("boolean", &[]),
        ]);
        apply_results("not ok 1 - setup 1 ms\nok 2 - dependent 1 ms\nok 3 - transitive 1 ms\nok 4 - boolean 1 ms", &mut report).unwrap();
        qualify_results(&mut report);
        assert!(!report.success);
        assert_eq!(report.raw_output_matches, 3);
        assert_eq!(report.squeal_upstream_passes, 1);
        assert_eq!(report.tests[0].status, "failed");
        assert_eq!(report.tests[1].raw_status, "passed");
        assert_eq!(report.tests[1].status, "blocked");
        assert_eq!(report.tests[1].unmet_prerequisites, ["setup"]);
        assert_eq!(report.tests[2].unmet_prerequisites, ["dependent"]);
        assert!(!report.tests[1].squeal_blockers.is_empty());
        assert!(report.tests[3].squeal_blockers.is_empty());
    }

    #[test]
    fn requires_complete_prerequisites_and_verified_completed_run() {
        let mut report = test_report(&[("setup", &[]), ("dependent", &["setup"])]);
        apply_results("ok 1 - setup 1 ms\nok 2 - dependent 1 ms", &mut report).unwrap();
        qualify_results(&mut report);
        assert_eq!(report.squeal_upstream_passes, 2);

        for source_verified in [false, true] {
            let mut report = test_report(&[("boolean", &[])]);
            report.source_verified = source_verified;
            report.regression_completed = false;
            apply_results("ok 1 - boolean 1 ms", &mut report).unwrap();
            qualify_results(&mut report);
            assert_eq!(report.raw_output_matches, 1);
            assert_eq!(report.squeal_upstream_passes, 0);
            assert_eq!(report.tests[0].status, "blocked");
        }
        let mut report = test_report(&[("dependent", &["omitted"])]);
        apply_results("ok 1 - dependent 1 ms", &mut report).unwrap();
        qualify_results(&mut report);
        assert_eq!(report.tests[0].unmet_prerequisites, ["omitted"]);
        assert_eq!(report.squeal_upstream_passes, 0);
    }

    #[test]
    fn procedure_row_type_requires_successful_setup() {
        let prior = vec!["test_setup".to_owned(), "create_index".to_owned()];
        let required = dependencies("create_procedure", &prior).1;
        assert_eq!(required, ["test_setup"]);
        let mut report = test_report(&[("create_procedure", &[])]);
        report.tests[0].prerequisite_tests = required;
        apply_results("ok 1 - create_procedure 1 ms", &mut report).unwrap();
        qualify_results(&mut report);
        assert_eq!(report.tests[0].unmet_prerequisites, ["test_setup"]);
        assert_eq!(report.squeal_upstream_passes, 0);
    }

    #[test]
    fn spgist_requires_successful_setup() {
        let prior = vec!["test_setup".to_owned(), "create_index".to_owned()];
        let required = dependencies("create_index_spgist", &prior).1;
        assert_eq!(required, ["test_setup"]);
        let mut report = test_report(&[("create_index_spgist", &[])]);
        report.tests[0].prerequisite_tests = required;
        apply_results("ok 1 - create_index_spgist 1 ms", &mut report).unwrap();
        qualify_results(&mut report);
        assert_eq!(report.tests[0].unmet_prerequisites, ["test_setup"]);
        assert_eq!(report.squeal_upstream_passes, 0);
    }

    #[test]
    fn plancache_inputs_requires_successful_setup() {
        let prior = vec!["test_setup".to_owned(), "create_index".to_owned()];
        let required = dependencies("plancache", &prior).1;
        assert_eq!(required, ["test_setup"]);
        let mut report = test_report(&[("plancache", &[])]);
        report.tests[0].prerequisite_tests = required;
        apply_results("ok 1 - plancache 1 ms", &mut report).unwrap();
        qualify_results(&mut report);
        assert_eq!(report.tests[0].unmet_prerequisites, ["test_setup"]);
        assert_eq!(report.squeal_upstream_passes, 0);
    }

    #[test]
    fn tsdicts_uses_installed_resources_and_script_local_objects() {
        let (_, required) =
            dependencies("tsdicts", &["tsearch".to_owned(), "test_setup".to_owned()]);
        assert!(required.is_empty());
        let mut report = test_report(&[("tsearch", &[]), ("tsdicts", &[])]);
        apply_results("not ok 1 - tsearch 1 ms\nok 2 - tsdicts 1 ms", &mut report).unwrap();
        qualify_results(&mut report);
        assert_eq!(report.squeal_upstream_passes, 1);
        assert!(report.tests[1].qualified_pass);
        let mut report = test_report(&[("tsdicts", &[])]);
        apply_results("not ok 1 - tsdicts 1 ms", &mut report).unwrap();
        qualify_results(&mut report);
        assert_eq!(report.squeal_upstream_passes, 0);
    }

    #[test]
    fn largeobject_requires_setup_but_no_later_fixture() {
        let prior = vec![
            "test_setup".to_owned(),
            "insert".to_owned(),
            "create_index".to_owned(),
        ];
        let required = dependencies("largeobject", &prior).1;
        assert_eq!(required, ["test_setup"]);
        let mut report = test_report(&[("largeobject", &[])]);
        report.tests[0].prerequisite_tests = required;
        apply_results("ok 1 - largeobject 1 ms", &mut report).unwrap();
        qualify_results(&mut report);
        assert_eq!(report.tests[0].unmet_prerequisites, ["test_setup"]);
        assert_eq!(report.squeal_upstream_passes, 0);
        let mut report = test_report(&[("test_setup", &[]), ("largeobject", &["test_setup"])]);
        apply_results(
            "ok 1 - test_setup 1 ms\nok 2 - largeobject 1 ms",
            &mut report,
        )
        .unwrap();
        qualify_results(&mut report);
        assert_eq!(report.squeal_upstream_passes, 2);
    }

    #[test]
    fn misc_requires_setup_but_no_later_fixture() {
        let prior = vec![
            "test_setup".to_owned(),
            "insert".to_owned(),
            "create_index".to_owned(),
        ];
        let required = dependencies("misc", &prior).1;
        assert_eq!(required, ["test_setup"]);
        let mut report = test_report(&[("misc", &[])]);
        report.tests[0].prerequisite_tests = required;
        apply_results("ok 1 - misc 1 ms", &mut report).unwrap();
        qualify_results(&mut report);
        assert_eq!(report.tests[0].unmet_prerequisites, ["test_setup"]);
        assert_eq!(report.squeal_upstream_passes, 0);
        let mut report = test_report(&[("test_setup", &[]), ("misc", &["test_setup"])]);
        apply_results("ok 1 - test_setup 1 ms\nok 2 - misc 1 ms", &mut report).unwrap();
        qualify_results(&mut report);
        assert_eq!(report.squeal_upstream_passes, 2);
    }

    #[test]
    fn set_targets_require_setup_but_no_later_fixture() {
        let prior = vec![
            "test_setup".to_owned(),
            "int8".to_owned(),
            "create_index".to_owned(),
        ];
        let required = dependencies("tsrf", &prior).1;
        assert_eq!(required, ["test_setup"]);
        let mut report = test_report(&[("tsrf", &[])]);
        report.tests[0].prerequisite_tests = required;
        apply_results("ok 1 - tsrf 1 ms", &mut report).unwrap();
        qualify_results(&mut report);
        assert_eq!(report.tests[0].unmet_prerequisites, ["test_setup"]);
        assert_eq!(report.squeal_upstream_passes, 0);
        let mut report = test_report(&[("test_setup", &[]), ("tsrf", &["test_setup"])]);
        apply_results("ok 1 - test_setup 1 ms\nok 2 - tsrf 1 ms", &mut report).unwrap();
        qualify_results(&mut report);
        assert_eq!(report.squeal_upstream_passes, 2);
    }

    #[test]
    fn fixture_audits_preserve_required_setup() {
        let prior = vec!["test_setup".to_string(), "create_index".to_string()];
        assert!(standalone_audit("tstypes").is_some());
        assert!(standalone_audit("random").is_some());
        assert!(standalone_audit("truncate").is_some());
        assert!(standalone_audit("create_aggregate").is_some());
        assert!(standalone_audit("create_table_like").is_some());
        assert!(dependencies("create_table_like", &prior).1.is_empty());
        assert_eq!(dependencies("compression", &prior).1, ["test_setup"]);
        assert_eq!(dependencies("tablesample", &prior).1, ["test_setup"]);
        assert_eq!(dependencies("point", &prior).1, ["test_setup"]);
        assert_eq!(dependencies("portals_p2", &prior).1, ["test_setup"]);
        assert_eq!(dependencies("errors", &prior).1, ["test_setup"]);
        assert!(standalone_audit("errors").is_none());
        assert_eq!(dependencies("select_distinct_on", &prior).1, prior);
        assert!(dependencies("case", &prior).1.is_empty());
    }

    #[test]
    fn standalone_paths_and_inheritance_require_no_prior_stage() {
        let prior = vec!["test_setup".to_owned(), "create_table".to_owned()];
        for name in [
            "create_misc",
            "jsonpath",
            "date",
            "timestamp",
            "oidjoins",
            "drop_if_exists",
            "gin",
            "create_type",
            "tuplesort",
            "gist",
        ] {
            assert!(dependencies(name, &prior).1.is_empty());
        }
    }

    #[test]
    fn amutils_requires_all_index_producers() {
        let required = dependencies("amutils", &[]).1;
        let names = [
            "test_setup",
            "lseg",
            "line",
            "box",
            "path",
            "polygon",
            "circle",
            "geometry",
            "create_index",
            "create_index_spgist",
            "hash_index",
            "brin",
        ];
        assert_eq!(required, names);
        for missing in names {
            let mut records: Vec<_> = names
                .iter()
                .copied()
                .filter(|&name| name != missing)
                .map(|name| (name, &[] as &[&str]))
                .collect();
            records.push(("amutils", &names));
            let mut report = test_report(&records);
            for test in &mut report.tests {
                test.raw_status = "passed".into();
            }
            qualify_results(&mut report);
            let result = report.tests.last().unwrap();
            assert_eq!(result.unmet_prerequisites, [missing]);
            assert!(!result.qualified_pass);
        }
    }

    #[test]
    fn index_fixture_closure_requires_both_files() {
        let prior = vec![
            "test_setup".to_owned(),
            "create_table".to_owned(),
            "create_index".to_owned(),
        ];
        assert_eq!(dependencies("create_index", &prior).1, ["test_setup"]);
        for name in [
            "select",
            "select_distinct",
            "select_distinct_on",
            "btree_index",
            "brin",
            "brin_multi",
            "brin_bloom",
            "limit",
        ] {
            let required = dependencies(name, &prior).1;
            assert_eq!(required, ["test_setup", "create_index"]);
            for (setup, index, expected) in
                [("ok", "ok", 3), ("not ok", "ok", 0), ("ok", "not ok", 1)]
            {
                let mut report =
                    test_report(&[("test_setup", &[]), ("create_index", &[]), (name, &[])]);
                report.tests[1].prerequisite_tests = dependencies("create_index", &prior).1;
                report.tests[2].prerequisite_tests = required.clone();
                apply_results(&format!("{setup} 1 - test_setup 1 ms\n{index} 2 - create_index 1 ms\nok 3 - {name} 1 ms"),&mut report).unwrap();
                qualify_results(&mut report);
                assert_eq!(report.squeal_upstream_passes, expected);
            }
        }
    }

    #[test]
    fn standalone_preserves_schedule_order_and_excludes_dependent_files() {
        let report = test_report(&[
            ("test_setup", &[]),
            ("oid", &[]),
            ("transactions", &["test_setup"]),
            ("comments", &[]),
        ]);
        assert_eq!(selection("standalone", &report.tests), ["oid", "comments"]);
        assert_eq!(
            selection("transactions-probe", &report.tests),
            ["transactions"]
        );
        assert_eq!(selection("core-diagnostic", &report.tests).len(), 4);
        assert_eq!(selection("oid", &report.tests), ["oid"]);
        assert_eq!(selection("test_setup", &report.tests), ["test_setup"]);
    }

    #[test]
    fn diagnostic_only_and_negative_profiles_never_score() {
        for origin in [
            "negative_control",
            "upstream_diagnostic_missing_prerequisites",
        ] {
            let mut report = test_report(&[("boolean", &[])]);
            report.origin = origin.into();
            apply_results("ok 1 - boolean 1 ms", &mut report).unwrap();
            qualify_results(&mut report);
            assert_eq!(report.raw_output_matches, 1);
            assert_eq!(report.squeal_upstream_passes, 0);
            assert_eq!(
                report.tests[0].score_exclusion_reason.as_deref(),
                Some("non_scoring_profile")
            );
        }
    }

    #[test]
    fn unobserved_duplicate_and_unselected_tap_results_are_not_passes() {
        let mut report = test_report(&[("boolean", &[])]);
        report.regression_completed = false;
        qualify_results(&mut report);
        assert_eq!(report.tests[0].raw_status, "not_run");
        assert_eq!(report.tests[0].status, "blocked");
        assert!(
            report.tests[0]
                .score_exclusion_reason
                .as_ref()
                .unwrap()
                .starts_with("not_observed:")
        );
        assert!(apply_results("ok 1 - unknown 1 ms", &mut report).is_err());
        assert!(apply_results("ok 1 - boolean 1 ms\nok 2 - boolean 1 ms", &mut report).is_err());
    }

    #[test]
    fn parses_upstream_tap_without_counting_diagnostics() {
        assert_eq!(
            parse_result("ok 1 - boolean 4 ms"),
            Some(("boolean", "passed"))
        );
        assert_eq!(
            parse_result("not ok 2 + char 5 ms"),
            Some(("char", "failed"))
        );
        assert_eq!(parse_result("# ok 3 - boolean 5 ms"), None);
        assert_eq!(parse_result("ok invalid - boolean"), None);
    }
}
