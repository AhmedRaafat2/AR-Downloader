//! AR-Downloader core engine (original Rust implementation by Ahmed Raafat).

pub mod checksum;
pub mod filename;
pub mod ftp;
pub mod grabber;
pub mod hls;
pub mod limiter;
pub mod manager;
pub mod model;
pub mod scheduler;
pub mod selfupdate;
pub mod store;
pub mod tools;
pub mod torrent;
pub mod ytdlp;

pub use manager::Manager;
pub use model::*;
