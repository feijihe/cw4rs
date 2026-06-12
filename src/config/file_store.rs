use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

pub type ConfigType = serde_json::Value;

/// FileStore — YAML/JSON配置存储，支持自动保存和变更回调
pub struct FileStore {
    pub config: RwLock<ConfigType>,
    config_path: PathBuf,
    default_path: Option<PathBuf>,
    callbacks: RwLock<Vec<Box<dyn Fn(&ConfigType, &ConfigType) + Send + Sync>>>,
}

impl FileStore {
    pub fn new<P: AsRef<Path>>(config_path: P, default_path: Option<P>) -> Result<Self, crate::error::AppError> {
        let config_path = config_path.as_ref().to_path_buf();
        let default_path = default_path.map(|p| p.as_ref().to_path_buf());

        // 确保目录存在
        if let Some(parent) = config_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut store = Self {
            config: RwLock::new(serde_json::Value::Object(serde_json::Map::new())),
            config_path,
            default_path,
            callbacks: RwLock::new(Vec::new()),
        };

        store.load_config()?;
        Ok(store)
    }

    /// 加载配置：先读config.yaml，若为空则从default.yaml加载
    pub fn load_config(&mut self) -> Result<(), crate::error::AppError> {
        if self.config_path.exists() {
            let content = fs::read_to_string(&self.config_path)?;
            if !content.trim().is_empty() {
                let ext = self.config_path.extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("yaml");

                let config: ConfigType = match ext {
                    "json" => serde_json::from_str(&content)?,
                    _ => {
                        let yaml_val: serde_yaml::Value = serde_yaml::from_str(&content)?;
                        serde_json::to_value(yaml_val)?
                    }
                };
                *self.config.write() = config;
                return Ok(());
            }
        }

        // 回退到默认配置
        if let Some(ref default_path) = self.default_path {
            if default_path.exists() {
                let content = fs::read_to_string(default_path)?;
                let yaml_val: serde_yaml::Value = serde_yaml::from_str(&content)?;
                let config: ConfigType = serde_json::to_value(yaml_val)?;
                *self.config.write() = config;
            }
        }

        Ok(())
    }

    /// 保存配置到文件
    pub fn save_config(&self) -> Result<(), crate::error::AppError> {
        let config = self.config.read();
        let ext = self.config_path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("yaml");

        let content = match ext {
            "json" => serde_json::to_string_pretty(&*config)?,
            _ => {
                let yaml_val: serde_yaml::Value = serde_json::from_value(config.clone())?;
                serde_yaml::to_string(&yaml_val)?
            }
        };

        fs::write(&self.config_path, content)?;

        // 触发回调
        let old_config = config.clone();
        drop(config);

        let callbacks = self.callbacks.read();
        for cb in callbacks.iter() {
            cb(&serde_json::Value::Null, &old_config);
        }

        Ok(())
    }

    /// 注册变更回调
    pub fn on_change<F: Fn(&ConfigType, &ConfigType) + Send + Sync + 'static>(&self, callback: F) {
        self.callbacks.write().push(Box::new(callback));
    }

    /// 读取默认配置
    pub fn get_default_config(&self) -> Result<ConfigType, crate::error::AppError> {
        if let Some(ref default_path) = self.default_path {
            if default_path.exists() {
                let content = fs::read_to_string(default_path)?;
                let yaml_val: serde_yaml::Value = serde_yaml::from_str(&content)?;
                return Ok(serde_json::to_value(yaml_val)?);
            }
        }
        Ok(serde_json::Value::Object(serde_json::Map::new()))
    }

    /// 重置配置（全部或指定keys）
    pub fn reset_config(&self, keys: Option<&[&str]>) -> Result<(), crate::error::AppError> {
        let default_config = self.get_default_config()?;
        let mut config = self.config.write();

        if let Some(keys) = keys {
            for key in keys {
                if let Some(default_val) = default_config.get(key) {
                    if let Some(obj) = config.as_object_mut() {
                        obj.insert(key.to_string(), default_val.clone());
                    }
                }
            }
        } else {
            *config = default_config;
        }

        drop(config);
        self.save_config()
    }

    /// 获取值（点号分隔路径，如 "http.port"）
    pub fn get(&self, path: &str) -> Option<serde_json::Value> {
        let config = self.config.read();
        get_json_path(&config, path).cloned()
    }

    /// 设置值
    pub fn set(&self, path: &str, value: serde_json::Value) -> Result<(), crate::error::AppError> {
        let mut config = self.config.write();
        set_json_path(&mut config, path, value)?;
        drop(config);
        self.save_config()
    }
}

fn get_json_path<'a>(value: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    let parts: Vec<&str> = path.split('.').collect();
    let mut current = value;
    for part in parts {
        match current {
            serde_json::Value::Object(map) => {
                current = map.get(part)?;
            }
            _ => return None,
        }
    }
    Some(current)
}

fn set_json_path(
    value: &mut serde_json::Value,
    path: &str,
    new_value: serde_json::Value,
) -> Result<(), crate::error::AppError> {
    let parts: Vec<&str> = path.split('.').collect();
    let last_idx = parts.len() - 1;
    let mut current = value;

    for (i, part) in parts.iter().enumerate() {
        if i == last_idx {
            if let serde_json::Value::Object(map) = current {
                map.insert(part.to_string(), new_value.clone());
            }
        } else {
            if let serde_json::Value::Object(map) = current {
                if !map.contains_key(*part) {
                    map.insert(part.to_string(), serde_json::Value::Object(serde_json::Map::new()));
                }
                current = map.get_mut(*part).unwrap();
            }
        }
    }
    Ok(())
}

/// 全局配置加载（global_config合并default+user）
pub fn load_global_config() -> Result<serde_json::Value, crate::error::AppError> {
    let default_path = Path::new("configuration/global_config/default.yaml");
    let config_path = Path::new("configuration/global_config/config.yaml");

    let mut config = if default_path.exists() {
        let content = fs::read_to_string(default_path)?;
        let yaml_val: serde_yaml::Value = serde_yaml::from_str(&content)?;
        serde_json::to_value(yaml_val)?
    } else {
        serde_json::Value::Object(serde_json::Map::new())
    };

    if config_path.exists() {
        let content = fs::read_to_string(config_path)?;
        if !content.trim().is_empty() {
            let user_val: serde_yaml::Value = serde_yaml::from_str(&content)?;
            let user_config = serde_json::to_value(user_val)?;
            merge_json(&mut config, &user_config);
        }
    }

    Ok(config)
}

fn merge_json(base: &mut serde_json::Value, overlay: &serde_json::Value) {
    match (base, overlay) {
        (serde_json::Value::Object(base_map), serde_json::Value::Object(overlay_map)) => {
            for (key, val) in overlay_map {
                if let Some(base_val) = base_map.get_mut(key) {
                    merge_json(base_val, val);
                } else {
                    base_map.insert(key.clone(), val.clone());
                }
            }
        }
        (base, overlay) => {
            *base = overlay.clone();
        }
    }
}
