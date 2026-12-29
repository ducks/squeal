// Exercise the native counterparts of the operations in regress.c.
use super::*;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst};

pub(super) fn run() -> Result<Value> {
    macro_rules! check {
        ($expr:expr) => {
            if !$expr {
                return Err(SqlError::new(
                    "XX000",
                    concat!("atomic operation failed: ", stringify!($expr)),
                ));
            }
        };
    }

    #[repr(C)]
    struct Guarded {
        before: [u8; 4],
        lock: AtomicBool,
        after: [u8; 4],
    }
    let guarded = Guarded {
        before: *b"abcd",
        lock: AtomicBool::new(false),
        after: *b"ef12",
    };
    let flag = &guarded.lock;
    check!(!flag.load(SeqCst));
    check!(!flag.swap(true, SeqCst));
    check!(flag.load(SeqCst));
    check!(flag.swap(true, SeqCst));
    flag.store(false, SeqCst);
    for _ in 0..3 {
        check!(flag.compare_exchange(false, true, SeqCst, SeqCst).is_ok());
        check!(flag.compare_exchange(false, true, SeqCst, SeqCst).is_err());
        flag.store(false, SeqCst);
    }
    check!(guarded.before == *b"abcd" && guarded.after == *b"ef12");

    macro_rules! integer {
        ($atom:ty, $ty:ty) => {{
            let value = <$atom>::new(0);
            check!(value.load(SeqCst) == 0);
            value.store(3, SeqCst);
            check!(value.fetch_add(value.load(SeqCst) - 2, SeqCst) == 3);
            check!(value.fetch_sub(1, SeqCst) == 4);
            check!(value.fetch_sub(3, SeqCst) == 3);
            check!(value.fetch_add(10, SeqCst) == 0);
            check!(value.swap(5, SeqCst) == 10);
            check!(value.swap(0, SeqCst) == 5);
            let max = <$ty>::MAX >> 1;
            check!(value.fetch_add(max, SeqCst) == 0);
            check!(value.fetch_add(max, SeqCst) == max);
            check!(value.fetch_add(2, SeqCst) == <$ty>::MAX - 1);
            check!(value.load(SeqCst) == 0);
            for expected in [10, 32767, 32768, (-32768_i32) as $ty, (-32769_i32) as $ty] {
                check!(value.compare_exchange(expected, 1, SeqCst, SeqCst) == Err(0));
            }
            check!(value.compare_exchange(0, 1, SeqCst, SeqCst) == Ok(0));
            check!(value.load(SeqCst) == 1);
            value.store(0, SeqCst);
            check!(value.fetch_or(1, SeqCst) == 0);
            check!(value.fetch_or(2, SeqCst) == 1);
            check!(value.fetch_and(!2, SeqCst) == 3);
            check!(value.fetch_and(!1, SeqCst) == 1);
            check!(value.load(SeqCst) == 0);
        }};
    }
    integer!(AtomicU32, u32);
    integer!(AtomicU64, u64);
    Ok(Value::Bool(true))
}
