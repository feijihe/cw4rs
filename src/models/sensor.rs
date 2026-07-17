use serde::{Deserialize, Serialize};
use indexmap::IndexMap;

// ============================================================
// 新格式: 寄存器列表配置
// ============================================================

/// 寄存器配置项（每条对应一个 Modbus 寄存器地址）
/// plugin / sensor 由外层 key 决定，不在此结构体中
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterItem {
    pub address: u16,
    #[serde(default = "default_function_code")]
    pub function_code: u8,
    #[serde(default = "default_key")]
    pub key: String,
    #[serde(default)]
    pub formula: Option<String>,
    #[serde(default)]
    pub write_formula: Option<String>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub range: Option<(u16, u16)>,
    #[serde(default = "default_offset")]
    pub offset: u16,
    #[serde(default)]
    pub decimal_places: Option<u8>,
    #[serde(default)]
    pub batch_address: Option<u16>,
    #[serde(default)]
    pub computed: bool,
}

fn default_function_code() -> u8 { 3 }
fn default_key() -> String { "value".to_string() }
fn default_offset() -> u16 { 40 }

/// 插件元信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginMeta {
    pub hmi_base: u16,
    #[serde(default)]
    pub write_method: Option<String>,
}

// ============================================================
// 旧格式兼容类型（保留用于 backward compat）
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SensorState {
    NoWork = 0,
    Work = 1,
    Warning = 2,
    Error = 3,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SensorAttrTemplate {
    #[serde(default)]
    pub formula: Option<String>,
    #[serde(default)]
    pub write_formula: Option<String>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub decimal_places: Option<u8>,
    #[serde(default)]
    pub read_method: Option<String>,
    #[serde(default)]
    pub write_method: Option<String>,
    #[serde(default)]
    pub batch_address: Option<u16>,
    #[serde(default)]
    pub computed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SensorTypeConfig {
    pub hmi_base: u16,
    #[serde(default)]
    pub plugin_name: Option<String>,
    #[serde(default)]
    pub attrs: IndexMap<String, SensorAttrTemplate>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DeviceAttrValue {
    Address(u16),
    Full(DeviceAttrOverride),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceAttrOverride {
    pub address: u16,
    #[serde(default)]
    pub formula: Option<String>,
    #[serde(default)]
    pub write_formula: Option<String>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub decimal_places: Option<u8>,
    #[serde(default)]
    pub read_method: Option<String>,
    #[serde(default)]
    pub write_method: Option<String>,
    #[serde(default)]
    pub batch_address: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceConfig {
    pub name: String,
    #[serde(rename = "type")]
    pub device_type: String,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub attrs: IndexMap<String, DeviceAttrValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupConfig {
    pub name: String,
    pub devices: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComputedDeviceConfig {
    #[serde(default)]
    pub address: Option<u16>,
    pub name: String,
    pub expression: String,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(rename = "type", default)]
    pub config_type: Option<String>,
    #[serde(default)]
    pub decimal_places: Option<u8>,
    #[serde(default)]
    pub value: Option<serde_json::Value>,
}

// ============================================================
// 配置文件根
// ============================================================

/// 传感器配置文件根（支持新旧两种格式）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SensorsConfig {
    /// 新格式: 插件元信息
    #[serde(default)]
    pub plugins: std::collections::HashMap<String, PluginMeta>,
    /// 新格式: 寄存器列表 (plugin_name -> sensor_name -> [RegisterItem])
    #[serde(default)]
    pub registers: std::collections::HashMap<String, std::collections::HashMap<String, Vec<RegisterItem>>>,
    /// 新格式/旧格式: 计算设备
    #[serde(default)]
    pub computed_devices: Vec<ComputedDeviceConfig>,
    /// 旧格式: 类型定义
    #[serde(default)]
    pub types: IndexMap<String, SensorTypeConfig>,
    /// 旧格式: 设备列表
    #[serde(default)]
    pub devices: Vec<DeviceConfig>,
}
