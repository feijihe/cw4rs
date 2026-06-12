use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use parking_lot::RwLock;
use chrono::Local;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

/// 报警记录
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlarmRecord {
    pub id: String,
    pub name: String,
    pub message: String,
    pub level: AlarmLevel,
    pub timestamp: String,
    pub acknowledged: bool,
    pub cleared: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlarmLevel {
    Info = 0,
    Warning = 1,
    Error = 2,
    Critical = 3,
}

/// 报警日志管理器
pub struct AlarmLog {
    realtime_alarms: RwLock<Vec<AlarmRecord>>,
    history_alarms: RwLock<VecDeque<AlarmRecord>>,
    log_dir: PathBuf,
    max_history: usize,
}

impl AlarmLog {
    pub fn new<P: AsRef<Path>>(log_dir: P) -> Self {
        let log_dir = log_dir.as_ref().to_path_buf();
        // 确保目录存在
        let _ = fs::create_dir_all(&log_dir);

        Self {
            realtime_alarms: RwLock::new(Vec::new()),
            history_alarms: RwLock::new(VecDeque::new()),
            log_dir,
            max_history: 10000,
        }
    }

    /// 添加实时报警
    pub fn add_alarm(&self, name: &str, message: &str, level: AlarmLevel) {
        let alarm = AlarmRecord {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.to_string(),
            message: message.to_string(),
            level,
            timestamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            acknowledged: false,
            cleared: false,
        };

        // 检查是否已存在同名报警
        let mut realtime = self.realtime_alarms.write();
        if let Some(existing) = realtime.iter_mut().find(|a| a.name == name && !a.cleared) {
            existing.message = message.to_string();
            existing.timestamp = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
            return;
        }

        info!("报警: [{}] {} - {}", name, match level {
            AlarmLevel::Info => "INFO",
            AlarmLevel::Warning => "WARN",
            AlarmLevel::Error => "ERROR",
            AlarmLevel::Critical => "CRIT",
        }, message);

        realtime.push(alarm.clone());

        // 同时加入历史
        let mut history = self.history_alarms.write();
        history.push_back(alarm);
        if history.len() > self.max_history {
            history.pop_front();
        }
    }

    /// 清除报警
    pub fn clear_alarm(&self, name: &str) {
        let mut realtime = self.realtime_alarms.write();
        if let Some(alarm) = realtime.iter_mut().find(|a| a.name == name) {
            alarm.cleared = true;
        }
        realtime.retain(|a| !a.cleared);
    }

    /// 清除所有实时报警
    pub fn clear_all_alarms(&self) {
        let mut realtime = self.realtime_alarms.write();
        for alarm in realtime.iter_mut() {
            alarm.cleared = true;
        }
        realtime.clear();
    }

    /// 获取实时报警列表
    pub fn get_realtime_alarms(&self) -> Vec<AlarmRecord> {
        self.realtime_alarms.read().clone()
    }

    /// 获取历史报警列表
    pub fn get_history_alarms(&self) -> Vec<AlarmRecord> {
        self.history_alarms.read().iter().cloned().collect()
    }

    /// 触发传感器阈值报警
    pub fn check_sensor_threshold(
        &self,
        name: &str,
        value: f64,
        high_threshold: Option<f64>,
        low_threshold: Option<f64>,
    ) {
        if let Some(high) = high_threshold {
            if value > high {
                self.add_alarm(
                    name,
                    &format!("{} 值过高: {:.2} > {:.2}", name, value, high),
                    AlarmLevel::Warning,
                );
            }
        }

        if let Some(low) = low_threshold {
            if value < low {
                self.add_alarm(
                    name,
                    &format!("{} 值过低: {:.2} < {:.2}", name, value, low),
                    AlarmLevel::Warning,
                );
            }
        }
    }
}
