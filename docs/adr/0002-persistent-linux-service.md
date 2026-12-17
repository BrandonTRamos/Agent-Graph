# Keep runs active independently of connected clients

A persistent Linux service owns run state and coordinates execution so work continues when every client disconnects. The Linux desktop app, remote macOS and iPhone apps over Tailscale, and MCP clients all control the same service. The service starts automatically after a reboot and recovers interrupted runs where possible.

## Crash recovery

The coordinator persists execution state as the run progresses, including completed steps, outputs, loop history, pending approvals, timers, and retry schedules. After a crash or reboot, it restores this state, reconnects to surviving agent sessions where possible, and checks the outcome of interrupted operations before resuming. Completed work stays complete. If the coordinator cannot determine how to resume safely, it pauses for human intervention.
