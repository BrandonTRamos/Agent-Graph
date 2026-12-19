import { spawn } from "node:child_process";

// The outer Command sandbox owns the PID namespace. Also bound each group
// locally, including descendants holding open either output pipe.
export function execute(argv, cwd, timeout, scratch) {
  return new Promise((resolve, reject) => {
    if (timeout <= 0) return reject(Error());
    const child = spawn(argv[0], argv.slice(1), {
      cwd,
      detached: true,
      stdio: ["ignore", "pipe", "pipe"],
      env: {
        ...process.env,
        TMPDIR: scratch,
        CARGO_NET_OFFLINE: "true",
        npm_config_offline: "true",
      },
    });
    let bytes = 0,
      reason;
    const chunks = [];
    function stop(why) {
      reason ??= why;
      child.stdout.destroy();
      child.stderr.destroy();
      if (child.pid) {
        try {
          process.kill(-child.pid, "SIGKILL");
        } catch {}
      }
    }
    const timer = setTimeout(() => stop("timeout"), timeout);
    const cancel = () => stop("interrupted");
    process.once("SIGTERM", cancel);
    process.once("SIGINT", cancel);
    for (const pipe of [child.stdout, child.stderr])
      pipe.on("data", (data) => {
        bytes += data.length;
        if (bytes > 4 << 20) stop("output limit");
        else if (pipe === child.stdout) chunks.push(data);
      });
    child.on("error", () => stop("tool unavailable"));
    child.once("close", (status, signal) => {
      clearTimeout(timer);
      process.off("SIGTERM", cancel);
      process.off("SIGINT", cancel);
      resolve({
        status,
        signal,
        reason,
        stdout: Buffer.concat(chunks).toString(),
      });
    });
  });
}
