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
    server: Option<PathBuf>,
}

fn options() -> Result<Options> {
    let mut args = std::env::args().skip(1);
    ensure!(
        args.next().as_deref() == Some("run"),
        "usage: squeal-regress run --engine reference|squeal [--profile boolean|core|transactions-probe] [--timeout-secs N] [--negative-control] [--server PATH]"
    );
    let mut opt = Options {
        reference: None,
        engine: String::new(),
        profile: "boolean".into(),
        timeout: Duration::from_secs(120),
        negative: false,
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
        ["boolean", "core", "transactions-probe"].contains(&opt.profile.as_str()),
        "unknown profile"
    );
    ensure!(!opt.timeout.is_zero(), "timeout must be positive");
    ensure!(
        !opt.negative || opt.profile == "boolean",
        "negative control supports only boolean"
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
                tests.push(TestResult {
                    name: name.into(), status: "not_run".into(),
                    dependency_audit: if name == "boolean" { "standalone: creates and drops BOOLTBL1-4; no external fixture tables or C modules" } else { "conservative: all prior schedule stages required; minimal standalone prerequisites not established" }.into(),
                    possible_c_dependency: c_module,
                    schedule_stage: stage,
                    prerequisite_tests: if name == "boolean" { vec![] } else { prior.clone() },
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

fn apply_results(text: &str, report: &mut Report) {
    for (name, status) in text.lines().filter_map(parse_result) {
        if let Some(test) = report.tests.iter_mut().find(|t| t.name == name) {
            test.status = status.into();
            if status == "passed"
                && report.engine == "squeal"
                && report.origin == "unchanged_upstream"
            {
                test.squeal_blockers.clear();
            }
        }
    }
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
        vec![
            "--listen".into(),
            endpoint.clone(),
            "--data-dir".into(),
            data.display().to_string(),
            "--database".into(),
            "regression".into(),
        ]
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
        let mut content = fs::read_to_string(source.join("src/test/regress/expected/boolean.out"))?;
        content.push_str("\nSQUEAL NEGATIVE CONTROL: EXPECTED MISMATCH\n");
        fs::write(expected.join("boolean.out"), content)?;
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
    if opt.profile == "core" {
        args.push(format!(
            "--schedule={}",
            source.join(&report.upstream.schedule).display()
        ));
    } else {
        args.push(
            if opt.profile == "transactions-probe" {
                "transactions"
            } else {
                "boolean"
            }
            .into(),
        );
    }
    let log = output.join("pg_regress.log");
    let result = run(
        command(
            &base.join("build/src/test/regress/pg_regress"),
            &args,
            &home,
        ),
        &log,
        opt.timeout,
        &mut report.invocations,
    );
    apply_results(&fs::read_to_string(&log).unwrap_or_default(), report);
    let status = result?;
    ensure!(
        server_process.poll()?.is_none(),
        "server crashed during regression run"
    );
    server_process.stop()?;
    ensure!(
        status.success(),
        "pg_regress failed ({status}); inspect retained regression.diffs"
    );
    ensure!(
        report.selected.iter().all(|name| report
            .tests
            .iter()
            .any(|t| &t.name == name && t.status == "passed")),
        "upstream output missing selected test results"
    );
    ensure!(!opt.negative, "negative control unexpectedly passed");
    Ok(())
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
    let selected = if opt.profile == "core" {
        tests.iter().map(|t| t.name.clone()).collect()
    } else {
        vec![
            if opt.profile == "transactions-probe" {
                "transactions"
            } else {
                "boolean"
            }
            .into(),
        ]
    };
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
        format_version: 1,
        engine: opt.engine.clone(),
        origin: if opt.negative {
            "negative_control"
        } else if opt.profile == "transactions-probe" {
            "upstream_diagnostic_missing_prerequisites"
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
        database_provisioning: if opt.profile == "transactions-probe" { "Diagnostic only: empty database, upstream prerequisites including tenk1 not provisioned; never an exact compatibility score" } else if opt.engine == "squeal" { "Server CLI creates empty postgres and regression catalogs; pg_regress --use-existing; no external fixture tables; boolean is standalone" } else { "pg_regress creates and configures regression database" }.into(),
        storage_mode: if opt.engine == "squeal" { "Squeal storage v1; synced snapshot WAL and checkpoints; filesystem-sync assumptions" } else { "reference PostgreSQL disposable data directory" }.into(),
        server_sha256: None,
    };
    let started = Instant::now();
    let result = execute(&root, &output, &opt, &mut report);
    report.elapsed_ms = started.elapsed().as_millis();
    match &result {
        Ok(()) => report.success = true,
        Err(error) => {
            report.error = Some(format!("{error:#}"));
            for test in &mut report.tests {
                if report.selected.contains(&test.name) && test.status == "not_run" {
                    test.status = "blocked".into();
                }
            }
        }
    }
    if report.success && opt.engine == "squeal" && report.origin == "unchanged_upstream" {
        report.squeal_upstream_passes =
            report.tests.iter().filter(|t| t.status == "passed").count();
    }
    fs::write(
        output.join("report.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    println!(
        "{}: {} of {} scheduled tests passed in this run; Squeal exact passes: {}",
        opt.engine,
        report.tests.iter().filter(|t| t.status == "passed").count(),
        report.tests.len(),
        report.squeal_upstream_passes
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;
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
