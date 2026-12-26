//! Native desktop services. Install the platform once and use the APIs on
//! the UI thread. Background workers exchange data through channels.
pub mod agent_bridge;
pub mod agent_setup;
pub mod cloud_mcp;
pub mod platform;
pub mod shortcuts;
pub mod unsaved;
pub mod update;
pub mod private;

/// Where every app's Report a bug opens: a new issue on GitHub.
pub const REPORT_BUG_URL: &str = "https://github.com/YashMahawa/reze/issues/new";
/// The website, as the README and About pages link it.
pub const WEBSITE_URL: &str = "https://reze.vexlor.dev";
/// The source code.
pub const SOURCE_URL: &str = "https://github.com/YashMahawa/reze";
