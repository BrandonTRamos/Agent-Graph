# Run Agent Graph on Linux

The first executable Workflow waits for a chosen number of seconds, then reports completion. The user service owns the timer, SQLite history and controls. You can close every window while it runs. No agent provider, GitHub login or T3 Code installation is required.

## Build

Use a Linux desktop with systemd user sessions, a current stable Rust toolchain (1.100 tested), Node.js 22.24.0 with npm (also used for the isolated [TypeScript runtime](scripts.md)) and WebKitGTK 4.1. On Ubuntu 24.04, install these build and test dependencies as an administrator.

```sh
apt-get update
apt-get install -y git bubblewrap gcc-13 cmake build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev \
  libssl-dev librsvg2-dev xvfb xauth dbus-daemon webkit2gtk-driver desktop-file-utils python3 python3-websockets \
  libnotify-bin python3-dbus python3-gi
```

Run the following as the desktop user from the checkout. The native build embeds the compiled React interface, so rebuild the frontend first after UI changes.

```sh
npm --prefix desktop ci
npm --prefix desktop run build
cargo build --locked --release --workspace
cargo build --locked --release -p agent-graph --features test-automation --bin agent-graph-test
cargo test --locked
scripts/smoke.sh
```

The [Command Step](commands.md) tests require x86-64 Linux, the Ubuntu 24.04 GCC 13 toolchain layout, Git, util-linux, bubblewrap with `--bind-fd`, `--disable-userns` and `--seccomp` support (0.11 tested), unprivileged user namespaces and seccomp. Check the installed bubblewrap version before running the tests. A Host that denies namespace creation cannot run restricted commands. They run real service processes with disposable state and use the public socket. The smoke test stages the release in a temporary home, validates the desktop launcher and systemd unit, starts its own service and checks production automation refusal and drives the separately built test client under Xvfb with WebKitWebDriver. It never contacts the user service manager.

