#![recursion_limit = "512"]

mod app;
mod config;
mod controllers;
mod error;
mod event_bus;
mod models;
mod state;
mod utils;

use std::net::SocketAddr;
use tracing::{info, error};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter, Layer};

#[tokio::main]
async fn main() {
    init_logging();

    let _ = std::fs::create_dir_all("logs");

    let app = match app::create_app().await {
        Ok(app) => app,
        Err(e) => {
            error!("应用初始化失败: {}", e);
            std::process::exit(1);
        }
    };

    let host: String;
    let port: u16;
    {
        let global_config = state::GLOBAL_CONFIG.read();
        host = global_config["http"]["host"]
            .as_str()
            .unwrap_or("0.0.0.0")
            .to_string();
        port = global_config["http"]["port"]
            .as_u64()
            .unwrap_or(5000) as u16;
    }

    let addr: SocketAddr = format!("{}:{}", host, port)
        .parse()
        .expect("无效的监听地址");

    info!("CDU工作台服务启动: http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("无法绑定端口");

    if let Err(e) = axum::serve(listener, app).await {
        error!("服务运行错误: {}", e);
    }
}

fn init_logging() {
    let file_appender = tracing_appender::rolling::daily("logs", "app.log");
    let (non_blocking, _guard) = tracing_appender::non_blocking(file_appender);

    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info"));

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(non_blocking)
                .with_ansi(false)
                .with_filter(EnvFilter::new("warn")),
        )
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stdout)
                .with_target(true)
                .with_filter(env_filter),
        )
        .init();

    std::mem::forget(_guard);
}
