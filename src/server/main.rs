mod protocol;
mod sql;

use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::{Mutex, Semaphore};
use tokio::task::JoinSet;

type Databases = BTreeMap<String, Arc<Mutex<sql::Catalog>>>;

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mut address: SocketAddr = "127.0.0.1:55432".parse()?;
    let mut databases = Databases::from([(
        "postgres".into(),
        Arc::new(Mutex::new(sql::Catalog::default())),
    )]);
    let mut data_dir = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--listen" => address = args.next().context("missing listen address")?.parse()?,
            "--database" => {
                let name = args.next().context("missing database name")?;
                ensure!(
                    !name.is_empty() && !databases.contains_key(&name),
                    "database already exists or has empty name"
                );
                databases.insert(name, Arc::new(Mutex::new(sql::Catalog::default())));
            }
            "--data-dir" => {
                data_dir = Some(std::path::PathBuf::from(
                    args.next().context("missing data directory")?,
                ))
            }
            _ => anyhow::bail!("unknown option {arg}; usage: squeal [--listen 127.0.0.1:55432]"),
        }
    }
    ensure!(
        address.ip().is_loopback(),
        "only loopback listeners are supported"
    );
    if let Some(path) = data_dir {
        std::fs::create_dir(&path).context("volatile data directory must not already exist")?;
        std::fs::write(
            path.join("VOLATILE"),
            "Squeal stores no table data on disk. All data is lost when this process exits.\n",
        )?;
    }
    let databases = Arc::new(databases);
    let listener = TcpListener::bind(address).await?;
    println!("Squeal listening on {}", listener.local_addr()?);
    let permits = Arc::new(Semaphore::new(64));
    let mut sessions = JoinSet::new();
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    loop {
        tokio::select! {
            result = listener.accept() => {
                let (stream, _) = result?;
                if let Ok(permit) = permits.clone().try_acquire_owned() {
                    let databases = databases.clone();
                    sessions.spawn(async move {
                        let _permit = permit;
                        if let Err(error) = protocol::session(stream, databases).await {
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
