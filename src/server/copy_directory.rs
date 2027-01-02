use crate::sql::{SqlError, copy_input::MAX_BYTES};
use anyhow::{Context, ensure};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::sync::Arc;
use std::sync::Mutex;

#[derive(Debug)]
pub struct CopyDirectory {
    prefix: String,
    directory: File,
}

// One component per lookup keeps O_NOFOLLOW effective for the entire path.
// Retain the opened directory, even if its original name is later replaced.
fn child(parent: &File, name: &str, flags: i32) -> io::Result<File> {
    if matches!(name, "" | "." | "..") || name.contains('/') {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let name = CString::new(name)?;
    // SAFETY: parent and the NUL-terminated component live through openat.
    // Neither call site creates files, so no mode argument is needed.
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | flags,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a successful openat transfers ownership of a new descriptor.
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn denied() -> SqlError {
    SqlError::new("42501", "COPY path is not permitted")
}

impl CopyDirectory {
    pub fn open(path: &str, option: &str) -> anyhow::Result<Self> {
        let path = path.trim_end_matches('/');
        ensure!(
            path.starts_with('/'),
            "{option} requires an absolute non-root directory"
        );
        let mut directory = File::open("/")?;
        for component in path[1..].split('/') {
            directory = child(&directory, component, libc::O_DIRECTORY)
                .with_context(|| format!("invalid {option} directory"))?;
        }
        Ok(Self {
            prefix: format!("{path}/"),
            directory,
        })
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, SqlError> {
        let name = path.strip_prefix(&self.prefix).ok_or_else(denied)?;
        // O_NONBLOCK avoids hanging on a FIFO before the descriptor type check.
        let file =
            child(&self.directory, name, libc::O_NONBLOCK | libc::O_NOCTTY).map_err(|error| {
                if error.kind() == io::ErrorKind::NotFound {
                    SqlError::new(
                        "58P01",
                        format!(
                            "could not open file \"{path}\" for reading: No such file or directory"
                        ),
                    )
                } else {
                    denied()
                }
            })?;
        let metadata = file.metadata().map_err(|_| denied())?;
        if !metadata.is_file() {
            return Err(denied());
        }
        let limit = || SqlError::new("54000", "COPY input exceeds 8 MiB limit");
        if metadata.len() > MAX_BYTES as u64 {
            return Err(limit());
        }
        let mut data = Vec::with_capacity(metadata.len() as usize);
        file.take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|_| SqlError::new("58030", "could not read COPY file"))?;
        if data.len() > MAX_BYTES {
            return Err(limit());
        }
        Ok(data)
    }
}

#[derive(Default, Debug)]
pub struct Directories {
    pub source: Option<CopyDirectory>,
    pub scratch: Option<CopyDirectory>,
    files: Mutex<BTreeMap<String, File>>,
}

fn io_error() -> SqlError {
    SqlError::new("58030", "COPY scratch file I/O failed")
}

impl Directories {
    fn scratch_file(&self, path: &str, object: bool) -> Result<(&File, CString), SqlError> {
        let dir = self.scratch.as_ref().ok_or_else(denied)?;
        let name = path.strip_prefix(&dir.prefix).ok_or_else(denied)?;
        if object
            && let Some((dir_name, _)) = name.split_once('/')
            && !dir_name.starts_with('.')
            && child(&dir.directory, dir_name, libc::O_DIRECTORY)
                .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
        {
            return Err(SqlError::new(
                "58P01",
                format!("could not create server file \"{path}\": No such file or directory"),
            ));
        }
        if !(name.ends_with(".csv") || name.ends_with(".data") || object && name.ends_with(".txt"))
            || name.starts_with('.')
            || name.contains('/')
        {
            return Err(denied());
        }
        Ok((&dir.directory, CString::new(name).map_err(|_| denied())?))
    }

    pub(crate) fn export_object(&self, path: &str, bytes: &[u8]) -> Result<(), SqlError> {
        self.write(path, bytes, true)
    }
    fn write(&self, path: &str, bytes: &[u8], object: bool) -> Result<(), SqlError> {
        let (dir, name) = self.scratch_file(path, object)?;
        if bytes.len() > MAX_BYTES {
            return Err(SqlError::new("54000", "COPY output exceeds 8 MiB limit"));
        }
        let mut files = self.files.lock().map_err(|_| io_error())?;
        if !files.contains_key(path) {
            if files.len() >= 32 {
                return Err(SqlError::new("54000", "COPY scratch file limit exceeded"));
            }
            // SAFETY: the directory is pinned and name is a single NUL-terminated component.
            let fd = unsafe {
                libc::openat(
                    dir.as_raw_fd(),
                    name.as_ptr(),
                    libc::O_RDWR
                        | libc::O_CREAT
                        | libc::O_EXCL
                        | libc::O_CLOEXEC
                        | libc::O_NOFOLLOW,
                    0o600 as libc::mode_t,
                )
            };
            if fd < 0 {
                return Err(
                    if io::Error::last_os_error().kind() == io::ErrorKind::AlreadyExists {
                        denied()
                    } else {
                        io_error()
                    },
                );
            }
            // SAFETY: openat returned a new descriptor owned by this process.
            files.insert(path.to_owned(), unsafe { File::from_raw_fd(fd) });
        }
        let file = &files[path];
        Self::verify(dir, &name, file)?;
        file.write_all_at(bytes, 0)
            .and_then(|_| file.set_len(bytes.len() as u64))
            .map_err(|_| io_error())
    }

    fn verify(dir: &File, name: &CString, file: &File) -> Result<(), SqlError> {
        let current = child(
            dir,
            name.to_str().map_err(|_| denied())?,
            libc::O_NONBLOCK | libc::O_NOCTTY,
        )
        .map_err(|_| denied())?
        .metadata()
        .map_err(|_| denied())?;
        let pinned = file.metadata().map_err(|_| io_error())?;
        if pinned.nlink() != 1 || current.dev() != pinned.dev() || current.ino() != pinned.ino() {
            return Err(denied());
        }
        Ok(())
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, SqlError> {
        if let Some(source) = &self.source {
            if path.starts_with(&source.prefix) {
                return source.read(path);
            }
        }
        let (dir, name) = self.scratch_file(path, false)?;
        let files = self.files.lock().map_err(|_| io_error())?;
        let file = files.get(path).ok_or_else(denied)?;
        Self::verify(dir, &name, file)?;
        let len = file.metadata().map_err(|_| io_error())?.len();
        if len > MAX_BYTES as u64 {
            return Err(SqlError::new("54000", "COPY input exceeds 8 MiB limit"));
        }
        let mut bytes = vec![0; len as usize];
        file.read_exact_at(&mut bytes, 0).map_err(|_| io_error())?;
        Ok(bytes)
    }

    pub(crate) fn import_object(&self, path: &str) -> Result<Vec<u8>, SqlError> {
        self.source.as_ref().ok_or_else(denied)?.read(path)
    }
    pub async fn load(self: Arc<Self>, path: String) -> Result<Vec<u8>, SqlError> {
        tokio::task::spawn_blocking(move || self.read(&path))
            .await
            .map_err(|_| io_error())?
    }

    pub async fn save(self: Arc<Self>, path: String, bytes: Vec<u8>) -> Result<(), SqlError> {
        tokio::task::spawn_blocking(move || self.write(&path, &bytes, false))
            .await
            .map_err(|_| io_error())?
    }
}
