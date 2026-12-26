pub mod account;
pub mod audio;
pub mod cloud;
pub mod engine;
pub mod importer;
pub mod lyrics;
pub mod net;
pub mod onset;
pub mod recommend;
pub mod song;
pub mod store;
pub mod text;
pub mod theme;
pub mod types;
pub mod ui;
pub mod updater;
#[cfg(windows)]
pub mod win;

/// Momento en que arrancó el programa (para medir la apertura).
pub static START: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
