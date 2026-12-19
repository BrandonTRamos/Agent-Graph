// A file that returns without running tests can itself appear as one "pass".
// Require a real per-file summary in addition to the runner's final event.
export default async function* report(events) {
  const rows = [];
  let summary, signal, exit;
  for await (const { type, data } of events) {
    if (type === "test:pass" || type === "test:fail") {
      const error = data.details.error;
      if (error?.signal) signal = error.signal;
      if (error?.exitCode) exit = error.exitCode;
      rows.push([
        data.name,
        data.skip || data.todo
          ? "skipped"
          : type === "test:pass"
            ? "passed"
            : "failed",
      ]);
    }
    if (type === "test:summary") {
      if (data.file) summary = data.counts;
      else
        yield JSON.stringify({
          rows,
          summary,
          signal,
          exit,
          counts: data.counts,
        });
    }
  }
}
