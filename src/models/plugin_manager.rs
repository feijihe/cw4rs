use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use parking_lot::RwLock;
use tracing::{info, warn, error};

use super::plugin::Plugin;
use super::sensor::{SensorsConfig, ComputedDeviceConfig, DeviceConfig, GroupConfig};
use crate::event_bus::EMITER;
use crate::state;

/// 插件管理器
pub struct PluginManager {
    pub plugins: RwLock<HashMap<String, Arc<Plugin>>>,
    pub sensors_config: RwLock<Option<SensorsConfig>>,
    polling_active: RwLock<bool>,
}

impl PluginManager {
    pub fn new() -> Self {
        Self {
            plugins: RwLock::new(HashMap::new()),
            sensors_config: RwLock::new(None),
            polling_active: RwLock::new(false),
        }
    }

    pub fn load_config(&self, config_path: &str) -> Result<(), crate::error::AppError> {
        let content = std::fs::read_to_string(config_path)?;
        let config: SensorsConfig = serde_yaml::from_str(&content)?;
        *self.sensors_config.write() = Some(config.clone());

        let mut plugins = self.plugins.write();
        plugins.clear();

        // 新格式: registers (plugin -> sensor -> items)
        if !config.registers.is_empty() {
            for (plugin_name, sensors) in &config.registers {
                let meta = config.plugins.get(plugin_name);
                let hmi_base = meta.map(|m| m.hmi_base).unwrap_or(0);
                let write_method = meta.and_then(|m| m.write_method.clone());

                let plugin = Plugin::from_registers(plugin_name, hmi_base, write_method, sensors);
                plugins.insert(plugin_name.to_lowercase(), Arc::new(plugin));
            }
            info!("通过寄存器列表加载了 {} 个插件", plugins.len());
            return Ok(());
        }

        // 旧格式: types + devices
        if !config.types.is_empty() {
            let mut type_devices: HashMap<String, Vec<DeviceConfig>> = HashMap::new();
            for d in &config.devices {
                type_devices.entry(d.device_type.clone()).or_default().push(d.clone());
            }

            for (type_key, devices) in &type_devices {
                let type_config = match config.types.get(type_key) {
                    Some(tc) => tc,
                    None => {
                        warn!("类型 '{}' 未在 types 中定义，跳过 {} 个设备", type_key, devices.len());
                        continue;
                    }
                };

                let group_list = build_group_list(devices);

                let plugin_name = type_config.plugin_name.clone()
                    .unwrap_or_else(|| capitalize(type_key));

                let plugin = Plugin::from_type_config(
                    &plugin_name,
                    type_key,
                    type_config,
                    devices,
                    group_list,
                );
                plugins.insert(plugin.name.to_lowercase(), Arc::new(plugin));
            }

            info!("通过旧格式加载了 {} 个插件", plugins.len());
            return Ok(());
        }

        warn!("sensors.yaml 中未找到有效的寄存器或设备配置");
        Ok(())
    }

    pub fn get_plugin(&self, name: &str) -> Option<Arc<Plugin>> {
        self.plugins.read().get(&name.to_lowercase()).cloned()
    }

    pub fn get_all_plugin_data(&self) -> Vec<serde_json::Value> {
        let plugins = self.plugins.read();
        let mut result = vec![];
        for plugin in plugins.values() {
            result.extend(plugin.get_device_data(None));
        }
        result
    }

    pub fn get_computed_values(&self) -> Vec<serde_json::Value> {
        let config = self.sensors_config.read();
        let plugins = self.plugins.read();
        let mut results = Vec::new();
        if let Some(ref config) = *config {
            for cd in &config.computed_devices {
                let val = self.evaluate_computed(cd, &plugins);
                results.push(serde_json::json!({
                    "name": cd.name, "value": val, "unit": cd.unit, "address": cd.address,
                }));
            }
        }
        results
    }

