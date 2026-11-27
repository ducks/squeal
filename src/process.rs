use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::fs::File;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub static INTERRUPTED: AtomicBool = AtomicBool::new(false);

#[derive(Serialize)]
pub struct Invocation {
    pub program: String,
    pub args: Vec<String>,
    pub log: String,
    pub exit_code: Option<i32>,
    pub elapsed_ms: u128,
    pub error: Option<String>,
}

pub fn command(program: &Path, args: &[String], home: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args).process_group(0).stdin(Stdio::null());
    // Only retain the toolchain search path; libpq must not inherit connection settings.
    cmd.env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", home)
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .env("PGTZ", "UTC")
        .env("PGCONNECT_TIMEOUT", "2")
        .env("PGPASSFILE", home.join("nonexistent-pgpass"));
    cmd
}

pub struct Process {
    child: Child,
    finished: bool,
}

impl Process {
    pub fn spawn(cmd: &mut Command, log: &Path) -> Result<Self> {
        let output = File::create(log)?;
        let child = cmd
            .stdout(output.try_clone()?)
            .stderr(output)
            .spawn()
            .with_context(|| format!("spawn {:?}", cmd.get_program()))?;
        Ok(Self {
            child,
            finished: false,
        })
    }

    pub fn poll(&mut self) -> Result<Option<ExitStatus>> {
        let status = self.child.try_wait()?;
        if status.is_some() {
            self.finished = true;
        }
        Ok(status)
    }

    pub fn wait(&mut self, timeout: Duration) -> Result<ExitStatus> {
        let started = Instant::now();
        loop {
            if let Some(status) = self.poll()? {
                return Ok(status);
            }
            if INTERRUPTED.load(Ordering::Relaxed) {
                bail!("interrupted");
            }
            if started.elapsed() >= timeout {
                bail!("process timed out after {} seconds", timeout.as_secs());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn stop(&mut self) -> Result<()> {
        if !self.finished {
            // Every child starts its own process group so timeout cleanup includes descendants.
            let result = unsafe { libc::kill(-(self.child.id() as i32), libc::SIGKILL) };
            if result != 0 && std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH) {
                return Err(std::io::Error::last_os_error().into());
            }
            self.child.wait()?;
            self.finished = true;
        }
        Ok(())
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        if let Err(error) = self.stop() {
            eprintln!("child cleanup failed: {error:#}");
        }
    }
}

pub fn run(
    mut cmd: Command,
    log: &Path,
    timeout: Duration,
    invocations: &mut Vec<Invocation>,
) -> Result<ExitStatus> {
    let mut entry = Invocation {
        program: cmd.get_program().to_string_lossy().into_owned(),
        args: cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect(),
        log: log.display().to_string(),
        exit_code: None,
        elapsed_ms: 0,
        error: None,
    };
    let start = Instant::now();
    let result = Process::spawn(&mut cmd, log).and_then(|mut process| process.wait(timeout));
    entry.elapsed_ms = start.elapsed().as_millis();
    match &result {
        Ok(status) => entry.exit_code = status.code(),
        Err(error) => entry.error = Some(format!("{error:#}")),
    }
    invocations.push(entry);
    result
}
