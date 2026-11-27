use anyhow::{Context, Result, ensure};
use bzip2::read::BzDecoder;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read;
use std::path::Path;

// Compare fixtures with the pinned archive itself, not a potentially regenerated manifest.
pub fn verify(archive: &Path, checksum: &str, source: &Path, prefix: &str) -> Result<()> {
    ensure!(
        crate::digest(archive)? == checksum,
        "source archive checksum mismatch"
    );
    let mut tar = tar::Archive::new(BzDecoder::new(File::open(archive)?));
    let subtree = Path::new("src/test/regress");
    let mut expected = BTreeSet::new();
    for entry in tar.entries()? {
        ensure!(
            !crate::process::INTERRUPTED.load(std::sync::atomic::Ordering::Relaxed),
            "interrupted during source verification"
        );
        let mut entry = entry?;
        if entry.header().entry_type().as_byte() == b'g' {
            continue;
        }
        let path = entry.path()?.into_owned();
        let relative = path
            .strip_prefix(prefix)
            .with_context(|| format!("unexpected archive root: {}", path.display()))?;
        if !relative.starts_with(subtree) || entry.header().entry_type().is_dir() {
            continue;
        }
        ensure!(
            entry.header().entry_type().is_file(),
            "unexpected fixture entry type"
        );
        ensure!(
            !relative
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir)),
            "invalid archive path"
        );
        let mut hash = Sha256::new();
        let mut buffer = [0; 65536];
        loop {
            let size = entry.read(&mut buffer)?;
            if size == 0 {
                break;
            }
            hash.update(&buffer[..size]);
        }
        ensure!(
            crate::digest(&source.join(relative))? == format!("{:x}", hash.finalize()),
            "fixture differs from pinned archive: {}",
            relative.display()
        );
        expected.insert(relative.to_string_lossy().into_owned());
    }
    ensure!(
        !expected.is_empty(),
        "archive contains no regression fixtures"
    );
    let mut actual = BTreeSet::new();
    crate::collect_files(&source.join(subtree), source, &mut actual)?;
    ensure!(
        actual == expected,
        "fixture tree differs from pinned archive inventory"
    );
    Ok(())
}
