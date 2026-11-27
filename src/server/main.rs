mod protocol;
mod sql;

use anyhow::{Context, Result, ensure};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mut address: SocketAddr = "127.0.0.1:55432".parse()?;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--listen" => address = args.next().context("missing listen address")?.parse()?,
            _ => anyhow::bail!("unknown option {arg}; usage: squeal [--listen 127.0.0.1:55432]"),
        }
    }
    ensure!(
        address.ip().is_loopback(),
        "only loopback listeners are supported"
    );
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
                    sessions.spawn(async move {
                        let _permit = permit;
                        if let Err(error) = protocol::session(stream).await {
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
