# Keep workflow control on the private network

Local clients connect directly to the Linux service, and remote clients on macOS and iPhone connect over Tailscale. This keeps workflow control private without requiring a public control endpoint or an Agent Graph cloud service.

The host polls GitHub for events by default, accepting some delay in exchange for avoiding inbound connections. Users can explicitly enable a separate endpoint for external webhooks without exposing the control service.

## Device pairing

Each remote device must pair with the host once using a QR code or temporary code, even when it can already reach the host over Tailscale. The host remembers paired devices across sessions and lets the user revoke individual devices. Pairing requires no separate Agent Graph username, password, or cloud account.

Users can require Face ID or Touch ID for sensitive actions on supported devices.
