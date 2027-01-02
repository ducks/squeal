mod extended;
mod idle;
use crate::copy_directory::Directories;
use crate::sql::{self, encoding};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

const MAX_SIMPLE_QUERY: usize = 4 * 1024 * 1024;
const MAX_FRAME: usize = 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(30);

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
) -> Result<Option<sql::Session>> {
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
        let skip_events = params
            .get("options")
            .is_some_and(|value| value.split_whitespace().eq(["-c", "event_triggers=off"]));
        for (key, value) in &params {
            let accepted = match key.as_str() {
                "user" | "application_name" => true,
                "database" => databases.contains_key(value),
                "datestyle" => ["ISO, MDY", "Postgres, MDY"].contains(&value.as_str()),
                "timezone" => ["UTC", "America/Los_Angeles"].contains(&value.as_str()),
                "options" => {
                    skip_events
                        || value.split_whitespace().collect::<Vec<_>>().as_slice()
                            == ["-c", "intervalstyle=postgres_verbose"]
                }
                "client_encoding" => sql::Settings::supports_client_encoding(value),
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
        let mut settings = sql::Settings::default();
        for (key, value) in &params {
            let setting = match key.as_str() {
                "client_encoding" => Some(("client_encoding", value.as_str())),
                "datestyle" => Some(("DateStyle", value.as_str())),
                "timezone" => Some(("TimeZone", value.as_str())),
                "options" if !skip_events => Some(("IntervalStyle", "postgres_verbose")),
                _ => None,
            };
            if let Some((name, value)) = setting {
                settings
                    .assign(name, value)
                    .map_err(|error| anyhow::anyhow!(error.message))?;
            }
        }
        let client_encoding = settings.get("client_encoding").expect("known setting").1;
        send(stream, b'R', &0_i32.to_be_bytes()).await?;
        for (key, value) in [
            ("server_version", "18.7"),
            ("server_encoding", "UTF8"),
            ("client_encoding", client_encoding.as_str()),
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
                if !skip_events && params.contains_key("options") {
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
        send(stream, b'S', b"search_path\0\"$user\", public\0").await?;
        let instance = databases
            .get(
                params
                    .get("database")
                    .map(String::as_str)
                    .unwrap_or("postgres"),
            )
            .context("database missing")?;
        let mut session = sql::Session::with_settings(instance.db.clone(), settings);
        let user = &params["user"];
        let mut end = user.len().min(63);
        while !user.is_char_boundary(end) {
            end -= 1;
        }
        session.user = user[..end].to_owned();
        // Normal connections must not wait behind an unrelated open transaction.
        if skip_events || instance.login.load(std::sync::atomic::Ordering::Acquire) {
            if let Err(e) = session.login(skip_events).await {
                error(stream, true, e.code, &e.message).await?;
                return Ok(None);
            }
            send_notices(stream, session.take_notices(), session.client_encoding()).await?;
        }
        let mut identity = session.endpoint.id.to_be_bytes().to_vec();
        let mut secret = [0; 4];
        std::fs::File::open("/dev/urandom")?.read_exact(&mut secret)?;
        identity.extend_from_slice(&secret);
        send(stream, b'K', &identity).await?;
        send(stream, b'Z', b"I").await?;
        return Ok(Some(session));
    }
    bail!("too many encryption negotiation requests")
}

fn message_bytes(fields: &str, name: &str) -> Vec<u8> {
    encoding::encode(fields, name).unwrap_or_else(|_| {
        fields
            .chars()
            .map(|c| if c.is_ascii() { c as u8 } else { b'?' })
            .collect()
    })
}

async fn notification(stream: &mut TcpStream, packet: &[u8], name: &str) -> Result<()> {
    if encoding::utf8(name) {
        return send(stream, b'A', packet).await;
    }
    let mut converted = packet[..4].to_vec();
    match encoding::encode(std::str::from_utf8(&packet[4..])?, name) {
        Ok(bytes) => converted.extend(bytes),
        Err(failure) => return sql_error(stream, failure, name).await,
    }
    send(stream, b'A', &converted).await
}

async fn sql_error(stream: &mut TcpStream, failure: sql::SqlError, name: &str) -> Result<()> {
    let mut fields = format!("SERROR\0VERROR\0C{}\0M{}\0", failure.code, failure.message);
    if let Some(position) = failure.position {
        fields.push_str(&format!("P{position}\0"));
    }
    if let Some(hint) = failure.hint {
        fields.push_str(&format!("H{hint}\0"));
    }
    if let Some(constraint) = failure.constraint {
        fields.push_str(&format!("n{constraint}\0"));
    }
    if let Some(context) = failure.context {
        fields.push_str(&format!("W{context}\0"));
    }
    if let Some(detail) = failure.detail {
        fields.push_str(&format!("D{detail}\0"));
    }
    fields.push('\0');
    send(stream, b'E', &message_bytes(&fields, name)).await
}

async fn report_settings(stream: &mut TcpStream, session: &mut sql::Session) -> Result<()> {
    for (name, value) in session.parameter_status_changes() {
        send(stream, b'S', format!("{name}\0{value}\0").as_bytes()).await?;
    }
    Ok(())
}

async fn description(
    stream: &mut TcpStream,
    registry: &sql::enums::Registry,
    columns: &[sql::Column],
    formats: &[i16],
    name: &str,
) -> Result<()> {
    let mut data = (columns.len() as i16).to_be_bytes().to_vec();
    for (column, format) in columns.iter().zip(formats) {
        if encoding::utf8(name) {
            data.extend_from_slice(column.name.as_bytes());
        } else {
            data.extend(
                encoding::encode(&column.name, name).map_err(|e| anyhow::anyhow!(e.message))?,
            );
        }
        data.push(0);
        data.extend_from_slice(&0_i32.to_be_bytes());
        data.extend_from_slice(&0_i16.to_be_bytes());
        data.extend_from_slice(&column.ty.domain_base().oid().to_be_bytes());
        data.extend_from_slice(&registry.field_size(column.ty.domain_base()).to_be_bytes());
        data.extend_from_slice(&column.ty.domain_base().typmod().to_be_bytes());
        data.extend_from_slice(&format.to_be_bytes());
    }
    send(stream, b'T', &data).await
}

async fn send_notices(stream: &mut TcpStream, notices: Vec<sql::Notice>, name: &str) -> Result<()> {
    for sql::SqlError {
        info,
        warning,
        code,
        message,
        position,
        detail,
        hint,
        context,
        ..
    } in notices
    {
        let severity = if info {
            "INFO"
        } else if warning || code.starts_with("01") || matches!(code, "22P06" | "22023" | "42601") {
            "WARNING"
        } else {
            "NOTICE"
        };
        let mut fields = format!("S{severity}\0V{severity}\0C{code}\0M{message}\0");
        if let Some(detail) = detail {
            fields.push_str(&format!("D{detail}\0"));
        }
        if let Some(hint) = hint {
            fields.push_str(&format!("H{hint}\0"));
        }
        if let Some(context) = context {
            fields.push_str(&format!("W{context}\0"));
        }
        if let Some(pos) = position {
            fields.push_str(&format!("P{pos}\0"));
        }
        fields.push('\0');
        send(stream, b'N', &message_bytes(&fields, name)).await?;
    }
    Ok(())
}

async fn send_reply(
    stream: &mut TcpStream,
    reply: extended::Reply,
    context: sql::EvaluationContext<'_>,
    name: &str,
    session: &mut sql::Session,
    finish_batch: bool,
) -> Result<()> {
    match reply {
        extended::Reply::Complete(tag) => send(stream, tag, &[]).await,
        extended::Reply::Nothing => Ok(()),
        extended::Reply::Description {
            returns_rows,
            parameters,
            columns,
            formats,
        } => {
            if let Some(parameters) = parameters {
                let mut data = (parameters.len() as i16).to_be_bytes().to_vec();
                for ty in parameters {
                    data.extend_from_slice(&ty.oid().to_be_bytes());
                }
                send(stream, b't', &data).await?;
            }
            if returns_rows {
                let types;
                let registry = if columns.iter().any(|c| matches!(c.ty, sql::Type::Base(_))) {
                    match session.enum_registry().await {
                        Ok(registry) => {
                            types = registry;
                            &types
                        }
                        Err(error) => {
                            session.fail();
                            return sql_error(stream, error, name).await;
                        }
                    }
                } else {
                    sql::enums::empty_registry()
                };
                description(stream, registry, &columns, &formats, name).await
            } else {
                send(stream, b'n', &[]).await
            }
        }
        extended::Reply::Executed(execution) => {
            let extended::Execution {
                output,
                formats,
                notice,
                failure,
            } = *execution;
            if let Some(notice) = notice {
                let fields = format!(
                    "SWARNING\0VWARNING\0C{}\0M{}\0\0",
                    notice.code, notice.message
                );
                send(stream, b'N', &message_bytes(&fields, name)).await?;
            }
            if output.tag.is_empty() && failure.is_none() {
                return send(stream, b'I', &[]).await;
            }
            let context = context.with_relations(&output.relations);
            for values in &output.rows {
                let mut row = (values.len() as i16).to_be_bytes().to_vec();
                for ((value, column), format) in values.iter().zip(&output.columns).zip(&formats) {
                    let bytes = if *format == 0 && !encoding::utf8(name) {
                        value
                            .wire_with_context(context)
                            .map(|s| encoding::encode(&s, name))
                            .transpose()
                    } else {
                        extended::encode(value, column.ty, *format, context)
                    };
                    match bytes {
                        Err(failure) => {
                            session.fail();
                            return sql_error(stream, failure, name).await;
                        }
                        Ok(Some(bytes)) => {
                            row.extend_from_slice(&(bytes.len() as i32).to_be_bytes());
                            row.extend_from_slice(&bytes);
                        }
                        Ok(None) => row.extend_from_slice(&(-1_i32).to_be_bytes()),
                    }
                }
                send(stream, b'D', &row).await?;
            }
            if finish_batch && failure.is_none() {
                if let Err(error) = session.finish_batch().await {
                    return sql_error(stream, error, name).await;
                }
            }
            match failure {
                Some(error) => sql_error(stream, error, name).await,
                None => send(stream, b'C', format!("{}\0", output.tag).as_bytes()).await,
            }
        }
    }
}

async fn query(
    stream: &mut TcpStream,
    data: &[u8],
    session: &mut sql::Session,
    idle: &mut idle::Timer,
    copy_directory: Arc<Directories>,
) -> Result<()> {
    ensure!(data.last() == Some(&0), "query missing terminator");
    ensure!(
        !data[..data.len() - 1].contains(&0),
        "query contains embedded terminator"
    );
    let name = session.client_encoding();
    let raw = &data[..data.len() - 1];
    let input = if encoding::utf8(name) {
        std::str::from_utf8(raw)
            .map(std::borrow::Cow::Borrowed)
            .map_err(|_| sql::SqlError::new("22021", "query is not valid UTF8"))
    } else {
        encoding::convert(raw, name).map(std::borrow::Cow::Owned)
    };
    let statements = input
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|text| session.simple_statements(text));
    send_notices(stream, session.take_notices(), name).await?;
    let statements = match statements {
        Ok(statements) => statements,
        Err(failure) => {
            session.fail();
            sql_error(stream, failure, name).await?;
            report_settings(stream, session).await?;
            return ready(stream, session, idle).await;
        }
    };
    if statements.is_empty() {
        send(stream, b'I', &[]).await?;
    }
    let count = statements.len();
    for (index, (offset, text)) in statements.into_iter().enumerate() {
        if let Err(error) = session.begin_simple_command().await {
            session.fail();
            sql_error(stream, error, session.client_encoding()).await?;
            break;
        }
        simple_statement(
            stream,
            text,
            offset,
            index + 1 == count,
            session,
            copy_directory.clone(),
        )
        .await?;
        session.finish_statement();
        if !session.in_batch() {
            break;
        }
    }
    report_settings(stream, session).await?;
    ready(stream, session, idle).await
}

async fn simple_statement(
    stream: &mut TcpStream,
    text: &str,
    offset: usize,
    last: bool,
    session: &mut sql::Session,
    copy_directory: Arc<Directories>,
) -> Result<()> {
    let name = session.client_encoding();
    let prior_context = session.evaluation_context();
    let result = if let Some(export) = session.copy_export(text).await {
        let result = match export {
            Ok(mut export) => {
                let written = if let Some(path) = export.path.take() {
                    match export.file_data() {
                        Ok(bytes) => copy_directory.save(path, bytes).await,
                        Err(error) => Err(error),
                    }
                } else {
                    let mut response = vec![0];
                    response.extend_from_slice(&(export.width() as i16).to_be_bytes());
                    response.resize(3 + 2 * export.width(), 0);
                    send(stream, b'H', &response).await?;
                    loop {
                        send_notices(stream, export.before_row(session), name).await?;
                        match export.next_frame() {
                            Ok(Some(row)) => send(stream, b'd', &row).await?,
                            Ok(None) => {
                                send(stream, b'c', &[]).await?;
                                break Ok(());
                            }
                            Err(error) => break Err(error),
                        }
                    }
                };
                match written {
                    Ok(()) => session
                        .sync_copy()
                        .await
                        .map(|_| (export.command(), None, None)),
                    Err(error) => Err(error),
                }
            }
            Err(error) => Err(error),
        };
        session.finish_statement();
        if result.is_err() {
            session.fail();
        }
        result
    } else {
        match session.start_copy(text).await {
            Ok(Some(mut input)) => {
                if let Some(path) = input.path.take() {
                    match copy_directory
                        .load(path)
                        .await
                        .and_then(|data| input.push(&data))
                    {
                        Ok(()) => session
                            .finish_copy(input)
                            .await
                            .map(|output| (output, None, None)),
                        Err(error) => {
                            session.fail();
                            Err(error)
                        }
                    }
                } else {
                    receive_copy(stream, session, input)
                        .await?
                        .map(|(output, notice)| (output, notice, None))
                }
            }
            Ok(None) => session.query_partial(text).await,
            Err(failure) => Err(failure),
        }
    };
    send_notices(stream, session.take_notices(), name).await?;
    match result {
        Ok((output, notice, failure)) => {
            let context = if failure.is_some() {
                prior_context
            } else {
                session.evaluation_context()
            };
            let formats = vec![0; output.columns.len()];
            if !output.columns.is_empty() || output.is_query {
                description(
                    stream,
                    &output.relations.enums,
                    &output.columns,
                    &formats,
                    name,
                )
                .await?;
            }
            send_reply(
                stream,
                extended::Reply::Executed(Box::new(extended::Execution {
                    output,
                    formats,
                    notice,
                    failure: failure.map(|error| error.offset(offset)),
                })),
                context,
                name,
                session,
                last && session.in_batch(),
            )
            .await?;
        }
        Err(failure) => {
            session.fail();
            sql_error(stream, failure.offset(offset), name).await?;
        }
    }
    Ok(())
}

async fn ready(
    stream: &mut TcpStream,
    session: &mut sql::Session,
    idle: &mut idle::Timer,
) -> Result<()> {
    if session.status() == b'I' {
        // Preserve progress toward ReadyForQuery under steady traffic.
        for _ in 0..session.endpoint.receiver.len() {
            let Ok(packet) = session.endpoint.receiver.try_recv() else {
                break;
            };
            notification(stream, &packet, session.client_encoding()).await?;
        }
    }
    session.finish_statement();
    idle.arm(session.idle_transaction_timeout_millis());
    send(stream, b'Z', &[session.status()]).await
}

async fn receive_copy(
    stream: &mut TcpStream,
    session: &mut sql::Session,
    mut input: sql::copy_input::CopyInput,
) -> Result<std::result::Result<(sql::Output, Option<sql::SqlError>), sql::SqlError>> {
    let mut response = vec![0];
    response.extend_from_slice(&(input.width() as u16).to_be_bytes());
    response.resize(3 + input.width() * 2, 0);
    send(stream, b'G', &response).await?;
    loop {
        let (tag, data) = timeout(DEADLINE, async {
            let tag = stream.read_u8().await?;
            Ok::<_, anyhow::Error>((tag, body(stream, MAX_FRAME).await?))
        })
        .await??;
        let failure = match tag {
            b'd' => match input.push(&data) {
                Ok(()) => continue,
                Err(error) => error,
            },
            b'c' if data.is_empty() => {
                return Ok(session
                    .finish_copy(input)
                    .await
                    .map(|output| (output, None)));
            }
            b'f' if data.last() == Some(&0) && !data[..data.len() - 1].contains(&0) => {
                sql::SqlError::new(
                    "57014",
                    format!(
                        "COPY from stdin failed: {}",
                        String::from_utf8_lossy(&data[..data.len() - 1])
                    ),
                )
            }
            b'H' | b'S' if data.is_empty() => continue,
            b'X' if data.is_empty() => bail!("client terminated during COPY"),
            _ => {
                bail!("invalid frontend message during COPY");
            }
        };
        session.fail();
        return Ok(Err(failure));
    }
}

pub async fn session(
    mut stream: TcpStream,
    databases: Arc<crate::Databases>,
    copy_directory: Arc<Directories>,
) -> Result<()> {
    stream.set_nodelay(true)?;
    let Some(mut session) = startup(&mut stream, &databases).await? else {
        return Ok(());
    };
    session.file_roots = copy_directory.clone();
    let mut extended = extended::State::default();
    let mut idle = idle::Timer::default();
    loop {
        let (deadline, idle_expiration) = idle.read_deadline(DEADLINE);
        let frame = match tokio::time::timeout_at(deadline, async {
            // Only race the cancellation-safe tag read. Once it wins,
            // consume the full frontend frame before writing notifications.
            let tag = loop {
                tokio::select! {
                    biased;
                    tag = stream.read_u8() => break tag?,
                    Some(packet) = session.endpoint.receiver.recv(), if session.status() == b'I' && !extended.discard => {
                        notification(&mut stream, &packet, session.client_encoding()).await?;
                    }
                }
            };
            let limit = if tag == b'Q' {
                MAX_SIMPLE_QUERY
            } else {
                MAX_FRAME
            };
            let data = body(&mut stream, limit).await?;
            Ok::<_, anyhow::Error>((tag, data))
        })
        .await
        {
            Ok(result) => result?,
            Err(_) if idle_expiration => {
                // Release private state and locks before attempting a potentially blocked write.
                drop(extended);
                drop(session);
                error(
                    &mut stream,
                    true,
                    "25P03",
                    "terminating connection due to idle-in-transaction timeout",
                )
                .await?;
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        };
        idle.clear();
        if extended.discard && !matches!(frame.0, b'S' | b'X') {
            continue;
        }
        if matches!(frame.0, b'Q' | b'F' | b'P' | b'B' | b'E' | b'D') {
            match sql::clock::MessageTime::now() {
                Ok(time) => session.start_message(time),
                Err(failure) => {
                    error(&mut stream, true, failure.code, &failure.message).await?;
                    return Ok(());
                }
            }
        }
        match frame {
            // PostgreSQL ignores leftover copy frames after an input error.
            (b'd' | b'c' | b'f', _) => continue,
            (b'X', data) if data.is_empty() => return Ok(()),
            (b'Q', data) => {
                extended.simple_query();
                query(
                    &mut stream,
                    &data,
                    &mut session,
                    &mut idle,
                    copy_directory.clone(),
                )
                .await?;
                extended.reap(&mut session);
                if session.status() == b'I' {
                    extended.clear_portal();
                }
            }
            (b'F', data) => {
                let result = if session.status() == b'E' {
                    Err(sql::SqlError::new(
                        "25P02",
                        "current transaction is aborted, commands ignored until end of transaction block",
                    ))
                } else {
                    extended::function_call(&data, &mut session).await
                };
                match result {
                    Ok(data) => send(&mut stream, b'V', &data).await?,
                    Err(failure) => {
                        extended.fail(&mut session);
                        extended.discard = false;
                        sql_error(&mut stream, failure, session.client_encoding()).await?;
                    }
                }
                session.finish_statement();
                extended.reap(&mut session);
                report_settings(&mut stream, &mut session).await?;
                ready(&mut stream, &mut session, &mut idle).await?;
            }
            (b'S', data) if data.is_empty() => {
                extended.discard = false;
                let status = match session.sync().await {
                    Ok(outcome) => {
                        if outcome.transaction_ended && outcome.status != b'E' {
                            extended.clear_portal();
                        }
                        outcome.status
                    }
                    Err(failure) => {
                        extended.clear_portal();
                        sql_error(&mut stream, failure, session.client_encoding()).await?;
                        session.status()
                    }
                };
                extended.reap(&mut session);
                report_settings(&mut stream, &mut session).await?;
                debug_assert_eq!(status, session.status());
                ready(&mut stream, &mut session, &mut idle).await?;
            }
            (tag @ (b'P' | b'B' | b'D' | b'E' | b'C' | b'H'), data) => {
                let name = session.client_encoding();
                if tag != b'H' && !encoding::utf8(name) {
                    extended.fail(&mut session);
                    error(
                        &mut stream,
                        false,
                        "0A000",
                        "extended query protocol requires UTF8 client encoding",
                    )
                    .await?;
                    continue;
                }
                let prior_context = session.evaluation_context();
                match extended.handle(tag, &data, &mut session).await {
                    Ok(reply) => {
                        send_notices(&mut stream, session.take_notices(), name).await?;
                        let context = if matches!(
                            &reply,
                            extended::Reply::Executed(execution) if execution.failure.is_some()
                        ) {
                            prior_context
                        } else {
                            session.evaluation_context()
                        };
                        send_reply(&mut stream, reply, context, name, &mut session, false).await?
                    }
                    Err(failure) => {
                        if tag == b'P' {
                            send_notices(&mut stream, session.take_notices(), name).await?;
                        }
                        extended.fail(&mut session);
                        sql_error(&mut stream, failure, session.client_encoding()).await?;
                    }
                }
                if tag == b'E' || extended.discard {
                    session.finish_statement();
                }
                extended.reap(&mut session);
            }
            _ => {
                error(&mut stream, true, "0A000", "unsupported frontend message").await?;
                return Ok(());
            }
        }
    }
}
