# Personal relay v2

Keep the Node v1 service and desktop local MCP independent. Use a separate
Worker with one active SQLite Durable Object per deployment. The deployer
issues a 15-minute setup file. A secret digest selects a stable room so all
claims race on one persistent record. Rotation disconnects the old directory.
The first app is the owner. It can mint one five-minute, single-use invitation
at a time, carried as identical JSON by QR or file. Only this owner can add or
remove peers. Each registration gets separate random socket and AI credentials.
The directory persists hashes and labels. Removing a registration invalidates
both credentials and drops outstanding work. Reconnecting never enrolls.

Apps initiate outbound TLS sockets while sharing is enabled. Route a small
common set of Streamable HTTP tools to existing open-tab handlers. Require an
explicit device when ambiguous and a current revision for edits. No folder
tools, persistent payloads or automatic migration of old shared credentials.
Use hibernating sockets and cap requests, response bytes and registrations.
Treat the operator and AI client as trusted with shared notes.