For [Workspace cleanup checks](workspaces.md#verifying-cleanup-on-linux), install Python 3.11 or newer, GNU grep and GNU coreutils including `stat`.

See the [Linux acceptance report](acceptance.md) for the performance exercise, reboot procedure and remaining release checks.

## Install and start automatically

### Ubuntu 24.04 with restricted user namespaces

Use the root-owned runtime on a stock installation. The user service still runs as the signed-in user. The AppArmor profile attaches only to the fixed service executable. The system bubblewrap launcher inherits namespace creation rights. Other executed programs receive an additional stacked profile that denies user namespaces. The kernel's system-wide restriction stays enabled. The service's own bubblewrap, capability, no-new-privileges and seccomp checks still apply. The desktop and MCP adapter have no profile exception.

1. Build as an ordinary user. Confirm Node 22.24.0. Keep the test client out of this installation. Tests that launch service binaries directly from a writable build directory require a separate test Host that already permits user namespaces.
2. As administrator, create a private staging directory with `install -d -m700 /root/agent-graph-release`. Copy the reviewed `scripts/install-ubuntu-runtime.sh`, `packaging/agent-graph.apparmor`, and the production `agent-graph`, `agent-graph-service` and `agent-graph-mcp` release binaries there. Copy the actual Node executable as `agent-graph-node`. Use regular root-owned files without group or other write permissions. Verify all six files in the private staging directory against the trusted release before proceeding. Never run the installer as root from a user-writable checkout.
3. As administrator, run `cd /root/agent-graph-release && sh ./install-ubuntu-runtime.sh`. This installs the binaries under `/opt/agent-graph` and loads `/etc/apparmor.d/agent-graph-service`. The administrator never starts a root service. For updates, stop the user unit and close the desktop before replacing the runtime.
4. Back in the matching checkout as the desktop user, run `scripts/install.sh --ubuntu`. It creates local binary links, installs the launcher and starts the unit using the absolute root-owned path. Use the linger and status commands below. Reopen the desktop after upgrades so its executable matches the service's pinned client identity.
5. Verify `cat /proc/$(systemctl --user show agent-graph.service -p MainPID --value)/attr/current` reports `agent-graph-service (enforce)`. In a disposable Project, run a Read-only Command with `["cat","/proc/self/attr/current"]`. Its label must include both `agent-graph-payload` and `agent-graph-service` in enforce mode. Check that `cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns` still reports 1. If these checks fail, stop and inspect AppArmor status and kernel audit messages. Do not attach exceptions to a writable executable.

The Host owner controls the service account, binaries and configuration. This profile grants no root identity and does not defend against a compromised owner or administrator. Linger needs the user's home at boot. To uninstall this runtime, disable and stop all affected user units, close the clients and have the administrator unload the specific profile with `apparmor_parser -R /etc/apparmor.d/agent-graph-service` before removing that file and the four installed binaries. Keep project data and history.

### Hosts already permitting unprivileged user namespaces

```sh
scripts/install.sh
```

### Automatic start for either installation

```sh
loginctl enable-linger "$USER"
loginctl show-user "$USER" -p Linger
systemctl --user is-enabled agent-graph.service
systemctl --user status agent-graph.service
```

The per-user installer copies the desktop, service and [MCP adapter](mcp.md) into `~/.local/bin`, registers a desktop launcher, enables the systemd user unit and restarts it. Reinstalling keeps your data. Linger starts your user manager at boot and keeps it running after logout. This applies to all your enabled user services and may require administrator authorization. Check for `Linger=yes` and an enabled, active unit. Without linger, automatic start waits for login. The home directory must be available at boot.

1. Launch **Agent Graph** from the application menu or run `~/.local/bin/agent-graph`. Choose a duration and select **Start Run**. Note the Run ID.
2. Close the desktop while the wait is active. Reopen after its deadline. Select the Run under **Recent runs** and inspect both Steps. Verify the same Run, timestamps, output and single completion in Activity.
3. Start another Run and pause it. The active wait continues. The report Step waits for **Resume**. Cancel an active wait and select **Retry** to see both Attempts.
4. To verify boot recovery, start a longer wait, reboot, then inspect `journalctl --user -b -u agent-graph.service` and reopen the desktop. Verify the same deadline and Attempt. An overdue wait completes after service startup. A paused Run still needs **Resume**.

For diagnosis, use `journalctl --user -u agent-graph.service`. Check that the app and service use the same absolute `XDG_STATE_HOME` (default `~/.local/state`). Stop and disable the service with `systemctl --user disable --now agent-graph.service`. This leaves history in place.

See [Projects and Git Workspaces](workspaces.md) to register repositories, choose a Workspace and recover retained work.

## Monitor a Run

Filter **Dashboard**, **Inbox** or **Runs** by project. Select a decision or an active Step to jump directly to its inspector. A failed Run opens on its failed Step. Use **Alt+↑** and **Alt+↓** to switch Steps, **Esc** to return, and drag the divider or focus it and press **←** or **→** to resize. The app remembers the split.

Select an Iteration and Attempt to read its Activity. **Stop following** holds your place while new events arrive. **Resume following** scrolls to the end of the selected history. **Data**, **Changes** and **Details** show the evidence available for that Attempt. A missing field is unavailable. An empty result means the service supplied a value.

The installed smoke test first drives a disposable service. It then starts a separate scripted Watch endpoint on the same temporary socket to exercise pending decisions, a failed assertion, concurrent reviewers, restricted evidence and reconnect with overlapping events. These scenarios test the client. They do not start real agents or grant approvals.

### Desktop layout and Replay

The footer holds open Run tabs, panel controls and the theme. **System** follows the desktop’s light or dark setting and is the default. **Light** and **Dark** stay as chosen. The app reopens on the dashboard with the saved tabs, panel sizes, visibility, theme and graph positions. Drag a panel edge or focus it and use the arrow keys. Use **Split inspector** to pin a Step next to another Step. Each pane has its own timeline, follow control and Attempt selection.

| Shortcut | Action |
| --- | --- |
| Ctrl+B | Toggle the dashboard sidebar |
| Ctrl+I | Toggle the Run inspector |
| Ctrl+J | Toggle Terminal, Logs and Diagnostics |
| Alt+↑ / Alt+↓ | Select the previous or next Step |
| ← / → on the Replay slider | Move by one public event |
| Esc | Return to the Run list |

**What happens next** in the Step inspector lists each way a Step may still go, with its condition and the passes left in its Loop. A condition without plain wording shows its reference and expected value. Once the Step finishes, it shows the route it took and the recorded reason. Replay shows a route only from its own event on. A destination you may not see reads as a restricted Step.

**Edit** loads the current Workflow file and selects the corresponding Step when available. **Live** and **Replay** share the Run Snapshot. Replay starts at the last visible event. Drag the slider or use the previous and next buttons to follow the ordered history across Steps, branches and nested calls. Incoming events extend the slider without advancing the selection. Events with the same timestamp retain service order. All three bottom views respect the Replay cursor.

**Terminal** follows output from Command Steps and agent tools as it arrives. Use **Stop following output** to keep your place and **Resume following output** to jump to the latest line. The panel is read-only. To reply to an agent question, open the question notification or select the Step in **Live**. Replay shows the recorded conversation without session controls.

The client reconstructs activity from public events. Completed Attempt results become visible at the corresponding completion event. Evidence without a historical source stays unavailable. Return to **Live** for pending decisions and Run controls.

### Notifications

Open the bell and select **Preferences**. Choose a Workflow, enable event types, group related alerts by Run and category, and set quiet hours in local time. A window can cross midnight. Equal start and end times silence banners all day. Quiet hours leave the alerts in the notification list. Click an alert to open its decision or Step timeline.

Banners work in the running desktop app. Optional **Linux notifications** use `notify-send` with action support (Ubuntu package `libnotify-bin`). The system notification includes the Run number and category only. The Open action requires a desktop notification daemon with action support. The installed smoke uses the real command with a private D-Bus notification service that invokes Open.

The [Replay exercise](../scripts/replay.py) supplies representative Watch events for two reviewers on one commit, interleaved messages, split verdicts, questions, deployment failures, rate limits, authentication, stalls and thresholds. These events demonstrate client behavior while provider and delivery integrations are in development. They do not certify a provider, GitHub deployment or Linux notification daemon.

## Public local protocol

The service owns a private per-user directory at `$XDG_STATE_HOME/agent-graph`. The desktop and other local clients connect over WebSocket on the Unix socket `control.sock`. No TCP listener or browser endpoint is needed. The installed desktop controls demo Runs and projects. Any process running under the same Linux account can call `capabilities`, `providers`, `workflowSchema` and `startWorkflow` without a credential. These agent starts skip start review, including after edits, and can consume subscriptions or run configured integrations. Use explicit Step gates for sensitive actions. Other agent operations require a [Workflow grant](workflows.md#trust-and-agent-grants). Send one JSON text request per connection.

The service opens its sibling `agent-graph` executable at startup. It compares each Linux Unix-socket peer's executable device and inode with that pinned file using kernel peer credentials and `/proc`. A client-supplied identity cannot select the desktop role. If the binary or peer information is unavailable, desktop access fails closed. Restart the service after replacing either executable. Keep the installed binaries, service state, desktop process and user session private. This boundary distinguishes ordinary clients. It cannot protect against unrestricted code running as the owner that can rewrite the installation or database, inject into the desktop or automate its UI.

| Request | Result |
| --- | --- |
| `{"op":"start","seconds":30}` | Start a separate Run. Accepts 1–86400 whole seconds. |
| `{"op":"pause","id":1}` | Hold new scheduling while in-flight work finishes. |
| `{"op":"resume","id":1}` | Release a paused Run. |
| `{"op":"cancel","id":1}` | Cancel outstanding work and record remaining effects. A local wait has none. |
| `{"op":"retry","id":1}` | Retry cancelled work in the same Run. Preserve completed Steps. |
| `{"op":"watch","after":0}` | Receive current Runs and all events after this exclusive cursor, then stay connected for live updates. |

Actions return `{"run": ...}` once committed. Errors return `{"error":"..."}`. Each watch frame contains `runs` (the full current list), `events` (ordered changes since the last frame) and `cursor` (the latest sequence). Replace current state and append events together before saving the cursor. Use zero to reconstruct history on a fresh launch. On disconnect, reopen with the last applied cursor. Avoid automatically resending actions after a lost response. Times are Unix milliseconds. Identify Attempts by Run ID, Step ID and Attempt number.

Production exits with code 78 when Tauri WebDriver or a WebKit inspector server is requested. For smoke and benchmark checks, also build `cargo build --offline --locked --release -p agent-graph --features test-automation --bin agent-graph-test`. The harness verifies production refusal then stages that separate client in its disposable HOME before starting its own service. Never install the test binary as the owner desktop. The normal installer selects only the production name, including after an all-features build.

### Unattended notifications

Set `"notifications":{"stallSeconds":300,"thresholdSeconds":3600}` at the Workflow root to record prolonged inactivity between Run events and total elapsed Run time. These are optional, independent thresholds. Deliberate waits count as inactivity. Paused Runs do not emit timed alerts. Rate limits and sign-in alerts use the recovery category on the actual service event.

Enable Linux notifications in Preferences for each Workflow. The desktop saves the native setting, grouping, muted categories and quiet hours with the service. Without a connected desktop the service calls `/usr/bin/notify-send` with only a Run number and category. This requires a user bus and a notification daemon. Delivery is best effort. Direct navigation is available in the connected desktop and its durable alert history.

### Ubuntu sandbox prerequisite

On Ubuntu 24.04 a working `bwrap --version` alone does not establish that unprivileged user namespaces work. Use the [root-owned runtime](#ubuntu-2404-with-restricted-user-namespaces) and see the [reboot exercise](acceptance.md#fresh-installation).
