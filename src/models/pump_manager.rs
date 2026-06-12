use std::sync::Arc;
use std::time::Duration;
use parking_lot::RwLock;
use tokio::time;
use tracing::{info, warn};

/// 泵备份模式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupMode {
    Cold = 0,  // 冷备份（单泵运行，定时轮换）
    Hot = 1,   // 热备份（双泵同时运行）
}

/// 泵管理器
pub struct PumpManager {
    backup_mode: RwLock<BackupMode>,
    polling_interval: RwLock<Duration>, // 泵轮换间隔
    active_pump: RwLock<usize>,          // 当前活动泵ID
    pump_run_times: RwLock<Vec<f64>>,    // 各泵累计运行时间(秒)
    pump_count: usize,
}

impl PumpManager {
    pub fn new(pump_count: usize, backup_mode: BackupMode, polling_interval_secs: u64) -> Self {
        Self {
            backup_mode: RwLock::new(backup_mode),
            polling_interval: RwLock::new(Duration::from_secs(polling_interval_secs)),
            active_pump: RwLock::new(0),
            pump_run_times: RwLock::new(vec![0.0; pump_count]),
            pump_count,
        }
    }

    /// 获取当前活动泵索引
    pub fn get_active_pump(&self) -> usize {
        *self.active_pump.read()
    }

    /// 设置备份模式
    pub fn set_backup_mode(&self, mode: BackupMode) {
        *self.backup_mode.write() = mode;
        info!("泵备份模式切换: {:?}", mode);
    }

    /// 设置轮换间隔
    pub fn set_polling_interval(&self, interval_secs: u64) {
        *self.polling_interval.write() = Duration::from_secs(interval_secs);
    }

    /// 切换到下一个可用泵（故障时调用）
    pub fn switch_to_next_pump(&self, reason: &str) -> Option<usize> {
        let mut active = self.active_pump.write();
        let old = *active;
        *active = (*active + 1) % self.pump_count;
        warn!("泵切换: {} -> {} ({})", old, *active, reason);
        Some(*active)
    }

    /// 获取目标占空比（根据备份模式）
    pub fn get_target_duties(&self, base_duty: f64) -> Vec<f64> {
        let mode = *self.backup_mode.read();
        let active = *self.active_pump.read();

        let mut duties = vec![0.0; self.pump_count];
        match mode {
            BackupMode::Cold => {
                duties[active] = base_duty;
            }
            BackupMode::Hot => {
                for d in duties.iter_mut() {
                    *d = base_duty;
                }
            }
        }
        duties
    }

    /// 启动泵轮换定时器
    pub async fn start_rotation_timer(self: Arc<Self>) {
        let interval = *self.polling_interval.read();
        let this = self.clone();

        tokio::spawn(async move {
            loop {
                time::sleep(interval).await;
                let mode = *this.backup_mode.read();
                if mode == BackupMode::Cold {
                    let mut active = this.active_pump.write();
                    let old = *active;
                    *active = (*active + 1) % this.pump_count;
                    info!("泵定时轮换: {} -> {}", old, *active);
                }
            }
        });
    }

    /// 更新泵运行时间
    pub fn update_run_time(&self, pump_idx: usize, delta_seconds: f64) {
        let mut times = self.pump_run_times.write();
        if pump_idx < times.len() {
            times[pump_idx] += delta_seconds;
        }
    }

    /// 获取泵运行时间
    pub fn get_run_times(&self) -> Vec<f64> {
        self.pump_run_times.read().clone()
    }

    /// 重置泵运行时间
    pub fn reset_run_times(&self) {
        let mut times = self.pump_run_times.write();
        for t in times.iter_mut() {
            *t = 0.0;
        }
        info!("泵运行时间已重置");
    }
}
