use crate::{
    fault,
    sql::{Catalog, CatalogDelta},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

// Process-wide successful syncs, including the frame header and checksum.
pub(crate) static WAL_TOTALS: Mutex<(i64, u64)> = Mutex::new((0, 0));

mod preallocated;

const FILE_HEADER: u64 = 40;
const RECORD_HEADER: usize = 56;
const MAX_RECORD: u64 = 128 * 1024 * 1024;
const WAL_MAGIC: &[u8; 8] = b"SQWAL001";
const CHECKPOINT_MAGIC: &[u8; 8] = b"SQCHK001";
const RECORD_MAGIC: &[u8; 8] = b"SQREC001";
const DELTA_MAGIC: &[u8; 8] = b"SQDEL001";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format_version: u32,
    databases: Vec<String>,
}

pub struct Recovered {
    pub name: String,
    pub catalog: Catalog,
    pub store: Store,
}
pub struct Opened {
    pub lock: File,
    pub databases: Vec<Recovered>,
}
pub struct Store {
    failed: Arc<Mutex<bool>>,
    directory: PathBuf,
    identity: [u8; 32],
    wal: File,
    boundary: Option<preallocated::Boundary>,
    sequence: u64,
    checkpoint_every: u64,
    since_checkpoint: u64,
}

fn private_metadata(path: &Path, directory: bool) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        !metadata.file_type().is_symlink(),
        "symlinks are not allowed: {}",
        path.display()
    );
    ensure!(
        if directory {
            metadata.is_dir()
        } else {
            metadata.is_file()
        },
        "invalid storage file type: {}",
        path.display()
    );
    // The data directory is a private store owned by this server's OS user.
    ensure!(
        metadata.uid() == unsafe { libc::geteuid() },
        "storage owner differs from server user: {}",
        path.display()
    );
    ensure!(
        metadata.permissions().mode() & 0o077 == 0,
        "storage must be owner-only (0700 directories, 0600 files): {}",
        path.display()
    );
    Ok(())
}

fn open_existing(path: &Path) -> Result<File> {
    private_metadata(path, false)?;
    Ok(OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?)
}

fn create_file(path: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?)
}

fn temporary_file(path: &Path) -> Result<File> {
    if path.try_exists()? {
        let file = open_existing(path)?;
        file.set_len(0)?;
        Ok(file)
    } else {
        create_file(path)
    }
}

fn sync_directory(path: &Path) -> Result<()> {
    File::open(path)?.sync_all()?;
    Ok(())
}
fn create_directory(path: &Path) -> Result<()> {
    fs::DirBuilder::new().mode(0o700).create(path)?;
    sync_directory(
        path.parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )
}
fn header(magic: &[u8; 8], identity: &[u8; 32]) -> Vec<u8> {
    let mut bytes = magic.to_vec();
    bytes.extend_from_slice(identity);
    bytes
}
fn check_header(file: &mut File, magic: &[u8; 8], identity: &[u8; 32]) -> Result<()> {
    file.seek(SeekFrom::Start(0))?;
    let mut bytes = [0; FILE_HEADER as usize];
    file.read_exact(&mut bytes)
        .context("truncated storage file header")?;
    ensure!(
        bytes.as_slice() == header(magic, identity),
        "storage header/version/database identity mismatch"
    );
    Ok(())
}

