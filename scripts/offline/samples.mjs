// Controlled observations for evidence validation and Workflow route tests.
function sample(index) {
  const client = ["agent-graph", "WebKitNetworkPr", "WebKitWebProces"].map(
    (name, pid) => ({
      name,
      pid: pid + 10,
      start: 100,
      ticks: index,
      Pss: 50000000,
      Rss: 120000000,
      fds: 20,
      threads: 4,
    }),
  );
  return {
    at: index * 5,
    client,
    service: { ...client[0], name: "agent-graph-ser", pid: 9 },
  };
}

export function reference() {
  const input = (length) => Array(length).fill(25);
  const window = (duration, result) => ({
    duration,
    batches: duration * 5,
    streams: 20,
    ...result,
  });
  const motion = window(5, { frames: 325, changes: 300, elapsed: 5000 });
  return {
    build: "release-3 x11-no-dri3",
    baseline: { seconds: 2, cores: 0.2, cpu: 0, memory: 0 },
    seconds: 85,
    conditions: Array(84).fill({
      seconds: 1,
      cores: 1.5,
      cpu: 0.02,
      memory: 0,
    }),
    launches: [1.5, 1, 1, 1, 1],
    hz: 100,
    idle: Array.from({ length: 7 }, (_, i) => sample(i)),
    pan: { ...motion, mode: "pan" },
    zoom: { ...motion, mode: "zoom" },
    latency: window(4, { ms: input(30) }),
    redraw: window(3, { cards: 0 }),
    cycles: Array.from({ length: 5 }, (_, i) => ({
      cards: 500,
      display: [1280, 1024, 24, 1080, 740, 1],
      routes: 500,
      active: 20,
      replay: 2000 + i * 100,
      delivered: 2000 + i * 100,
      complete: true,
      settled: sample(i).client,
      settleSeconds: 2,
      input: window(1, { ms: input(8) }),
    })),
  };
}

export function cleanFrame(name, index) {
  return {
    name,
    changed: 0,
    errors: [],
    checks: [
      "theme",
      "cards",
      "edges",
      "overlap",
      "connections",
      "labels",
      "controls",
      ...[
        ["rail"],
        ["description"],
        ["approval", "focus"],
        ["reviewers"],
        ["failure"],
        ["replay"],
      ][index],
    ],
  };
}
