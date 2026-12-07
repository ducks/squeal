use super::types::{Result, SqlError};
use std::time::{SystemTime, UNIX_EPOCH};

const PG_EPOCH_MICROS: i128 = 946_684_800_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageTime(i64);

impl MessageTime {
    pub fn now() -> Result<Self> {
        Self::from_system_time(SystemTime::now())
    }

    pub fn from_system_time(time: SystemTime) -> Result<Self> {
        let unix_nanos = match time.duration_since(UNIX_EPOCH) {
            Ok(duration) => duration.as_nanos() as i128,
            Err(error) => -(error.duration().as_nanos() as i128),
        };
        // Floor before subtracting the epoch, including sub-microsecond times
        // before 1970. Truncating signed division would move those into the future.
        let micros = unix_nanos.div_euclid(1_000) - PG_EPOCH_MICROS;
        let micros = i64::try_from(micros)
            .map_err(|_| SqlError::new("22008", "system clock is out of timestamp range"))?;
        if !(super::timestamp::MIN_TIMESTAMP..super::timestamp::END_TIMESTAMP).contains(&micros) {
            return Err(SqlError::new(
                "22008",
                "system clock is out of timestamp range",
            ));
        }
        Ok(Self(micros))
    }

    pub fn micros(self) -> i64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn system_time_uses_checked_postgres_microseconds_and_floors_before_unix() {
        assert_eq!(
            MessageTime::from_system_time(UNIX_EPOCH).unwrap().micros(),
            -946_684_800_000_000
        );
        assert_eq!(
            MessageTime::from_system_time(UNIX_EPOCH + Duration::from_secs(946_684_800))
                .unwrap()
                .micros(),
            0
        );
        assert_eq!(
            MessageTime::from_system_time(UNIX_EPOCH - Duration::from_nanos(1))
                .unwrap()
                .micros(),
            -946_684_800_000_001
        );
        assert_eq!(
            MessageTime::from_system_time(UNIX_EPOCH + Duration::from_nanos(999))
                .unwrap()
                .micros(),
            -946_684_800_000_000
        );
        assert_eq!(
            MessageTime::from_system_time(UNIX_EPOCH - Duration::from_nanos(1_001))
                .unwrap()
                .micros(),
            -946_684_800_000_002
        );
        if let Some(time) = UNIX_EPOCH.checked_add(Duration::from_secs(10_000_000_000_000)) {
            assert_eq!(
                MessageTime::from_system_time(time).unwrap_err().code,
                "22008"
            );
        }
    }
}
