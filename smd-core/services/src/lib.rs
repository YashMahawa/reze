//! Native desktop services. Install the platform once and use the APIs on
//! the UI thread. Background workers exchange data through channels.
pub mod agent_bridge;
pub mod cloud_mcp;
pub mod platform;
mod private;

/// Where every app's Report a bug opens: a new issue on GitHub.
pub const REPORT_BUG_URL: &str = "https://github.com/YashMahawa/reze/issues/new";
