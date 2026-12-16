use std::time::Duration;
use tokio::time::Instant;

#[derive(Default)]
pub(super) struct Timer {
    deadline: Option<Instant>,
}

impl Timer {
    pub fn arm(&mut self, millis: u32) {
        self.deadline =
            (millis != 0).then(|| Instant::now() + Duration::from_millis(u64::from(millis)));
    }

    pub fn clear(&mut self) {
        self.deadline = None;
    }

    pub fn read_deadline(&self, transport: Duration) -> (Instant, bool) {
        let transport = Instant::now() + transport;
        match self.deadline {
            Some(idle) if idle <= transport => (idle, true),
            _ => (transport, false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn idle_deadline_is_absolute_until_complete_frame_or_ready_boundary() {
        let transport = Duration::from_secs(30);
        let mut timer = Timer::default();
        assert!(!timer.read_deadline(transport).1);
        timer.arm(100);
        let first = timer.read_deadline(transport);
        tokio::time::advance(Duration::from_millis(80)).await;
        assert_eq!(timer.read_deadline(transport), first);
        timer.clear();
        assert!(!timer.read_deadline(transport).1);
        timer.arm(100);
        assert!(timer.read_deadline(transport).0 > first.0);
        timer.arm(0);
        assert!(!timer.read_deadline(transport).1);
        timer.arm(40_000);
        assert!(!timer.read_deadline(transport).1);
    }
}
