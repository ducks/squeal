use crate::sql;
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio::time::timeout;

const MAX_FRAME: usize = 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(30);
static SESSION_ID: AtomicI32 = AtomicI32::new(1);

async fn body(stream: &mut TcpStream, limit: usize) -> Result<Vec<u8>> {
    let size = stream.read_u32().await? as usize;
    ensure!((4..=limit).contains(&size), "invalid frame size {size}");
    let mut data = vec![0; size - 4];
    stream.read_exact(&mut data).await?;
    Ok(data)
}

async fn send(stream: &mut TcpStream, tag: u8, data: &[u8]) -> Result<()> {
    let mut packet = Vec::with_capacity(data.len() + 5);
    packet.push(tag);
    packet.extend_from_slice(&((data.len() + 4) as u32).to_be_bytes());
    packet.extend_from_slice(data);
    timeout(DEADLINE, stream.write_all(&packet)).await??;
    Ok(())
}

async fn error(stream: &mut TcpStream, fatal: bool, code: &str, message: &str) -> Result<()> {
    let severity = if fatal { "FATAL" } else { "ERROR" };
    let data = format!("S{severity}\0V{severity}\0C{code}\0M{message}\0\0");
    send(stream, b'E', data.as_bytes()).await
}

fn parameters(data: &[u8]) -> Result<BTreeMap<String, String>> {
    let mut result = BTreeMap::new();
    let mut rest = data;
    while rest != [0] {
        let end = rest
            .iter()
            .position(|b| *b == 0)
            .context("unterminated startup key")?;
        ensure!(end > 0, "empty startup key");
        let key = std::str::from_utf8(&rest[..end])?.to_ascii_lowercase();
        rest = &rest[end + 1..];
        let end = rest
            .iter()
            .position(|b| *b == 0)
            .context("unterminated startup value")?;
        let value = std::str::from_utf8(&rest[..end])?.to_owned();
        rest = &rest[end + 1..];
        ensure!(
            result.insert(key, value).is_none(),
            "duplicate startup parameter"
        );
    }
    Ok(result)
}

async fn startup(
    stream: &mut TcpStream,
    databases: &crate::Databases,
) -> Result<Option<Arc<Mutex<sql::Database>>>> {
    for _ in 0..4 {
        let data = timeout(DEADLINE, body(stream, 10000)).await??;
        ensure!(data.len() >= 4, "startup packet missing version");
        let version = u32::from_be_bytes(data[..4].try_into()?);
        if [80877103, 80877104].contains(&version) {
            ensure!(data.len() == 4, "invalid encryption request");
            timeout(DEADLINE, stream.write_all(b"N")).await??;
            continue;
        }
        if version == 80877102 {
            // Cancellation needs an executing-query registry in a later slice.
            return Ok(None);
        }
        if version >> 16 != 3 {
            error(stream, true, "0A000", "unsupported frontend protocol").await?;
            return Ok(None);
        }
        let params = parameters(&data[4..])?;
        let protocol_options: Vec<_> = params
            .keys()
            .filter(|key| key.starts_with("_pq_."))
            .collect();
        if version != 196608 || !protocol_options.is_empty() {
            let mut data = 196608_i32.to_be_bytes().to_vec();
            data.extend_from_slice(&(protocol_options.len() as i32).to_be_bytes());
            for option in protocol_options {
                data.extend_from_slice(option.as_bytes());
                data.push(0);
            }
            send(stream, b'v', &data).await?;
        }
        if params.get("user").is_none_or(String::is_empty) {
            error(stream, true, "28000", "user is required").await?;
            return Ok(None);
        }
        for (key, value) in &params {
            let accepted = match key.as_str() {
                "user" | "application_name" => true,
                "database" => databases.contains_key(value),
                "datestyle" => ["ISO, MDY", "Postgres, MDY"].contains(&value.as_str()),
                "timezone" => ["UTC", "America/Los_Angeles"].contains(&value.as_str()),
                "options" => {
                    value.split_whitespace().collect::<Vec<_>>().as_slice()
                        == ["-c", "intervalstyle=postgres_verbose"]
                }
                "client_encoding" => {
                    value.eq_ignore_ascii_case("UTF8") || value.eq_ignore_ascii_case("UTF-8")
                }
                _ => key.starts_with("_pq_."),
            };
            if !accepted {
                error(
                    stream,
                    true,
                    "0A000",
                    &format!("unsupported startup parameter: {key}"),
                )
                .await?;
                return Ok(None);
            }
        }
        send(stream, b'R', &0_i32.to_be_bytes()).await?;
        for (key, value) in [
            ("server_version", "18.7"),
            ("server_encoding", "UTF8"),
            ("client_encoding", "UTF8"),
            (
                "DateStyle",
                params
                    .get("datestyle")
                    .map(String::as_str)
                    .unwrap_or("ISO, MDY"),
            ),
            (
                "TimeZone",
                params.get("timezone").map(String::as_str).unwrap_or("UTC"),
            ),
            (
                "IntervalStyle",
                if params.contains_key("options") {
                    "postgres_verbose"
                } else {
                    "postgres"
                },
            ),
            ("integer_datetimes", "on"),
            ("standard_conforming_strings", "on"),
            (
                "application_name",
                params
                    .get("application_name")
                    .map(String::as_str)
                    .unwrap_or(""),
            ),
        ] {
            send(stream, b'S', format!("{key}\0{value}\0").as_bytes()).await?;
        }
        let mut identity = SESSION_ID
            .fetch_add(1, Ordering::Relaxed)
            .to_be_bytes()
            .to_vec();
        let mut secret = [0; 4];
        std::fs::File::open("/dev/urandom")?.read_exact(&mut secret)?;
        identity.extend_from_slice(&secret);
        send(stream, b'K', &identity).await?;
        send(stream, b'Z', b"I").await?;
        return Ok(Some(
            databases
                .get(
                    params
                        .get("database")
                        .map(String::as_str)
                        .unwrap_or("postgres"),
                )
                .context("database missing")?
                .clone(),
        ));
    }
    bail!("too many encryption negotiation requests")
}

