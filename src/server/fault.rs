#[cfg(feature = "fault-injection")]
pub fn point(name: &str) {
    if selected(name) {
        let path = std::env::var_os("SQUEAL_TEST_EVENT").expect("fault test needs event path");
        std::fs::write(path, name).expect("write fault event");
        loop {
            std::thread::park();
        }
    }
}
#[cfg(not(feature = "fault-injection"))]
pub fn point(_: &str) {}

#[cfg(feature = "fault-injection")]
pub fn selected(name: &str) -> bool {
    std::env::var("SQUEAL_TEST_FAULT").is_ok_and(|value| value == name)
        && std::env::var_os("SQUEAL_TEST_ARM").is_none_or(|path| {
            std::path::Path::new(&path)
                .try_exists()
                .expect("read fault arm path")
        })
}
#[cfg(not(feature = "fault-injection"))]
pub fn selected(_: &str) -> bool {
    false
}