pub fn open(
    path: &Path,
    requested: &[String],
    checkpoint_every: u64,
    preallocate: bool,
) -> Result<Opened> {
    ensure!(checkpoint_every > 0, "checkpoint interval must be positive");
    if !path.try_exists()? {
        create_directory(path)?;
    }
    private_metadata(path, true)?;
    let path = path.canonicalize()?;
    let manifest_path = path.join("FORMAT");
    if !manifest_path.try_exists()? {
        for entry in fs::read_dir(&path)? {
            ensure!(
                entry?.file_name() == ".squeal.lock",
                "unrecognized or incompletely initialized data directory; refusing to overwrite it"
            );
        }
    }
    let lock_path = path.join(".squeal.lock");
    let lock = if lock_path.try_exists()? {
        open_existing(&lock_path)?
    } else {
        match create_file(&lock_path) {
            Ok(file) => file,
            Err(error) if lock_path.try_exists()? => open_existing(&lock_path)
                .with_context(|| format!("open lock after creation race: {error}"))?,
            Err(error) => return Err(error),
        }
    };
    let result = unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    ensure!(
        result == 0,
        "data directory is already locked or lock failed: {}",
        std::io::Error::last_os_error()
    );
    let initialize = !manifest_path.try_exists()?;
    let manifest = if initialize {
        let names: BTreeSet<_> = requested.iter().cloned().collect();
        Manifest {
            format_version: 1,
            databases: names.into_iter().collect(),
        }
    } else {
        let file = open_existing(&manifest_path)?;
        ensure!(file.metadata()?.len() <= 65536, "manifest too large");
        serde_json::from_reader(file).context("invalid storage manifest")?
    };
    ensure!(
        manifest.format_version == 1,
        "unsupported storage format version {}",
        manifest.format_version
    );
    ensure!(
        !manifest.databases.is_empty() && manifest.databases.len() <= 64,
        "invalid database count"
    );
    let mut unique = BTreeSet::new();
    for name in &manifest.databases {
        ensure!(
            !name.is_empty() && name.len() <= 1024 && !name.contains('\0') && unique.insert(name),
            "invalid or duplicate database name"
        );
    }
    ensure!(
        manifest.databases.iter().any(|name| name == "postgres"),
        "postgres database missing from manifest"
    );
    for name in requested {
        ensure!(
            unique.contains(name),
            "database {name} is not in this store; adding databases to existing stores is not implemented"
        );
    }
    if !initialize {
        let mut allowed: BTreeSet<_> = [
            "FORMAT".to_string(),
            "FORMAT.tmp".into(),
            ".squeal.lock".into(),
        ]
        .into_iter()
        .collect();
        for name in &manifest.databases {
            allowed.insert(format!("db-{:x}", Sha256::digest(name.as_bytes())));
        }
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            ensure!(
                allowed.contains(&entry.file_name().to_string_lossy().into_owned()),
                "unexpected data-directory entry: {}",
                entry.path().display()
            );
            private_metadata(&entry.path(), entry.file_type()?.is_dir())?;
        }
    }
    let mut databases = Vec::new();
    let failed = Arc::new(Mutex::new(false));
    for name in &manifest.databases {
        let identity: [u8; 32] = Sha256::digest(name.as_bytes()).into();
        let directory = path.join(format!("db-{:x}", Sha256::digest(name.as_bytes())));
        if initialize {
            create_directory(&directory)?;
            let mut wal = create_file(&directory.join("wal"))?;
            if preallocate {
                preallocated::initialize(&mut wal, &identity)?;
            } else {
                wal.write_all(&header(WAL_MAGIC, &identity))?;
            }
            wal.sync_all()?;
            sync_directory(&directory)?;
        }
        private_metadata(&directory, true)?;
        for entry in fs::read_dir(&directory)? {
            let entry = entry?;
            private_metadata(&entry.path(), false)?;
            ensure!(
                ["wal", "checkpoint", "checkpoint.tmp"]
                    .contains(&entry.file_name().to_string_lossy().as_ref()),
                "unexpected database file: {}",
                entry.path().display()
            );
        }
        let mut store = Store {
            failed: failed.clone(),
            wal: open_existing(&directory.join("wal"))?,
            boundary: None,
            directory,
            identity,
            sequence: 0,
            checkpoint_every,
            since_checkpoint: 0,
        };
        let catalog = store
            .recover()
            .with_context(|| format!("recover database {name}"))?;
        databases.push(Recovered {
            name: name.clone(),
            catalog,
            store,
        });
    }
    if initialize {
        let mut file = temporary_file(&path.join("FORMAT.tmp"))?;
        serde_json::to_writer(&mut file, &manifest)?;
        file.sync_all()?;
        fs::rename(path.join("FORMAT.tmp"), &manifest_path)?;
        sync_directory(&path)?;
    }
    Ok(Opened { lock, databases })
}

fn encode(sequence: u64, catalog: &Catalog) -> Result<Vec<u8>> {
    catalog
        .validate()
        .map_err(|e| anyhow::anyhow!("invalid catalog: {}", e.message))?;
    let payload = serde_json::to_vec(catalog)?;
    encode_payload(sequence, RECORD_MAGIC, &payload)
}

