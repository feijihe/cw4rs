use std::sync::Arc;
use parking_lot::RwLock;
use once_cell::sync::Lazy;
use tokio::sync::Mutex as TokioMutex;

use crate::config::file_store::FileStore;
use crate::models::plugin_manager::PluginManager;
use crate::models::alarm::AlarmLog;
use crate::models::pump_manager::PumpManager;
use crate::models::light::LightManager;
use crate::models::clock::TimeZoneClock;
use crate::models::modbus_client::ModbusClient;
use crate::models::modbus_server::ModbusServer;
use crate::models::modbus_config_store::ModbusConfigStore;

/// 系统运行状态
pub static SYSTEM_STATE: Lazy<RwLock<bool>> = Lazy::new(|| RwLock::new(false));

/// 控制模式 (0=手动,1-4=自动)
pub static CONTROL_MODE: Lazy<RwLock<u16>> = Lazy::new(|| RwLock::new(0));

/// Modbus连接状态
pub static MODBUS_CONNECTED: Lazy<RwLock<bool>> = Lazy::new(|| RwLock::new(false));

/// 全局配置
pub static GLOBAL_CONFIG: Lazy<RwLock<serde_json::Value>> = Lazy::new(|| {
    RwLock::new(serde_json::Value::Object(serde_json::Map::new()))
});

/// 各配置存储
pub static RUN_CONFIG: Lazy<RwLock<Option<FileStore>>> = Lazy::new(|| RwLock::new(None));
pub static PARAMS_CONFIG: Lazy<RwLock<Option<FileStore>>> = Lazy::new(|| RwLock::new(None));
pub static SENSOR_CONFIG: Lazy<RwLock<Option<FileStore>>> = Lazy::new(|| RwLock::new(None));
pub static SYSTEM_CONFIG: Lazy<RwLock<Option<FileStore>>> = Lazy::new(|| RwLock::new(None));
pub static ALARM_CONFIG: Lazy<RwLock<Option<FileStore>>> = Lazy::new(|| RwLock::new(None));

/// 插件管理器 (Arc包装)
pub static PLUGIN_MANAGER: Lazy<RwLock<Option<Arc<PluginManager>>>> = Lazy::new(|| RwLock::new(None));

/// 报警日志 (Arc包装)
pub static ALARM_LOG: Lazy<RwLock<Option<Arc<AlarmLog>>>> = Lazy::new(|| RwLock::new(None));

/// 泵管理器 (Arc包装)
pub static PUMP_MANAGER: Lazy<RwLock<Option<Arc<PumpManager>>>> = Lazy::new(|| RwLock::new(None));

/// 灯管理器 (Arc包装)
pub static LIGHT_MANAGER: Lazy<RwLock<Option<Arc<LightManager>>>> = Lazy::new(|| RwLock::new(None));

/// 时钟 (Arc包装)
pub static CLOCK: Lazy<RwLock<Option<Arc<TimeZoneClock>>>> = Lazy::new(|| RwLock::new(None));

/// PID控制器映射
pub static PID_OBJECTS: Lazy<RwLock<std::collections::HashMap<String, crate::models::pid::PidController>>> =
    Lazy::new(|| RwLock::new(std::collections::HashMap::new()));

/// Modbus客户端 (tokio::sync::Mutex 支持异步锁)
pub static MODBUS_CLIENT: Lazy<TokioMutex<Option<ModbusClient>>> = Lazy::new(|| TokioMutex::new(None));

/// Modbus服务器
pub static MODBUS_SERVER: Lazy<RwLock<Option<Arc<ModbusServer>>>> = Lazy::new(|| RwLock::new(None));

/// Modbus 配置存储
pub static MB_CONFIG_STORE: Lazy<RwLock<Option<ModbusConfigStore>>> = Lazy::new(|| RwLock::new(None));
