use std::collections::HashMap;
use indexmap::IndexMap;
use tracing::{info, warn, debug};

use super::sensor::*;
use crate::event_bus::EMITER;

/// 单个设备插件（内部概念，一组同类型传感器）
#[derive(Debug, Clone)]
pub struct Plugin {
    pub name: String,
    pub plugin_type: String,
    pub index: u16,
    pub is_sensor: bool,
    /// 传感器列表（设备配置 + HMI 信息）
    pub sensors: Vec<DeviceSensor>,
    pub group_list: Vec<GroupConfig>,
    pub merged_addresses: Vec<(u16, u16)>,
    pub attrs_meta: IndexMap<String, SensorAttrTemplate>,
}

/// 传感器实例 — 包含设备配置 + 当前数据 + HMI 信息
#[derive(Debug, Clone)]
pub struct DeviceSensor {
    pub name: String,
    /// 合并后的属性配置 (device级优先于type级)
    pub attrs: IndexMap<String, MergedAttrConfig>,
    /// 当前数据
    pub current_data: HashMap<String, serde_json::Value>,
    /// 属性键列表（按 HMI 寄存器顺序）
    pub keys: Vec<String>,
    /// 传感器状态 (0=NoWork, 1=Work, 2=Warning, 3=Error)
    pub state: u8,
    /// 各属性的 decimal_places (用于 HMI 格式化)
    pub decimal_places_map: HashMap<String, u8>,
}

/// 合并后的属性配置 (device级覆盖type级)
#[derive(Debug, Clone)]
pub struct MergedAttrConfig {
    pub address: u16,
    pub formula: Option<String>,
    pub write_formula: Option<String>,
    pub unit: Option<String>,
    pub decimal_places: Option<u8>,
    pub read_method: Option<String>,
    pub write_method: Option<String>,
    pub batch_address: Option<u16>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub is_computed: bool,
    /// 原始值正常范围 (超出范围则认为传感器异常)
    pub range: Option<(u16, u16)>,
    /// range 检查时的允许误差
    pub offset: u16,
}

impl Plugin {
    pub fn from_type_config(
        plugin_name: &str,
        type_name: &str,
        type_config: &SensorTypeConfig,
        devices: &[DeviceConfig],
        group_list: Vec<GroupConfig>,
    ) -> Self {
        let attrs_meta = type_config.attrs.clone();
        let mut sensors: Vec<DeviceSensor> = Vec::new();

        for device in devices {
            let mut merged_attrs: IndexMap<String, MergedAttrConfig> = IndexMap::new();

            // 处理设备的物理属性
            for (attr_key, attr_val) in &device.attrs {
                let (address, overrides) = attr_val_to_parts(attr_val);
                let tpl = attrs_meta.get(attr_key);
                merged_attrs.insert(attr_key.clone(), MergedAttrConfig {
                    address,
                    formula: overrides.formula.clone()
                        .or_else(|| tpl.and_then(|m| m.formula.clone())),
                    write_formula: overrides.write_formula.clone()
                        .or_else(|| tpl.and_then(|m| m.write_formula.clone())),
                    unit: overrides.unit.clone()
                        .or_else(|| tpl.and_then(|m| m.unit.clone())),
                    decimal_places: overrides.decimal_places
                        .or_else(|| tpl.and_then(|m| m.decimal_places)),
                    read_method: overrides.read_method.clone()
                        .or_else(|| tpl.and_then(|m| m.read_method.clone())),
                    write_method: overrides.write_method.clone()
                        .or_else(|| tpl.and_then(|m| m.write_method.clone())),
                    batch_address: overrides.batch_address
                        .or_else(|| tpl.and_then(|m| m.batch_address)),
                    min: overrides.min
                        .or_else(|| tpl.and_then(|m| m.min)),
                    max: overrides.max
                        .or_else(|| tpl.and_then(|m| m.max)),
                    is_computed: false,
                    range: None,
                    offset: 0,
                });
            }

            // 添加只在 type 模板中存在、device 中没有的计算属性
            for (attr_key, tpl) in &attrs_meta {
                if merged_attrs.contains_key(attr_key) {
                    continue;
                }
                if tpl.computed {
                    merged_attrs.insert(attr_key.clone(), MergedAttrConfig {
                        address: 0,
                        formula: tpl.formula.clone(),
                        write_formula: tpl.write_formula.clone(),
                        unit: tpl.unit.clone(),
                        decimal_places: tpl.decimal_places,
                        read_method: tpl.read_method.clone(),
                        write_method: tpl.write_method.clone(),
                        batch_address: tpl.batch_address,
                        min: tpl.min,
                        max: tpl.max,
                        is_computed: true,
                        range: None,
                        offset: 0,
                    });
                }
            }

            // 构建 keys 和 dp_map
            let mut keys: Vec<String> = Vec::new();
            let mut dp_map = HashMap::new();
            for (attr_key, merged) in &merged_attrs {
                keys.push(attr_key.clone());
                dp_map.insert(attr_key.clone(), merged.decimal_places.unwrap_or(0));
            }

            sensors.push(DeviceSensor {
                name: device.name.clone(),
                attrs: merged_attrs,
                current_data: HashMap::new(),
                keys,
                state: 0,
                decimal_places_map: dp_map,
            });
        }

        let merged_addresses = merge_contiguous_addresses(devices);

        Self {
            name: plugin_name.to_string(),
            plugin_type: type_name.to_string(),
            index: type_config.hmi_base,
            is_sensor: false,
            sensors,
            group_list,
            merged_addresses,
            attrs_meta,
        }
    }

