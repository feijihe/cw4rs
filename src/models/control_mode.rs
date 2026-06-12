use std::sync::Arc;
use std::time::Duration;
use parking_lot::RwLock;
use tokio::time;
use tracing::{info, warn};

use super::pid::PidController;

/// 控制模式枚举
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlModeType {
    Manual = 0,
    FlowAndValve = 1,
    DPAndValve = 2,
    FlowAndTemp = 3,
    DPAndTemp = 4,
}

impl ControlModeType {
    pub fn from_u16(v: u16) -> Self {
        match v {
            1 => ControlModeType::FlowAndValve,
            2 => ControlModeType::DPAndValve,
            3 => ControlModeType::FlowAndTemp,
            4 => ControlModeType::DPAndTemp,
            _ => ControlModeType::Manual,
        }
    }
}

/// 控制模式管理器
pub struct ControlModeManager {
    pub current_mode: RwLock<ControlModeType>,
    pid_objects: RwLock<Vec<PidController>>,
    auto_switch_enabled: RwLock<bool>,
    auto_switch_delay: RwLock<Duration>,
    auto_switch_target: RwLock<ControlModeType>,
}

impl ControlModeManager {
    pub fn new() -> Self {
        Self {
            current_mode: RwLock::new(ControlModeType::Manual),
            pid_objects: RwLock::new(Vec::new()),
            auto_switch_enabled: RwLock::new(false),
            auto_switch_delay: RwLock::new(Duration::from_secs(300)),
            auto_switch_target: RwLock::new(ControlModeType::FlowAndValve),
        }
    }

    /// 设置PID对象
    pub fn set_pids(&self, pids: Vec<PidController>) {
        *self.pid_objects.write() = pids;
    }

    /// 切换控制模式
    pub fn switch_mode(&self, mode: ControlModeType) {
        let old_mode = *self.current_mode.read();
        *self.current_mode.write() = mode;

        // 切换到手动模式时复位PID
        if mode == ControlModeType::Manual {
            let mut pids = self.pid_objects.write();
            for pid in pids.iter_mut() {
                pid.reset();
            }
        }

        info!("控制模式切换: {:?} -> {:?}", old_mode, mode);
    }

    /// 设置自动切换参数
    pub fn set_auto_switch(&self, enabled: bool, delay_secs: u64, target_mode: u16) {
        *self.auto_switch_enabled.write() = enabled;
        *self.auto_switch_delay.write() = Duration::from_secs(delay_secs);
        *self.auto_switch_target.write() = ControlModeType::from_u16(target_mode);
    }

    /// 开始自动模式切换计时
    pub async fn start_auto_switch_timer(&self) {
        let enabled = *self.auto_switch_enabled.read();
        if !enabled {
            return;
        }

        let delay = *self.auto_switch_delay.read();
        let target = *self.auto_switch_target.read();

        let current = *self.current_mode.read();
        if current != ControlModeType::Manual {
            return;
        }

        info!("自动切换计时启动: {}秒后切换到 {:?}", delay.as_secs(), target);

        let target_clone = target;
        tokio::spawn(async move {
            time::sleep(delay).await;
            // 注意：这里需要访问self，实际实现需要Arc
            info!("自动切换到期，切换到 {:?}", target_clone);
        });
    }

    /// 执行PID计算循环
    pub async fn run_control_cycle(
        &self,
        _flow_value: f64,
        _pressure_value: f64,
        _temp_value: f64,
    ) -> Option<(f64, f64)> {
        let mode = *self.current_mode.read();

        if mode == ControlModeType::Manual {
            return None;
        }

        let mut pids = self.pid_objects.write();
        let (pump_duty, valve_duty): (Option<f64>, Option<f64>) = match mode {
            ControlModeType::FlowAndValve => {
                if let Some(flow_pid) = pids.iter_mut().find(|p| p.name == "flow_pid") {
                    let duty = flow_pid.calculate(_flow_value);
                    (Some(duty), None)
                } else {
                    (None, None)
                }
            }
            ControlModeType::DPAndValve => {
                if let Some(pressure_pid) = pids.iter_mut().find(|p| p.name == "pressure_pid") {
                    let duty = pressure_pid.calculate(_pressure_value);
                    (Some(duty), None)
                } else {
                    (None, None)
                }
            }
            ControlModeType::FlowAndTemp => {
                let pump = pids.iter_mut()
                    .find(|p| p.name == "flow_pid")
                    .map(|p| p.calculate(_flow_value));
                let valve = pids.iter_mut()
                    .find(|p| p.name == "temp_pid")
                    .map(|p| p.calculate(_temp_value));
                (pump, valve)
            }
            ControlModeType::DPAndTemp => {
                let pump = pids.iter_mut()
                    .find(|p| p.name == "pressure_pid")
                    .map(|p| p.calculate(_pressure_value));
                let valve = pids.iter_mut()
                    .find(|p| p.name == "temp_pid")
                    .map(|p| p.calculate(_temp_value));
                (pump, valve)
            }
            ControlModeType::Manual => (None, None),
        };

        Some((pump_duty.unwrap_or(0.0), valve_duty.unwrap_or(0.0)))
    }
}

impl Default for ControlModeManager {
    fn default() -> Self {
        Self::new()
    }
}
