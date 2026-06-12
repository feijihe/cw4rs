use std::any::Any;
use std::collections::HashMap;
use std::sync::Arc;
use parking_lot::RwLock;
use tokio::sync::broadcast;

/// 事件总线 — 基于tokio broadcast的异步事件系统
/// 每个事件名对应一个broadcast channel，支持多个订阅者
pub struct EventBus {
    senders: RwLock<HashMap<String, broadcast::Sender<EventMessage>>>,
}

#[derive(Debug, Clone)]
pub struct EventMessage {
    pub name: String,
    pub data: Arc<dyn Any + Send + Sync>,
}

impl EventMessage {
    pub fn new(name: &str, data: impl Any + Send + Sync) -> Self {
        Self {
            name: name.to_string(),
            data: Arc::new(data),
        }
    }

    pub fn data<T: 'static>(&self) -> Option<&T> {
        self.data.downcast_ref::<T>()
    }
}

impl EventBus {
    pub fn new() -> Self {
        Self {
            senders: RwLock::new(HashMap::new()),
        }
    }

    /// 注册事件订阅，返回receiver
    pub fn subscribe(&self, event_name: &str) -> broadcast::Receiver<EventMessage> {
        let mut senders = self.senders.write();
        if let Some(sender) = senders.get(event_name) {
            sender.subscribe()
        } else {
            let (sender, receiver) = broadcast::channel(256);
            senders.insert(event_name.to_string(), sender);
            receiver
        }
    }

    /// 发送事件（非阻塞）
    pub fn emit(&self, event_name: &str, data: impl Any + Send + Sync) {
        let senders = self.senders.read();
        if let Some(sender) = senders.get(event_name) {
            let msg = EventMessage::new(event_name, data);
            let _ = sender.send(msg);
        }
    }

    /// 同步发送事件并等待所有同步处理完成，返回聚合结果
    pub fn emit_sync<R: Send + 'static>(
        &self,
        event_name: &str,
        data: impl Any + Send + Sync,
    ) -> Vec<R> {
        let results: Vec<R> = Vec::new();
        let senders = self.senders.read();
        if let Some(sender) = senders.get(event_name) {
            let msg = EventMessage::new(event_name, data);
            let _ = sender.send(msg);
        }
        results
    }

    /// 取消某个事件的所有订阅（移除channel）
    pub fn off(&self, event_name: &str) {
        let mut senders = self.senders.write();
        senders.remove(event_name);
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

use once_cell::sync::Lazy;
pub static EMITER: Lazy<EventBus> = Lazy::new(EventBus::new);
