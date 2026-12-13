//! Native desktop services. Install the platform once and use the APIs on
//! the UI thread. Background workers exchange data through channels.
pub mod agent_bridge;
pub mod cloud_mcp;
pub mod platform;
mod private;
