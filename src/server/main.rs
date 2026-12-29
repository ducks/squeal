mod commit_profile;
mod copy_directory;
mod fault;
mod protocol;
mod sql;
mod storage;

use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::{Mutex, Semaphore};
use tokio::task::JoinSet;

struct Instance {
    db: Arc<Mutex<sql::Database>>,
    login: Arc<std::sync::atomic::AtomicBool>,
}
type Databases = BTreeMap<String, Instance>;

fn instance(name: String, mut db: sql::Database) -> (String, Instance) {
    let login = db.configure(&name);
    (
        name,
        Instance {
            db: Arc::new(Mutex::new(db)),
            login,
        },
    )
}

fn main() -> Result<()> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        // Nested queries can exhaust Tokio's default stack in debug builds.
        .thread_stack_size(8 * 1024 * 1024)
        .enable_all()
        .build()?
        .block_on(run())
}

async fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mut address: SocketAddr = "127.0.0.1:55432".parse()?;
    let mut names = BTreeSet::from(["postgres".to_string()]);
    let mut data_dir = None;
    let mut copy_directory = copy_directory::Directories::default();
    let mut checkpoint_every = 16;
    let mut preallocate = true;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--version" if std::env::args_os().len() == 2 => {
                println!("squeal {}", include_str!("../../VERSION").trim());
                return Ok(());
            }
            "--regress-module" => sql::regress_module::configure(
                args.next().context("missing regression module path")?,
            )?,
            "--listen" => address = args.next().context("missing listen address")?.parse()?,
            "--wal-layout" => {
                preallocate = match args.next().context("missing WAL layout")?.as_str() {
                    "preallocated" => true,
                    "append" => false,
                    _ => anyhow::bail!("WAL layout must be preallocated or append"),
                };
            }
            "--database" => {
                let name = args.next().context("missing database name")?;
                ensure!(
                    !name.is_empty()
                        && name.len() <= 1024
                        && !names.contains(&name)
                        && names.len() < 64,
                    "database already exists or has empty name"
                );
                names.insert(name);
            }
            "--checkpoint-every" => {
                checkpoint_every = args
                    .next()
                    .context("missing checkpoint interval")?
                    .parse::<u64>()?;
                ensure!(checkpoint_every > 0, "checkpoint interval must be positive");
            }
            "--copy-from-dir" | "--copy-scratch-dir" => {
                let slot = if arg == "--copy-from-dir" {
                    &mut copy_directory.source
                } else {
                    &mut copy_directory.scratch
                };
                ensure!(slot.is_none(), "duplicate {arg}");
                *slot = Some(copy_directory::CopyDirectory::open(
                    &args.next().context("missing COPY directory")?,
                    &arg,
                )?);
            }
            "--data-dir" => {
                data_dir = Some(std::path::PathBuf::from(
                    args.next().context("missing data directory")?,
                ))
            }
            _ => anyhow::bail!(
                "unknown option {arg}; usage: squeal [--listen 127.0.0.1:55432] [--data-dir PATH] [--copy-from-dir ABSOLUTE_PATH] [--copy-scratch-dir ABSOLUTE_PATH] [--database NAME] [--regress-module ABSOLUTE_PATH] [--checkpoint-every N] [--wal-layout preallocated|append]"
            ),
        }
    }
    ensure!(
        address.ip().is_loopback(),
        "only loopback listeners are supported"
    );
    let (_directory_lock, databases): (_, Databases) = if let Some(path) = data_dir {
        let opened = storage::open(
            &path,
            &names.into_iter().collect::<Vec<_>>(),
            checkpoint_every,
            preallocate,
        )?;
        (
            Some(opened.lock),
            opened
                .databases
                .into_iter()
                .map(|db| {
                    Ok(instance(
                        db.name,
                        sql::Database::durable(db.catalog, db.store)
                            .map_err(|error| anyhow::anyhow!(error.message))?,
                    ))
                })
                .collect::<Result<Databases>>()?,
        )
    } else {
        (
            None,
            names
                .into_iter()
                .map(|name| instance(name, sql::Database::memory()))
                .collect(),
        )
    };
    let databases = Arc::new(databases);
    let listener = TcpListener::bind(address).await?;
    println!("Squeal listening on {}", listener.local_addr()?);
    let permits = Arc::new(Semaphore::new(64));
    let mut sessions = JoinSet::new();
    let copy_directory = Arc::new(copy_directory);
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    loop {
        tokio::select! {
            result = listener.accept() => {
                let (stream, _) = result?;
                if let Ok(permit) = permits.clone().try_acquire_owned() {
                    let databases = databases.clone();
                    let copy_directory=copy_directory.clone();
                    sessions.spawn(async move {
                        let _permit = permit;
                        if let Err(error) = protocol::session(stream, databases, copy_directory).await {
                            eprintln!("session closed: {error:#}");
                        }
                    });
                }
            }
            Some(result) = sessions.join_next(), if !sessions.is_empty() => { result?; }
            result = tokio::signal::ctrl_c() => { result?; break; }
            _ = terminate.recv() => break,
        }
    }
    sessions.abort_all();
    while let Some(result) = sessions.join_next().await {
        if let Err(error) = result {
            ensure!(error.is_cancelled(), "session task failed: {error}");
        }
    }
    Ok(())
}
