use super::types::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, Mac};
use md5::Md5;
use sha2::{Digest, Sha256};

type Hmac256 = Hmac<Sha256>;
pub(super) const MAX_ITERATIONS: u32 = 100_000;
const MAX_VERIFIER: usize = 512;

#[derive(Clone, Copy, Debug)]
pub struct Policy {
    pub md5: bool,
    pub warn: bool,
    pub iterations: u32,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            md5: false,
            warn: true,
            iterations: 4096,
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Input(pub String);
impl std::fmt::Debug for Input {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

fn md5_secret(password: &str, role: &str) -> String {
    let hash = Md5::new()
        .chain_update(password)
        .chain_update(role)
        .finalize();
    format!("md5{hash:x}")
}

fn is_md5(value: &str) -> bool {
    value.len() == 35
        && value.strip_prefix("md5").is_some_and(|s| {
            s.bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        })
}

struct Scram {
    iterations: u32,
    salt: Vec<u8>,
    server: [u8; 32],
}

fn parse_scram(value: &str) -> Option<Scram> {
    let (rounds, rest) = value.strip_prefix("SCRAM-SHA-256$")?.split_once(':')?;
    let iterations = rounds.parse::<u32>().ok().filter(|&n| n > 0)?;
    let (salt, keys) = rest.split_once('$')?;
    let (client, server) = keys.split_once(':')?;
    let salt = STANDARD.decode(salt).ok()?;
    let _: [u8; 32] = STANDARD.decode(client).ok()?.try_into().ok()?;
    let server = STANDARD.decode(server).ok()?.try_into().ok()?;
    Some(Scram {
        iterations,
        salt,
        server,
    })
}

pub(super) fn valid(value: &str) -> bool {
    value.len() <= MAX_VERIFIER
        && (is_md5(value) || parse_scram(value).is_some_and(|s| s.iterations <= MAX_ITERATIONS))
}

fn derive(password: &str, salt: &[u8], iterations: u32) -> Result<Hmac256> {
    if !(1..=MAX_ITERATIONS).contains(&iterations) {
        return Err(SqlError::new("54000", "SCRAM iteration limit exceeded"));
    }
    let normalized = stringprep::saslprep(password).unwrap_or(std::borrow::Cow::Borrowed(password));
    let mut salted = [0; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(normalized.as_bytes(), salt, iterations, &mut salted);
    Ok(Hmac256::new_from_slice(&salted).expect("HMAC accepts a SHA-256 key"))
}

fn generate(password: &str, iterations: u32) -> Result<String> {
    let mut salt = [0; 16];
    getrandom::fill(&mut salt)
        .map_err(|_| SqlError::new("58000", "could not generate password salt"))?;
    let key = derive(password, &salt, iterations)?;
    let client = key
        .clone()
        .chain_update(b"Client Key")
        .finalize()
        .into_bytes();
    let stored = Sha256::digest(client);
    let server = key.chain_update(b"Server Key").finalize().into_bytes();
    Ok(format!(
        "SCRAM-SHA-256${iterations}:{}${}:{}",
        STANDARD.encode(salt),
        STANDARD.encode(stored),
        STANDARD.encode(server)
    ))
}

pub(super) fn store(
    role: &str,
    input: Input,
    policy: Policy,
    notices: &mut Vec<SqlError>,
) -> Result<Option<String>> {
    let value = input.0;
    let scram = parse_scram(&value);
    let md5 = is_md5(&value);
    if scram.is_some() && value.len() > MAX_VERIFIER {
        return Err(SqlError::new("54000", "encrypted password is too long")
            .detail("Encrypted passwords must be no longer than 512 bytes."));
    }
    // PostgreSQL also clears imported verifiers that authenticate the empty password.
    let empty = if let Some(s) = &scram {
        derive("", &s.salt, s.iterations)?
            .chain_update(b"Server Key")
            .verify_slice(&s.server)
            .is_ok()
    } else {
        value.is_empty() || (md5 && value == md5_secret("", role))
    };
    if empty {
        notices.push(SqlError::new(
            "00000",
            "empty string is not a valid password, clearing password",
        ));
        return Ok(None);
    }
    let secret = if md5 || scram.is_some() {
        value
    } else if policy.md5 {
        md5_secret(&value, role)
    } else {
        generate(&value, policy.iterations)?
    };
    if policy.warn && is_md5(&secret) {
        notices.push(SqlError::new("01P01","setting an MD5-encrypted password")
            .detail("MD5 password support is deprecated and will be removed in a future release of PostgreSQL.")
            .hint("Refer to the PostgreSQL documentation for details about migrating to another password type."));
    }
    Ok(Some(secret))
}
