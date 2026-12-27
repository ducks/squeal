use crate::sql::{SqlError, copy_input::MAX_BYTES};
use anyhow::{Context, ensure};
use std::ffi::CString;
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd};
use std::sync::Arc;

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
    SqlError::new("42501", "COPY source is not permitted")
}

impl CopyDirectory {
    pub fn open(path: &str) -> anyhow::Result<Self> {
        let path = path.trim_end_matches('/');
        ensure!(
            path.starts_with('/'),
            "--copy-from-dir requires an absolute non-root directory"
        );
        let mut directory = File::open("/")?;
        for component in path[1..].split('/') {
            directory = child(&directory, component, libc::O_DIRECTORY)
                .context("invalid --copy-from-dir directory")?;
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

    pub async fn load(directory: Option<Arc<Self>>, path: String) -> Result<Vec<u8>, SqlError> {
        let directory = directory.ok_or_else(denied)?;
        tokio::task::spawn_blocking(move || directory.read(&path))
            .await
            .map_err(|_| SqlError::new("58030", "COPY reader failed"))?
    }
}