    fn evaluate_computed(
        &self,
        computed: &ComputedDeviceConfig,
        plugins: &HashMap<String, Arc<Plugin>>,
    ) -> f64 {
        static RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
            regex::Regex::new(r"(\w+)\.(\w+)\.(\w+)").unwrap()
        });
        let mut expr = computed.expression.clone();
        for cap in RE.captures_iter(&computed.expression) {
            let plugin_name = cap.get(1).unwrap().as_str();
            let device_name = cap.get(2).unwrap().as_str();
            let attr_name = cap.get(3).unwrap().as_str();
            if let Some(plugin) = plugins.get(&plugin_name.to_lowercase()) {
                for device in &plugin.sensors {
                    if device.name == device_name {
                        if let Some(val) = device.current_data.get(attr_name) {
                            let num = val.as_f64().unwrap_or(0.0);
                            expr = expr.replace(&cap.get(0).unwrap().as_str(), &num.to_string());
                        }
                    }
                }
            }
        }
        meval::eval_str(&expr).unwrap_or(0.0)
    }

    pub async fn control_by_name(
        &self,
        plugin_name: &str,
        device_id: Option<&str>,
        values: HashMap<String, serde_json::Value>,
    ) -> Result<(), String> {
        let plugins = self.plugins.read();
        let plugin = plugins
            .get(&plugin_name.to_lowercase())
            .ok_or_else(|| format!("插件 {} 不存在", plugin_name))?;
        let writes = if let Some(did) = device_id {
            plugin.write_modbus_value(did, &values)?
        } else {
            let mut all_writes = Vec::new();
            for device in &plugin.sensors {
                all_writes.extend(plugin.write_modbus_value(&device.name, &values)?);
            }
            all_writes
        };
        for (addr, val) in writes {
            EMITER.emit("mb_server_set_values", (addr, val));
        }
        Ok(())
    }

    /// 获取所有插件的合并寄存器地址（全局去重合并）
    pub fn get_all_merged_addresses(&self) -> Vec<(u16, u16)> {
        let plugins = self.plugins.read();
        let mut all_addrs: Vec<u16> = Vec::new();
        for plugin in plugins.values() {
            for (start, count) in &plugin.merged_addresses {
                for i in 0..*count {
                    all_addrs.push(start + i);
                }
            }
        }
        all_addrs.sort();
        all_addrs.dedup();
        if all_addrs.is_empty() {
            return Vec::new();
        }
        let mut merged = Vec::new();
        let mut start = all_addrs[0];
        let mut count = 1u16;
        for &addr in &all_addrs[1..] {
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

    /// 获取所有线圈类型传感器的地址列表
    fn get_all_coil_addresses(&self) -> Vec<u16> {
        let plugins = self.plugins.read();
        let mut addrs: Vec<u16> = Vec::new();
        for plugin in plugins.values() {
            for a in plugin.get_coil_addresses() {
                addrs.push(a);
            }
        }
        addrs.sort();
        addrs.dedup();
        addrs
    }

    /// 批量读取结果更新所有插件
    pub fn update_all_plugins(&self, _read_data: &HashMap<u16, u16>) {
        warn!("update_all_plugins: Plugin 未使用内部可变性包装，数据更新未执行");
    }

    /// 启动 Modbus 轮询任务（每200ms读取一次）
    pub fn start_polling(self: Arc<Self>) {
        *self.polling_active.write() = true;
        let this = self.clone();
        tokio::spawn(async move {
            info!("Modbus轮询任务启动 (间隔200ms)");
            let mut interval = tokio::time::interval(Duration::from_millis(200));
            loop {
                if !*this.polling_active.read() {
                    break;
                }
                interval.tick().await;
                this.poll_once().await;
            }
            info!("Modbus轮询任务停止");
        });
    }

    /// 执行一次轮询（仅在Modbus已连接时读取）
    async fn poll_once(&self) {
        if !*state::MODBUS_CONNECTED.read() {
            return;
        }

        let mut client_guard = state::MODBUS_CLIENT.lock().await;
        let client = match client_guard.as_mut() {
            Some(c) => c,
            None => return,
        };

        let mut all_results = HashMap::new();

        // 读取保持寄存器
        let merged = self.get_all_merged_addresses();
        if !merged.is_empty() {
            let mut read_ok = true;
            for (start, count) in &merged {
                match client.read_holding_registers(*start, *count).await {
                    Ok(values) => {
                        for (i, val) in values.iter().enumerate() {
                            all_results.insert(start + i as u16, *val);
                        }
                    }
                    Err(e) => {
                        warn!("Modbus读取保持寄存器失败 (地址{}数量{}): {}", start, count, e);
                        read_ok = false;
                        break;
                    }
                }
            }
            if !read_ok {
                drop(client_guard);
                return;
            }
        }

        // 读取线圈
        let coil_addrs = self.get_all_coil_addresses();
        if !coil_addrs.is_empty() {
            let mut read_ok = true;
            for &addr in &coil_addrs {
                match client.read_coils(addr, 1).await {
                    Ok(values) => {
                        let val = if values.first().copied().unwrap_or(false) { 1 } else { 0 };
                        all_results.insert(addr, val);
                    }
                    Err(e) => {
                        warn!("Modbus读取线圈失败 (地址{}): {}", addr, e);
                        read_ok = false;
                        break;
                    }
                }
            }
            if !read_ok {
                drop(client_guard);
                return;
            }
        }

        drop(client_guard);

        if !all_results.is_empty() {
            self.dispatch_results(&all_results);
        }
    }

    /// 将读取结果分发到各插件，并同步 HMI 数据到 Modbus Server
    fn dispatch_results(&self, read_data: &HashMap<u16, u16>) {
        // 读锁阶段：clone 并更新数据（不阻塞其他读）
        let modified: Vec<(String, Arc<Plugin>)> = {
            let plugins = self.plugins.read();
            plugins.iter().map(|(name, plugin)| {
                let mut p = (**plugin).clone();
                p.update_by_read_result(read_data);
                (name.clone(), Arc::new(p))
            }).collect()
        };

        // 写锁阶段：仅做快速插入（极短的独占时间）
        {
            let mut plugins = self.plugins.write();
            for (name, plugin) in modified {
                plugins.insert(name, plugin);
            }
        }

        // 同步 HMI 数据到 Modbus Server
        let plugins_read = self.plugins.read();
        for plugin in plugins_read.values() {
            plugin.sync_to_modbus_server();
        }
    }

    pub fn stop_polling(&self) {
        *self.polling_active.write() = false;
    }
}

impl Default for PluginManager {
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================
// 辅助函数
// ============================================================

/// 从 devices 构建分组列表（按 device.group 聚合）
fn build_group_list(devices: &[DeviceConfig]) -> Vec<GroupConfig> {
    let mut groups: indexmap::IndexMap<String, Vec<String>> = indexmap::IndexMap::new();
    for d in devices {
        if let Some(ref g) = d.group {
            groups.entry(g.clone()).or_default().push(d.name.clone());
        }
    }
    groups.into_iter().map(|(name, devices)| GroupConfig { name, devices }).collect()
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}
