//! Non-panicking lock helpers.
//!
//! A poisoned lock (a thread panicked while holding it) must not take the whole app down: these
//! helpers recover the guard with `into_inner()` instead of `unwrap()`-panicking on every later
//! call. Use them everywhere instead of `lock().unwrap()` / `read().unwrap()` / `write().unwrap()`.

use std::sync::{Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

pub fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn rd<T>(l: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    l.read().unwrap_or_else(|e| e.into_inner())
}

pub fn wr<T>(l: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    l.write().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn recovers_from_poisoned_locks() {
        let m = Arc::new(Mutex::new(1u32));
        let m2 = m.clone();
        let _ = std::thread::spawn(move || {
            let _g = crate::lock::lk(&m2);
            panic!("poison");
        })
        .join();
        assert!(m.is_poisoned());
        assert_eq!(*lk(&m), 1);

        let r = Arc::new(RwLock::new(2u32));
        let r2 = r.clone();
        let _ = std::thread::spawn(move || {
            let _g = crate::lock::wr(&r2);
            panic!("poison");
        })
        .join();
        assert_eq!(*rd(&r), 2);
        *wr(&r) = 3;
        assert_eq!(*rd(&r), 3);
    }
}
