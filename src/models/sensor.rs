use serde::{Deserialize, Serialize};
use indexmap::IndexMap;

/// 传感器状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SensorState {
    NoWork = 0,
    Work = 1,
    Warning = 2,
    Error = 3,
}

// ============================================================
// 传感器类型模板 (types.xxx)
// ============================================================

/// 类型级属性模板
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

/// 传感器类型定义 (types 的 value)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SensorTypeConfig {
    pub hmi_base: u16,
    /// 可选：用于 computed_devices 表达式中的名称（兼容旧结构）
    #[serde(default)]
    pub plugin_name: Option<String>,
    #[serde(default)]
    pub attrs: IndexMap<String, SensorAttrTemplate>,
}

// ============================================================
// 设备定义 (devices)
// ============================================================

/// 设备属性值：简写(u16) 或 完整覆盖
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DeviceAttrValue {
    Address(u16),
    Full(DeviceAttrOverride),
}

/// 设备属性完整覆盖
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

/// 设备配置（扁平结构中的一条记录）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceConfig {
    pub name: String,
    #[serde(rename = "type")]
    pub device_type: String,
    /// 冗余备份组名称，同组设备互备
    #[serde(default)]
    pub group: Option<String>,
    /// 设备属性：key=属性名，value=Modbus地址或完整覆盖
    #[serde(default)]
    pub attrs: IndexMap<String, DeviceAttrValue>,
}

// ============================================================
// 分组配置 & 计算设备（保持兼容）
// ============================================================

/// 分组配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupConfig {
    pub name: String,
    pub devices: Vec<String>,
}

/// 计算设备配置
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
// 配置文件根 (sensors.yaml)
// ============================================================

/// 传感器配置文件根
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SensorsConfig {
    #[serde(default)]
    pub types: IndexMap<String, SensorTypeConfig>,
    #[serde(default)]
    pub devices: Vec<DeviceConfig>,
    #[serde(default)]
    pub computed_devices: Vec<ComputedDeviceConfig>,
}