fn encode_payload(sequence: u64, magic: &[u8; 8], payload: &[u8]) -> Result<Vec<u8>> {
    ensure!(
        payload.len() as u64 <= MAX_RECORD,
        "catalog exceeds storage record limit"
    );
    let seq = sequence.to_be_bytes();
    let length = (payload.len() as u64).to_be_bytes();
    let mut hash = Sha256::new();
    hash.update(seq);
    hash.update(length);
    hash.update(payload);
    let mut record = Vec::with_capacity(RECORD_HEADER + payload.len());
    record.extend_from_slice(magic);
    record.extend_from_slice(&seq);
    record.extend_from_slice(&length);
    record.extend_from_slice(&hash.finalize());
    record.extend_from_slice(payload);
    Ok(record)
}

enum Frame {
    End,
    Torn,
    Complete(u64, Box<Record>),
}
enum Record {
    Snapshot(Catalog),
    Delta(CatalogDelta),
}
fn read_frame(file: &mut File) -> Result<Frame> {
    read_frame_until(file, file.metadata()?.len())
}
fn read_frame_until(file: &mut File, end: u64) -> Result<Frame> {
    let remaining = end
        .checked_sub(file.stream_position()?)
        .context("invalid storage cursor")?;
    if remaining == 0 {
        return Ok(Frame::End);
    }
    if remaining < RECORD_HEADER as u64 {
        return Ok(Frame::Torn);
    }
    let mut header = [0; RECORD_HEADER];
    file.read_exact(&mut header)?;
    ensure!(
        &header[..8] == RECORD_MAGIC || &header[..8] == DELTA_MAGIC,
        "invalid record magic"
    );
    let sequence = u64::from_be_bytes(header[8..16].try_into()?);
    let length = u64::from_be_bytes(header[16..24].try_into()?);
    ensure!(
        sequence > 0 && length <= MAX_RECORD,
        "invalid record sequence or length"
    );
    if remaining - (RECORD_HEADER as u64) < length {
        return Ok(Frame::Torn);
    }
    let mut payload = vec![0; length as usize];
    file.read_exact(&mut payload)?;
    let mut hash = Sha256::new();
    hash.update(&header[8..24]);
    hash.update(&payload);
    ensure!(
        hash.finalize().as_slice() == &header[24..56],
        "record checksum mismatch"
    );
    let record = if &header[..8] == RECORD_MAGIC {
        let catalog: Catalog =
            serde_json::from_slice(&payload).context("invalid catalog encoding")?;
        catalog
            .validate()
            .map_err(|e| anyhow::anyhow!("invalid stored catalog: {}", e.message))?;
        Record::Snapshot(catalog)
    } else {
        let delta: CatalogDelta =
            serde_json::from_slice(&payload).context("invalid delta encoding")?;
        ensure!(
            delta.base_sequence.checked_add(1) == Some(sequence),
            "invalid delta predecessor sequence"
        );
        delta.validate_shape()?;
        Record::Delta(delta)
    };
    Ok(Frame::Complete(sequence, Box::new(record)))
}

