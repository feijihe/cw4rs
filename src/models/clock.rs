use std::sync::Arc;
use parking_lot::RwLock;
use chrono::{Datelike, Timelike, Utc};
use tokio::time;
use std::time::Duration;
use tracing::info;

/// 时区时钟管理器
pub struct TimeZoneClock {
    timezone_offset: RwLock<i32>,
    running: RwLock<bool>,
}

impl TimeZoneClock {
    pub fn new() -> Self {
        Self {
            timezone_offset: RwLock::new(8),
            running: RwLock::new(false),
        }
    }

    pub fn set_timezone(&self, offset_hours: i32) {
        *self.timezone_offset.write() = offset_hours;
        info!("时区设置: UTC{}{}", if offset_hours >= 0 { "+" } else { "" }, offset_hours);
    }

    pub fn get_timezone(&self) -> i32 {
        *self.timezone_offset.read()
    }

    pub fn get_local_time(&self) -> chrono::NaiveDateTime {
        let offset = *self.timezone_offset.read();
        let utc = Utc::now().naive_utc();
        let offset_seconds = offset * 3600;
        utc + chrono::Duration::seconds(offset_seconds as i64)
    }

    pub fn get_time_registers(&self) -> [u16; 6] {
        let now = self.get_local_time();
        [
            now.year() as u16,
            now.month() as u16,
            now.day() as u16,
            now.hour() as u16,
            now.minute() as u16,
            now.second() as u16,
        ]
    }

    pub fn start(self: Arc<Self>) {
        *self.running.write() = true;
        let this = self.clone();

        tokio::spawn(async move {
            let mut interval = time::interval(Duration::from_secs(1));
            loop {
                if !*this.running.read() {
                    break;
                }
                interval.tick().await;

                let time_regs = this.get_time_registers();
                crate::event_bus::EMITER.emit("on_time_update", time_regs);
            }
        });
    }

    pub fn stop(&self) {
        *self.running.write() = false;
    }
}

impl Default for TimeZoneClock {
    fn default() -> Self {
        Self::new()
    }
}