async fn query(stream: &mut TcpStream, data: &[u8], session: &mut sql::Session) -> Result<()> {
    ensure!(data.last() == Some(&0), "query missing terminator");
    ensure!(
        !data[..data.len() - 1].contains(&0),
        "query contains embedded terminator"
    );
    let text = match std::str::from_utf8(&data[..data.len() - 1]) {
        Ok(text) => text,
        Err(_) => {
            session.fail();
            error(stream, false, "22021", "query is not valid UTF8").await?;
            return send(stream, b'Z', &[session.status()]).await;
        }
    };
    if text.trim().is_empty() {
        send(stream, b'I', &[]).await?;
    } else {
        let result = session.query(text).await;
        match result {
            Ok((result, notice)) => {
                if let Some(notice) = notice {
                    let fields = format!(
                        "SWARNING\0VWARNING\0C{}\0M{}\0\0",
                        notice.code, notice.message
                    );
                    send(stream, b'N', fields.as_bytes()).await?;
                }
                if result.tag.is_empty() {
                    send(stream, b'I', &[]).await?;
                } else {
                    if !result.columns.is_empty() {
                        let mut description = (result.columns.len() as i16).to_be_bytes().to_vec();
                        for column in &result.columns {
                            description.extend_from_slice(column.name.as_bytes());
                            description.push(0);
                            description.extend_from_slice(&0_i32.to_be_bytes());
                            description.extend_from_slice(&0_i16.to_be_bytes());
                            description.extend_from_slice(&column.ty.oid().to_be_bytes());
                            description.extend_from_slice(&column.ty.size().to_be_bytes());
                            description.extend_from_slice(&(-1_i32).to_be_bytes());
                            description.extend_from_slice(&0_i16.to_be_bytes());
                        }
                        send(stream, b'T', &description).await?;
                        for values in &result.rows {
                            let mut row = (values.len() as i16).to_be_bytes().to_vec();
                            for value in values {
                                match value.wire() {
                                    Some(text) => {
                                        row.extend_from_slice(&(text.len() as i32).to_be_bytes());
                                        row.extend_from_slice(text.as_bytes());
                                    }
                                    None => row.extend_from_slice(&(-1_i32).to_be_bytes()),
                                }
                            }
                            send(stream, b'D', &row).await?;
                        }
                    }
                    send(stream, b'C', format!("{}\0", result.tag).as_bytes()).await?;
                }
            }
            Err(failure) => {
                let mut fields =
                    format!("SERROR\0VERROR\0C{}\0M{}\0", failure.code, failure.message);
                if let Some(position) = failure.position {
                    fields.push_str(&format!("P{position}\0"));
                }
                if let Some(hint) = failure.hint {
                    fields.push_str(&format!("H{hint}\0"));
                }
                if let Some(detail) = failure.detail {
                    fields.push_str(&format!("D{detail}\0"));
                }
                fields.push('\0');
                send(stream, b'E', fields.as_bytes()).await?;
            }
        }
    }
    send(stream, b'Z', &[session.status()]).await
}

pub async fn session(mut stream: TcpStream, databases: Arc<crate::Databases>) -> Result<()> {
    stream.set_nodelay(true)?;
    let Some(catalog) = startup(&mut stream, &databases).await? else {
        return Ok(());
    };
    let mut session = sql::Session::new(catalog);
    loop {
        let frame = timeout(DEADLINE, async {
            let tag = stream.read_u8().await?;
            let data = body(&mut stream, MAX_FRAME).await?;
            Ok::<_, anyhow::Error>((tag, data))
        })
        .await??;
        match frame {
            (b'X', data) if data.is_empty() => return Ok(()),
            (b'Q', data) => query(&mut stream, &data, &mut session).await?,
            _ => {
                error(
                    &mut stream,
                    true,
                    "0A000",
                    "only simple-query protocol is supported",
                )
                .await?;
                return Ok(());
            }
        }
    }
}