    /// 新格式: 从已按 sensor 分组的 RegisterItem 构建 Plugin
    pub fn from_registers(
        plugin_name: &str,
        hmi_base: u16,
        write_method: Option<String>,
        sensors_map: &HashMap<String, Vec<RegisterItem>>,
    ) -> Self {
        let mut sensors: Vec<DeviceSensor> = Vec::new();
        let mut attrs_meta: IndexMap<String, SensorAttrTemplate> = IndexMap::new();
        let mut all_addrs: Vec<u16> = Vec::new();

        for (sensor_name, regs) in sensors_map {
            let mut merged_attrs: IndexMap<String, MergedAttrConfig> = IndexMap::new();
            let mut keys: Vec<String> = Vec::new();
            let mut dp_map = HashMap::new();

            for r in regs {
                let key = r.key.clone();
                let read_method = match r.function_code {
                    1 => "read_coils".to_string(),
                    _ => "read_holding_registers".to_string(),
                };

                merged_attrs.insert(key.clone(), MergedAttrConfig {
                    address: r.address,
                    formula: r.formula.clone(),
                    write_formula: r.write_formula.clone(),
                    unit: r.unit.clone(),
                    decimal_places: r.decimal_places,
                    read_method: Some(read_method),
                    write_method: write_method.clone(),
                    batch_address: r.batch_address,
                    min: r.min,
                    max: r.max,
                    is_computed: r.computed,
                    range: r.range,
                    offset: r.offset,
                });
                keys.push(key.clone());
                dp_map.insert(key.clone(), r.decimal_places.unwrap_or(0));

                if !r.computed {
                    all_addrs.push(r.address);
                }
            }

            sensors.push(DeviceSensor {
                name: sensor_name.clone(),
                attrs: merged_attrs,
                current_data: HashMap::new(),
                keys,
                state: 0,
                decimal_places_map: dp_map,
            });
        }

        all_addrs.sort();
        all_addrs.dedup();
        let merged_addresses = merge_addresses_from_list(&all_addrs);

        Plugin {
            name: plugin_name.to_string(),
            plugin_type: plugin_name.to_lowercase(),
            index: hmi_base,
            is_sensor: false,
            sensors,
            group_list: Vec::new(),
            merged_addresses,
            attrs_meta,
        }
    }

