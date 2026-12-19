use std::{
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::time::Instant;

/// Shared speed limit. Zero means unlimited. It can change during a download.
#[derive(Debug)]
pub struct Limiter {
    rate: AtomicU64,
    next: Mutex<Instant>,
}

impl Limiter {
    pub fn new(bytes_per_second: u64) -> Self {
        Self { rate: AtomicU64::new(bytes_per_second), next: Mutex::new(Instant::now()) }
    }
    pub fn set(&self, bytes_per_second: u64) {
        self.rate.store(bytes_per_second, Ordering::Relaxed);
        *self.next.lock().unwrap() = Instant::now();
    }
    pub fn get(&self) -> u64 {
        self.rate.load(Ordering::Relaxed)
    }
    /// Waits for this caller's turn to use `bytes`.
    pub async fn take(&self, bytes: usize) {
        let rate = self.get();
        if rate == 0 {
            return;
        }
        let turn = {
            let mut next = self.next.lock().unwrap();
            let turn = (*next).max(Instant::now());
            *next = turn + Duration::from_secs_f64(bytes as f64 / rate as f64);
            turn
        };
        tokio::time::sleep_until(turn).await;
    }
}