impl Store {
    fn recover(&mut self) -> Result<Catalog> {
        let mut catalog = Catalog::default();
        let checkpoint = self.directory.join("checkpoint");
        if checkpoint.try_exists()? {
            let mut file = open_existing(&checkpoint)?;
            check_header(&mut file, CHECKPOINT_MAGIC, &self.identity)?;
            match read_frame(&mut file)? {
                Frame::Complete(sequence, record) => {
                    let Record::Snapshot(restored) = *record else {
                        bail!("checkpoint cannot contain a delta");
                    };
                    self.sequence = sequence;
                    catalog = restored;
                }
                _ => bail!("checkpoint is empty or truncated"),
            }
            ensure!(
                matches!(read_frame(&mut file)?, Frame::End),
                "checkpoint has trailing data"
            );
        }
        let mut magic = [0; 8];
        self.wal.seek(SeekFrom::Start(0))?;
        self.wal.read_exact(&mut magic)?;
        let mut previous: Option<u64> = None;
        let end = if &magic == preallocated::MAGIC {
            let boundary = preallocated::Boundary::read(&mut self.wal, &self.identity)?;
            ensure!(
                boundary.base <= self.sequence && self.sequence <= boundary.sequence,
                "WAL boundary does not cover checkpoint sequence"
            );
            previous = Some(boundary.base);
            self.boundary = Some(boundary);
            boundary.end
        } else {
            check_header(&mut self.wal, WAL_MAGIC, &self.identity)?;
            self.wal.metadata()?.len()
        };
        loop {
            let start = self.wal.stream_position()?;
            match read_frame_until(&mut self.wal, end)? {
                Frame::End => break,
                Frame::Torn => {
                    ensure!(
                        self.boundary.is_none(),
                        "torn record inside WAL logical end"
                    );
                    eprintln!(
                        "recovery: discarding torn WAL suffix at byte {start} in {}",
                        self.directory.display()
                    );
                    self.wal.set_len(start)?;
                    self.wal.sync_all()?;
                    break;
                }
                Frame::Complete(sequence, restored) => {
                    if let Some(previous) = previous {
                        ensure!(
                            Some(sequence) == previous.checked_add(1),
                            "non-contiguous WAL sequence"
                        );
                    }
                    if sequence > self.sequence {
                        ensure!(
                            sequence == self.sequence + 1,
                            "WAL is missing a committed-state predecessor"
                        );
                        self.sequence = sequence;
                        catalog = match *restored {
                            Record::Snapshot(restored) => restored,
                            Record::Delta(delta) => delta.apply(&catalog)?,
                        };
                        ensure!(
                            catalog.snapshot_size()? as u64 <= MAX_RECORD,
                            "replayed catalog exceeds storage record limit"
                        );
                        self.since_checkpoint += 1;
                    }
                    previous = Some(sequence);
                }
            }
        }
        if let Some(boundary) = self.boundary {
            ensure!(
                previous == Some(boundary.sequence) && self.sequence == boundary.sequence,
                "WAL boundary sequence mismatch"
            );
            // Complete any interrupted capacity initialization before reusing it.
            self.wal.sync_all()?;
            self.wal.seek(SeekFrom::Start(boundary.end))?;
        } else {
            self.wal.seek(SeekFrom::End(0))?;
        }
        Ok(catalog)
    }

    pub fn commit(
        &mut self,
        before: &Catalog,
        catalog: &Catalog,
        trace: &mut crate::commit_profile::Trace,
    ) -> Result<()> {
        self.with_health(|store| {
            trace.mark("storage_lock");
            let before = before
                .durable_catalog()
                .map_err(|e| anyhow::anyhow!("{}", e.message))?;
            let after = catalog
                .durable_catalog()
                .map_err(|e| anyhow::anyhow!("{}", e.message))?;
            store.append_commit(&before, &after, trace)
        })
    }

    pub fn force_checkpoint(&mut self, catalog: &Catalog) -> Result<()> {
        self.with_health(|store| {
            let mut trace = crate::commit_profile::Trace::new();
            let durable = catalog
                .durable_catalog()
                .map_err(|e| anyhow::anyhow!("{}", e.message))?;
            let catalog = &*durable;
            // Checkpoints require a positive WAL sequence even on a new database.
            if store.sequence == 0 {
                store.append_commit(catalog, catalog, &mut trace)?;
                if store.since_checkpoint == 0 {
                    return Ok(());
                }
            }
            store.write_snapshot(catalog, &mut trace)
        })
    }

    fn with_health(&mut self, write: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        // Serialize disk commits across the directory; a failed sync forbids later checkpoints.
        let health = self.failed.clone();
        let mut failed = health
            .lock()
            .map_err(|_| anyhow::anyhow!("storage lock poisoned"))?;
        ensure!(!*failed, "data directory unavailable after storage failure");
        let result = write(self);
        if result.is_err() {
            *failed = true;
        }
        result
    }

    pub fn healthy(&self) -> bool {
        self.failed.lock().is_ok_and(|failed| !*failed)
    }

