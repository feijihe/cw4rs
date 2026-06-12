use std::sync::Arc;
use parking_lot::RwLock;
use tracing::info;

use crate::models::modbus_server::address;

/// 指示灯状态
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightState {
    Off = 0,
    On = 1,
    Flash = 2, // 闪烁
}

/// 单个指示灯
pub struct Light {
    pub name: String,
    pub address: u16,
    pub state: RwLock<LightState>,
}

impl Light {
    pub fn new(name: &str, address: u16) -> Self {
        Self {
            name: name.to_string(),
            address,
            state: RwLock::new(LightState::Off),
        }
    }

    /// 打开
    pub fn open(&self) {
        *self.state.write() = LightState::On;
    }

    /// 关闭
    pub fn close(&self) {
        *self.state.write() = LightState::Off;
    }

    /// 闪烁
    pub fn flash(&self) {
        *self.state.write() = LightState::Flash;
    }
}

/// 蜂鸣器
pub struct Buzzer {
    pub address: u16,
    pub state: RwLock<bool>,
    pub muted: RwLock<bool>,
}

impl Buzzer {
    pub fn new(address: u16) -> Self {
        Self {
            address,
            state: RwLock::new(false),
            muted: RwLock::new(false),
        }
    }

    pub fn on(&self) {
        if !*self.muted.read() {
            *self.state.write() = true;
        }
    }

    pub fn off(&self) {
        *self.state.write() = false;
    }

    pub fn set_muted(&self, muted: bool) {
        *self.muted.write() = muted;
        if muted {
            *self.state.write() = false;
        }
    }
}

/// 灯管理器
pub struct LightManager {
    pub red: Light,
    pub yellow: Light,
    pub green: Light,
    pub buzzer: Buzzer,
}

impl LightManager {
    pub fn new() -> Self {
        Self {
            red: Light::new("red", address::LIGHT_R),
            yellow: Light::new("yellow", address::LIGHT_Y),
            green: Light::new("green", address::LIGHT_G),
            buzzer: Buzzer::new(address::BUZZER),
        }
    }

    /// 系统运行中（绿灯常亮）
    pub fn indicate_running(&self) {
        self.red.close();
        self.green.open();
        self.yellow.close();
        self.buzzer.off();
    }

    /// 系统停止（红灯常亮）
    pub fn indicate_stopped(&self) {
        self.red.open();
        self.green.close();
        self.yellow.close();
    }

    /// 报警状态（黄灯闪烁 + 蜂鸣器）
    pub fn indicate_alarm(&self) {
        self.yellow.flash();
        self.buzzer.on();
    }

    /// PID正常范围内（绿灯常亮）
    pub fn indicate_pid_ok(&self) {
        self.green.open();
    }

    /// PID超差（绿灯闪烁）
    pub fn indicate_pid_deviation(&self) {
        self.green.flash();
    }

    /// 清除所有灯
    pub fn clear_all(&self) {
        self.red.close();
        self.yellow.close();
        self.green.close();
        self.buzzer.off();
    }
}

impl Default for LightManager {
    fn default() -> Self {
        Self::new()
    }
}
