// Profiling is a separate build: normal binaries have no profiling clocks/logs.
#[cfg(not(feature = "commit-profile"))]
pub struct Trace;

#[cfg(not(feature = "commit-profile"))]
impl Trace {
    pub fn new() -> Self {
        Self
    }
    pub fn mark(&mut self, _phase: &'static str) {}
    pub fn sequence(&mut self, _sequence: u64) {}
    pub fn checkpoint(&mut self) {}
    pub fn finish(self) {}
}

#[cfg(feature = "commit-profile")]
pub struct Trace {
    start: std::time::Instant,
    last: std::time::Instant,
    phases: Vec<(&'static str, u64)>,
    sequence: Option<u64>,
    checkpoint: bool,
}

#[cfg(feature = "commit-profile")]
impl Trace {
    pub fn new() -> Self {
        let now = std::time::Instant::now();
        Self {
            start: now,
            last: now,
            phases: Vec::with_capacity(20),
            sequence: None,
            checkpoint: false,
        }
    }
    pub fn mark(&mut self, phase: &'static str) {
        let now = std::time::Instant::now();
        self.phases
            .push((phase, now.duration_since(self.last).as_nanos() as u64));
        self.last = now;
    }
    pub fn sequence(&mut self, sequence: u64) {
        self.sequence = Some(sequence);
    }
    pub fn checkpoint(&mut self) {
        self.checkpoint = true;
    }
    pub fn finish(self) {
        if let Some(sequence) = self.sequence {
            let total_ns = self.start.elapsed().as_nanos() as u64;
            // Only successful durable publications emit a record. JSON/log I/O
            // follows this timestamp and is excluded from the phase total.
            eprintln!(
                "SQUEAL_COMMIT_PROFILE {}",
                serde_json::json!({
                    "sequence": sequence, "checkpoint": self.checkpoint,
                    "total_ns": total_ns, "phases_ns": self.phases,
                })
            );
        }
    }
}