    fn append_commit(
        &mut self,
        before: &Catalog,
        catalog: &Catalog,
        trace: &mut crate::commit_profile::Trace,
    ) -> Result<()> {
        let next = self
            .sequence
            .checked_add(1)
            .context("WAL sequence exhausted")?;
        trace.sequence(next);
        catalog
            .validate()
            .map_err(|e| anyhow::anyhow!("invalid catalog: {}", e.message))?;
        trace.mark("validate");
        let delta = catalog.delta_from(before, self.sequence);
        trace.mark("build_delta");
        ensure!(
            delta.snapshot_size(catalog)? as u64 <= MAX_RECORD,
            "catalog exceeds storage record limit"
        );
        trace.mark("snapshot_size");
        let payload = serde_json::to_vec(&delta)?;
        trace.mark("serialize_delta");
        let record = encode_payload(next, DELTA_MAGIC, &payload)?;
        trace.mark("frame_and_checksum");
        let new_boundary = if let Some(mut boundary) = self.boundary {
            boundary.end = boundary
                .end
                .checked_add(record.len() as u64)
                .context("WAL offset overflow")?;
            boundary.sequence = next;
            preallocated::grow(&mut self.wal, boundary.end)?;
            self.wal.seek(SeekFrom::Start(self.boundary.unwrap().end))?;
            Some(boundary)
        } else {
            self.wal.seek(SeekFrom::End(0))?;
            None
        };
        trace.mark("wal_capacity");
        fault::point("before_wal_write");
        if fault::selected("short_write") || fault::selected("disk_full") {
            self.wal.write_all(&record[..record.len() / 2])?;
            let error = if fault::selected("disk_full") {
                std::io::Error::from_raw_os_error(libc::ENOSPC)
            } else {
                std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "injected zero progress after short write",
                )
            };
            return Err(error.into());
        }
        self.wal.write_all(&record[..RECORD_HEADER])?;
        fault::point("after_wal_header");
        self.wal.write_all(&record[RECORD_HEADER..])?;
        fault::point("after_wal_write");
        if let Some(boundary) = new_boundary {
            boundary.write(&mut self.wal, &self.identity)?;
            fault::point("after_wal_boundary_write");
        }
        trace.mark("wal_write");
        if fault::selected("sync_failure") {
            return Err(std::io::Error::from_raw_os_error(libc::EIO).into());
        }
        if new_boundary.is_some() {
            self.wal.sync_data()?;
        } else {
            self.wal.sync_all()?;
        }
        self.boundary = new_boundary;
        {
            let mut totals = WAL_TOTALS.lock().unwrap();
            totals.0 = totals.0.saturating_add(1);
            totals.1 = totals.1.saturating_add(record.len() as u64);
        }
        trace.mark("wal_sync");
        fault::point("after_wal_sync");
        self.sequence = next;
        self.since_checkpoint += 1;
        if self.since_checkpoint >= self.checkpoint_every {
            self.write_snapshot(catalog, trace)?;
        }
        Ok(())
    }

    fn write_snapshot(
        &mut self,
        catalog: &Catalog,
        trace: &mut crate::commit_profile::Trace,
    ) -> Result<()> {
        trace.checkpoint();
        let checkpoint = encode(self.sequence, catalog)?;
        trace.mark("checkpoint_encode");
        self.checkpoint(&checkpoint, trace)?;
        self.since_checkpoint = 0;
        Ok(())
    }

    fn checkpoint(
        &mut self,
        record: &[u8],
        trace: &mut crate::commit_profile::Trace,
    ) -> Result<()> {
        let temporary = self.directory.join("checkpoint.tmp");
        let mut file = temporary_file(&temporary)?;
        file.write_all(&header(CHECKPOINT_MAGIC, &self.identity))?;
        file.write_all(record)?;
        trace.mark("checkpoint_write");
        file.sync_all()?;
        trace.mark("checkpoint_sync");
        fault::point("after_checkpoint_sync");
        fs::rename(&temporary, self.directory.join("checkpoint"))?;
        trace.mark("checkpoint_rename");
        fault::point("after_checkpoint_rename");
        sync_directory(&self.directory)?;
        trace.mark("checkpoint_directory_sync");
        fault::point("after_checkpoint_directory_sync");
        if self.boundary.is_some() {
            let boundary = preallocated::Boundary::empty(self.sequence);
            boundary.write(&mut self.wal, &self.identity)?;
            self.boundary = Some(boundary);
        } else {
            self.wal.set_len(FILE_HEADER)?;
        }
        trace.mark("wal_truncate");
        fault::point("after_wal_truncate");
        if self.boundary.is_some() {
            self.wal.sync_data()?;
        } else {
            self.wal.sync_all()?;
        }
        trace.mark("wal_truncate_sync");
        self.wal.seek(SeekFrom::End(0))?;
        Ok(())
    }
}
