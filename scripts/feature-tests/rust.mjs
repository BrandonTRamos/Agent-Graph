import { dirname, relative } from "node:path";

// Never let a dropped #[ignore] move an account test into the offline set.
const accounts = new Set([
  "live_codex",
  "live_readiness",
  "live_claude",
  "live_agy",
]);
const sdk = new Set([
  "commands#quality_sdk::aliased_service_bypass_matches_local_eslint",
  "commands#quality_sdk::boolean_assertion_matches_local_clippy",
  "commands#quality_sdk::cold_and_warm_checkout_pass_offline",
  "commands#quality_sdk::failed_precheck_removes_only_its_private_build",
  "commands#quality_sdk::missing_component_stops_without_fallback",
  "github#implement::offline_repair_reviews_and_publishes_only_the_checked_fix",
  "github#implement::offline_unverifiable_candidate_stops_without_review_or_publication",
]);

function list(text) {
  const names = [...text.matchAll(/^(.+): test$/gm)].map((m) => m[1]);
  const totals = [...text.matchAll(/^(\d+) tests?, 0 benchmarks?$/gm)];
  if (
    !totals.length ||
    totals.reduce((n, m) => n + Number(m[1]), 0) !== names.length
  )
    throw Error();
  return names;
}

function rows(text, id) {
  const rows = [
    ...text.matchAll(/^test (.+) \.\.\. (ok|FAILED|ignored)(?:, .*?)?$/gm),
  ].map(([, name, status]) => [
    id(name),
    { ok: "passed", FAILED: "failed", ignored: "ignored" }[status],
  ]);
  const totals = [
    ...text.matchAll(
      /^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; 0 measured; \d+ filtered out; finished in [\d.]+s$/gm,
    ),
  ];
  if (
    !totals.length ||
    totals.some((m) => (m[1] === "FAILED") !== Number(m[3]) > 0) ||
    ["passed", "failed", "ignored"].some(
      (status, i) =>
        rows.filter((row) => row[1] === status).length !==
        totals.reduce((sum, m) => sum + Number(m[i + 2]), 0),
    )
  )
    throw Error();
  return rows;
}

const cargo = ["cargo", "test", "--offline", "--locked", "--all-features"];
export async function rustSuites(command) {
  const metadata = JSON.parse(
    await command([
      "cargo",
      "metadata",
      "--offline",
      "--locked",
      "--no-deps",
      "--format-version=1",
    ]),
  );
  const build = await command([
    ...cargo,
    "--workspace",
    "--no-run",
    "--message-format=json",
  ]);
  const events = build
    .trim()
    .split("\n")
    .map((s) => JSON.parse(s));
  if (events.at(-1)?.reason !== "build-finished" || !events.at(-1).success)
    throw Error();
  const suites = { service: [], api: [], sdk: [] };
  for (const pkg of metadata.packages) {
    const cwd = dirname(pkg.manifest_path);
    const root = relative(process.cwd(), cwd);
    const group = {
      "local-api": "api",
      service: "service",
      "desktop/src-tauri": "service",
    }[root];
    if (!group) throw Error();
    for (const target of pkg.targets) {
      if (!target.test) continue;
      const matches = events.filter(
        (e) =>
          e.package_id === pkg.id &&
          e.profile?.test &&
          e.target.src_path === target.src_path &&
          e.executable,
      );
      if (matches.length !== 1) throw Error();
      const commands = [[[matches[0].executable], target.kind[0]]];
      if (target.doctest)
        commands.push([[...cargo, "-p", pkg.name, "--doc", "--"], "doc"]);
      for (const [argv, kind] of commands) {
        const names = list(await command([...argv, "--list"], [0], cwd));
        const ignored = new Set(
          list(await command([...argv, "--list", "--ignored"], [0], cwd)),
        );
        const id = (name) => root + "/" + kind + "/" + target.name + "#" + name;
        const selected = { service: [], api: [], sdk: [] };
        for (const name of names) {
          const account =
            root === "service" &&
            target.name === "agents" &&
            accounts.has(name);
          const requiresSdk =
            root === "service" && sdk.has(target.name + "#" + name);
          if (ignored.has(name) !== (account || requiresSdk))
            throw Object.assign(Error(), {
              ignoreMismatch: id(name),
              ignored: ignored.has(name),
            });
          if (!account) selected[requiresSdk ? "sdk" : group].push(name);
        }
        for (const [key, tests] of Object.entries(selected)) {
          if (!tests.length) continue;
          suites[key].push({
            ids: tests.map(id),
            async run(runCommand) {
              if (key === "sdk" && !process.env.AGENT_GRAPH_QUALITY_SDK)
                throw Error();
              const args = [
                ...argv,
                "--format",
                "pretty",
                "--color",
                "never",
                "--test-threads",
                // The Commands target fingerprints thousands of files under
                // a five-second Watch deadline. Give it the worker to itself.
                key === "sdk" || target.name === "commands" ? "1" : "2",
                "--exact",
              ];
              if (key === "sdk") args.push("--ignored");
              const text = await runCommand([...args, ...tests], [0, 101], cwd);
              return rows(text, id);
            },
          });
        }
      }
    }
  }
  return suites;
}