    pub fn update_by_read_result(&mut self, read_data: &HashMap<u16, u16>) {
        for sensor in &mut self.sensors {
            sensor.current_data.clear();
            let mut all_read_ok = true;
            let mut raw_values: HashMap<String, f64> = HashMap::new();

            // 第一遍：处理有物理地址的属性
            for (attr_name, merged) in &sensor.attrs {
                if merged.is_computed {
                    continue;
                }

                if let Some(&raw_val) = read_data.get(&merged.address) {
                    // range 检查: 原始值超出正常范围则标记异常
                    if let Some((lo, hi)) = merged.range {
                        let lo_adj = lo.saturating_sub(merged.offset);
                        let hi_adj = hi.saturating_add(merged.offset);
                        if raw_val < lo_adj || raw_val > hi_adj {
                            all_read_ok = false;
                        }
                    }

                    let val = apply_formula(raw_val, merged.formula.as_deref());
                    raw_values.insert(attr_name.clone(), raw_val as f64);
                    sensor.current_data.insert(attr_name.clone(), serde_json::json!(val));
                } else {
                    sensor.current_data.insert(attr_name.clone(), serde_json::json!(0.0));
                    all_read_ok = false;
                }
            }

            // 第二遍：处理计算属性
            for (attr_name, merged) in sensor.attrs.clone() {
                if !merged.is_computed {
                    continue;
                }
                if let Some(formula) = &merged.formula {
                    let mut expr = formula.clone();
                    for (var, &raw) in &raw_values {
                        expr = expr.replace(&format!("${}", var), &raw.to_string());
                    }
                    match meval::eval_str(&expr) {
                        Ok(val) => {
                            sensor.current_data.insert(attr_name.clone(), serde_json::json!(val));
                        }
                        Err(_) => {
                            sensor.current_data.insert(attr_name.clone(), serde_json::json!(0.0));
                        }
                    }
                } else {
                    sensor.current_data.insert(attr_name.clone(), serde_json::json!(0.0));
                }
            }

            sensor.current_data.insert("name".to_string(), serde_json::json!(sensor.name));
            sensor.state = if all_read_ok { 1 } else { 3 };
        }
    }

    pub fn sync_to_modbus_server(&self) {
        let mut write_values: Vec<u16> = Vec::new();
        for sensor in &self.sensors {
            for key in &sensor.keys {
                if let Some(val) = sensor.current_data.get(key) {
                    let num = val.as_f64().unwrap_or(0.0);
                    let dp = sensor.decimal_places_map.get(key).copied().unwrap_or(0);
                    write_values.push(format_hmi_data(num, dp));
                } else {
                    write_values.push(0);
                }
            }
            write_values.push(sensor.state as u16);
        }
        if !write_values.is_empty() {
            debug!(
                "[{}] Modbus Server HR同步: addr={} values={:?}",
                self.name, self.index, write_values
            );
            EMITER.emit("mb_server_set_values_hr", (self.index, write_values));
        }
    }

    pub fn get_device_data(&self, device_id: Option<&str>) -> Vec<serde_json::Value> {
        self.sensors.iter()
            .filter(|s| device_id.map_or(true, |id| s.name == id))
            .map(|s| {
                let mut map = s.current_data.clone();
                map.insert("state".to_string(), serde_json::Value::from(s.state));
                serde_json::Value::Object(map.into_iter().collect())
            })
            .collect()
    }

