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
    stopped: bool,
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
            stopped: false,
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
        if !self.stopped {
            // Every child starts its own process group so timeout cleanup includes descendants.
            let result = unsafe { libc::kill(-(self.child.id() as i32), libc::SIGKILL) };
            if result != 0 && std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH) {
                return Err(std::io::Error::last_os_error().into());
            }
            if !self.finished {
                self.child.wait()?;
            }
            self.finished = true;
            self.stopped = true;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn timeout_reaps_process_and_records_error() {
        let directory = std::env::temp_dir().join(format!("squeal-timeout-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let mut invocations = Vec::new();
        let result = run(
            command(Path::new("sleep"), &["30".into()], &directory),
            &directory.join("child.log"),
            Duration::from_millis(100),
            &mut invocations,
        );
        assert!(result.unwrap_err().to_string().contains("timed out"));
        assert!(invocations[0].error.as_ref().unwrap().contains("timed out"));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn cleanup_kills_descendants_after_leader_exits() {
        let directory =
            std::env::temp_dir().join(format!("squeal-descendants-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let mut cmd = command(
            Path::new("sh"),
            &["-c".into(), "sleep 30 & echo $! > child.pid".into()],
            &directory,
        );
        cmd.current_dir(&directory);
        let mut process = Process::spawn(&mut cmd, &directory.join("child.log")).unwrap();
        assert!(process.wait(Duration::from_secs(5)).unwrap().success());
        let pid = fs::read_to_string(directory.join("child.pid")).unwrap();
        let stat = format!("/proc/{}/stat", pid.trim());
        process.stop().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match fs::read_to_string(&stat) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
                Ok(value) if value.split_once(") ").unwrap().1.starts_with('Z') => break,
                Err(error) => panic!("read child status: {error}"),
                _ => assert!(Instant::now() < deadline, "descendant survived cleanup"),
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        fs::remove_dir_all(directory).unwrap();
    }
}
