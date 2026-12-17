# Use Rust for orchestration and TypeScript for the interface and scripts

The persistent service uses Rust and Tokio for workflow scheduling and process management. TypeScript supports the shared interface and user-authored scripts. This split adds a language boundary to maintain, a trade-off we accept subject to [Linux performance validation](0021-shared-client-interface.md#linux-desktop-performance-targets).

| Component | Technology |
| --- | --- |
| Workflow engine and background service | Rust with Tokio |
| Native client shell | Tauri 2 |
| Shared interface and graph editor | React, TypeScript, and React Flow |
| Persistent service state | SQLite |
| Custom workflow scripts | Isolated TypeScript runtime |
| Live updates between clients and service | WebSockets |
| Agent access to workflow controls | MCP |
| Private remote connectivity | Tailscale |

The service launches coding agents through their [local provider integrations](0001-standalone-orchestration.md#agent-providers). MCP gives authorized agents a way to create and operate workflows.