    pub fn write_modbus_value(
        &self,
        device_id: &str,
        values: &HashMap<String, serde_json::Value>,
    ) -> Result<Vec<(u16, u16)>, String> {
        let sensor = self.sensors.iter()
            .find(|s| s.name == device_id)
            .ok_or_else(|| format!("设备 {} 不存在", device_id))?;

        let mut writes = Vec::new();

        for (key, val) in values {
            if let Some(merged) = sensor.attrs.get(key) {
                let write_formula = merged.write_formula.as_deref()
                    .or(merged.formula.as_deref());
                let raw_val = if let Some(wf) = write_formula {
                    let v = val.as_f64().unwrap_or(0.0);
                    let expr = wf.replace("$value", &v.to_string());
                    meval::eval_str(&expr).unwrap_or(v) as u16
                } else {
                    let dp = merged.decimal_places.unwrap_or(0);
                    reverse_formula(val.as_f64().unwrap_or(0.0), dp) as u16
                };
                writes.push((merged.address, raw_val));
            }
        }

        // batch_address 批量写入
        for (key, _val) in values {
            if let Some(merged) = sensor.attrs.get(key) {
                if let Some(batch_addr) = merged.batch_address {
                    let raw_val = _val.as_f64().unwrap_or(0.0) as u16;
                    writes.push((batch_addr, raw_val));
                }
            }
        }

        Ok(writes)
    }

    pub fn get_all_sensor_addresses(&self) -> Vec<u16> {
        let mut addrs: Vec<u16> = Vec::new();
        for s in &self.sensors {
            for (_, merged) in &s.attrs {
                if !merged.is_computed {
                    addrs.push(merged.address);
                }
            }
        }
        addrs.sort();
        addrs.dedup();
        addrs
    }

    /// 获取线圈类型传感器的地址列表
    pub fn get_coil_addresses(&self) -> Vec<u16> {
        let mut addrs: Vec<u16> = Vec::new();
        for s in &self.sensors {
            for (_, merged) in &s.attrs {
                if !merged.is_computed && merged.read_method.as_deref() == Some("read_coils") {
                    addrs.push(merged.address);
                }
            }
        }
        addrs.sort();
        addrs.dedup();
        addrs
    }
}

// ============================================================
// 辅助函数
// ============================================================

fn attr_val_to_parts(val: &DeviceAttrValue) -> (u16, DeviceAttrOverride) {
    match val {
        DeviceAttrValue::Address(a) => (*a, DeviceAttrOverride {
            address: *a,
            formula: None,
            write_formula: None,
            unit: None,
            min: None,
            max: None,
            decimal_places: None,
            read_method: None,
            write_method: None,
            batch_address: None,
        }),
        DeviceAttrValue::Full(ov) => (ov.address, ov.clone()),
    }
}

fn format_hmi_data(value: f64, decimal_places: u8) -> u16 {
    let scaled = value * 10f64.powi(decimal_places as i32);
    (scaled.round() as i64).clamp(0, 65535) as u16
}

fn merge_contiguous_addresses(devices: &[DeviceConfig]) -> Vec<(u16, u16)> {
    let mut addresses: Vec<u16> = Vec::new();
    for d in devices {
        for (_, attr_val) in &d.attrs {
            let (addr, _) = attr_val_to_parts(attr_val);
            addresses.push(addr);
        }
    }
    addresses.sort();
    addresses.dedup();
    if addresses.is_empty() {
        return Vec::new();
    }
    merge_addresses_from_list(&addresses)
}

fn merge_addresses_from_list(addresses: &[u16]) -> Vec<(u16, u16)> {
    if addresses.is_empty() {
        return Vec::new();
    }
    let mut merged = Vec::new();
    let mut start = addresses[0];
    let mut count = 1u16;
    for &addr in &addresses[1..] {
        if addr == start + count {
            count += 1;
        } else {
            merged.push((start, count));
            start = addr;
            count = 1;
        }
    }
    merged.push((start, count));
    merged
}

fn apply_formula(raw_value: u16, formula: Option<&str>) -> f64 {
    let val = raw_value as f64;
    match formula {
        Some(f) => {
            let expr = f.replace("$raw", &val.to_string());
            meval::eval_str(&expr).unwrap_or(val)
        }
        None => val,
    }
}

fn reverse_formula(value: f64, decimal_places: u8) -> f64 {
    value * 10f64.powi(decimal_places as i32)
}
