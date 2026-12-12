use super::*;

pub(super) const MAGIC: &[u8; 8] = b"SQWAL002";
pub(super) const HEADER: u64 = 96;
const CHUNK: u64 = 1024 * 1024;

#[derive(Clone, Copy)]
pub(super) struct Boundary {
    pub base: u64,
    pub sequence: u64,
    pub end: u64,
}

impl Boundary {
    pub fn empty(sequence: u64) -> Self {
        Self {
            base: sequence,
            sequence,
            end: HEADER,
        }
    }

    pub fn write(self, file: &mut File, identity: &[u8; 32]) -> Result<()> {
        let mut fields = Vec::with_capacity(56);
        fields.extend_from_slice(&self.base.to_be_bytes());
        fields.extend_from_slice(&self.sequence.to_be_bytes());
        fields.extend_from_slice(&self.end.to_be_bytes());
        let mut digest = Sha256::new();
        digest.update(MAGIC);
        digest.update(identity);
        digest.update(&fields);
        fields.extend_from_slice(&digest.finalize());
        file.seek(SeekFrom::Start(FILE_HEADER))?;
        if fault::selected("wal_boundary_failure") {
            file.write_all(&fields[..32])?;
            return Err(std::io::Error::from_raw_os_error(libc::EIO).into());
        }
        file.write_all(&fields)?;
        Ok(())
    }

    pub fn read(file: &mut File, identity: &[u8; 32]) -> Result<Self> {
        check_header(file, MAGIC, identity)?;
        let mut fields = [0; 56];
        file.read_exact(&mut fields)
            .context("truncated WAL boundary")?;
        let mut digest = Sha256::new();
        digest.update(MAGIC);
        digest.update(identity);
        digest.update(&fields[..24]);
        ensure!(
            digest.finalize().as_slice() == &fields[24..],
            "WAL boundary checksum mismatch"
        );
        let result = Self {
            base: u64::from_be_bytes(fields[..8].try_into()?),
            sequence: u64::from_be_bytes(fields[8..16].try_into()?),
            end: u64::from_be_bytes(fields[16..24].try_into()?),
        };
        ensure!(
            result.base <= result.sequence
                && result.end >= HEADER
                && result.end <= file.metadata()?.len(),
            "invalid WAL boundary bounds"
        );
        ensure!(
            (result.base == result.sequence) == (result.end == HEADER),
            "invalid empty WAL boundary"
        );
        Ok(result)
    }
}

pub(super) fn grow(file: &mut File, required: u64) -> Result<()> {
    let capacity = file.metadata()?.len();
    if capacity >= required {
        return Ok(());
    }
    let target = required
        .checked_add(CHUNK - 1)
        .context("WAL capacity overflow")?
        / CHUNK
        * CHUNK;
    fault::point("before_wal_capacity_write");
    if fault::selected("wal_allocation_failure") {
        return Err(std::io::Error::from_raw_os_error(libc::ENOSPC).into());
    }
    file.seek(SeekFrom::End(0))?;
    let zeros = [0; 65536];
    let mut remaining = target - capacity;
    while remaining > 0 {
        let count = remaining.min(zeros.len() as u64) as usize;
        file.write_all(&zeros[..count])?;
        fault::point("during_wal_capacity_write");
        remaining -= count as u64;
    }
    fault::point("after_wal_capacity_write");
    file.sync_all()?;
    fault::point("after_wal_capacity_sync");
    Ok(())
}

pub(super) fn initialize(file: &mut File, identity: &[u8; 32]) -> Result<()> {
    file.write_all(&header(MAGIC, identity))?;
    Boundary::empty(0).write(file, identity)?;
    grow(file, CHUNK)?;
    Ok(())
}
