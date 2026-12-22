import assert from "node:assert/strict";
import test from "node:test";
import { approvalWords, changeWords } from "../src/approvalWords.ts";
import type { Run } from "../src/service";
import { Recorder } from "./runs.ts";

type Authorization = NonNullable<Run["authorization"]>;
type Pending = NonNullable<Authorization["pending"]>;

const steps = [
  { id: "prepare", waitSeconds: 1 },
  {
    id: "fix",
    name: "Fix and review",
    loop: {
      steps: [
        {
          id: "implement",
          name: "Implement fix",
          agent: { provider: "codex", model: "gpt-6.3-astra", effort: "high" },
          profile: "fullAccess",
        },
      ],
    },
  },
  { id: "publish", name: "Publish", approval: "Publish the build" },
];

function paused(
  pending: Partial<Pending>,
  trust: Authorization["trust"] = "onChange",
) {
  const { run } = new Recorder(7, "Ship export retry fix", {
    definition: { name: "Issue to PR", steps } as never,
  });
  run.status = "paused";
  run.authorization = {
    revision: "a".repeat(64),
    trust,
    pending: {
      id: "7-1",
      kind: "start",
      stepId: "prepare",
      detail: "",
      changes: [],
      ...pending,
    },
  };
  return run;
}
const firstRevision = [{ path: "", after: { definition: {}, files: {} } }];
const model = {
  path: "/definition/steps/1/loop/steps/0/agent/model",
  before: "gpt-5",
  after: "gpt-6.3-astra",
};

test("approving a start states what this Trust Level remembers", () => {
  const once = approvalWords(paused({ changes: [model] }))!;
  assert.equal(once.question, "Approve this change?");
  assert.equal(
    once.approving,
    "Starts the Run and lets this exact revision run again without asking to start.",
  );
  const always = approvalWords(paused({ changes: [model] }, "everyRun"))!;
  assert.equal(
    always.approving,
    "Starts this Run only. The next Run will ask again.",
  );
  for (const words of [once, always]) {
    assert.equal(words.rejecting, "Stops the Run before the Step starts.");
    assert.equal(words.approve, "Approve and start");
    assert.equal(words.reject, "Reject and stop");
  }
});

test("a first revision and an unchanged one are explained", () => {
  const first = approvalWords(paused({ changes: firstRevision }))!;
  assert.equal(first.question, "Approve this Workflow?");
  assert.match(first.explanation!, /first revision/);
  const same = approvalWords(paused({ changes: [] }, "everyRun"))!;
  assert.equal(same.question, "Start this Run?");
  assert.match(same.explanation!, /Nothing has changed/);
  assert.equal(
    approvalWords(paused({ changes: [model] }))!.explanation,
    undefined,
  );
});

test("a gate names its Step and covers only this Attempt", () => {
  const words = approvalWords(
    paused({ kind: "gate", stepId: "publish", detail: "Publish the build" }),
  )!;
  assert.equal(words.question, "Let Publish proceed?");
  assert.equal(
    words.approving,
    "Lets this Attempt proceed with the requested action.",
  );
  assert.equal(words.approve, "Approve and continue");
  assert.equal(words.rejecting, "Stops the Run before the Step starts.");
});

test("Full access says how far it reaches", () => {
  const run = approvalWords(paused({ kind: "fullAccess", stepId: "publish" }))!;
  assert.equal(run.question, "Allow Full access for Publish?");
  assert.equal(
    run.approving,
    "Lets all Full access Steps in this Run reach files and credentials outside Workflow controls. Steps inside a Loop ask on every pass unless you remember this decision.",
  );
  assert.equal(run.approve, "Allow Full access");
  // The service grants a Loop pass only its own Full access.
  const pass = approvalWords(
    paused({
      kind: "fullAccess",
      stepId: "fix",
      call: {
        stepId: "implement",
        iteration: 2,
        inputs: undefined,
        trust: "onChange",
        revision: "a".repeat(64),
      },
    }),
  )!;
  assert.equal(pass.question, "Allow Full access for Implement fix?");
  assert.equal(
    pass.approving,
    "Lets Full access Steps in pass 2 of Fix and review reach files and credentials outside Workflow controls. Later passes ask again unless you remember this decision.",
  );
});

test("a gate on a Full access Step leaves that decision open", () => {
  const words = approvalWords(
    paused({
      kind: "gate",
      stepId: "fix",
      detail: "Edit the code",
      call: {
        stepId: "implement",
        iteration: 1,
        inputs: undefined,
        trust: "trusted",
        revision: "a".repeat(64),
      },
    }),
  )!;
  assert.equal(
    words.approving,
    "Lets this Attempt proceed with the requested action. Full access is a separate decision.",
  );
});

test("a change names the Step and setting with exact values", () => {
  const change = (value: object) =>
    changeWords(paused({ changes: [value as never] }))[0];
  assert.deepEqual(change(model), {
    path: model.path,
    subject: "Implement fix, model",
    before: "gpt-5",
    after: "gpt-6.3-astra",
  });
  const file = change({ path: "/files/prompts~1ship.md", before: "A" });
  assert.equal(file.subject, "prompts/ship.md");
  assert.equal(file.after, undefined);
  assert.equal(
    change({ path: "/definition/steps/3", before: { id: "old" } }).subject,
    "Old, Step removed",
  );
});

test("a change without plain wording keeps its path and exact values", () => {
  for (const path of [
    "/definition/steps/2/next/0/when/equals",
    "/definition/triggers/0/everySeconds",
    "/definition/steps/9/agent/model",
  ]) {
    const [words] = changeWords(
      paused({ changes: [{ path, before: false, after: null }] }),
    );
    assert.deepEqual(words, {
      path,
      subject: undefined,
      before: "false",
      after: "null",
    });
  }
});

test("a shifted Step list never credits one Step with another's change", () => {
  // Inserting a Step moves the rest, and the service compares by position.
  const words = changeWords(
    paused({
      changes: [
        { path: "/definition/steps/1/id", before: "publish", after: "fix" },
        { path: model.path, after: "gpt-6.3-astra" },
        { path: "/definition/steps/2", after: { id: "publish" } },
        {
          path: "/definition/steps/0/waitSeconds",
          before: 5,
          after: 1,
        },
      ],
    }),
  );
  assert.deepEqual(
    words.map((change) => change.subject),
    [undefined, undefined, undefined, "Prepare, wait in seconds"],
  );
});

test("credentials are masked in changes and Step names", () => {
  const run = paused({
    changes: [{ ...model, after: "ghp_abcdefghijklmnop" }],
  });
  assert.equal(changeWords(run)[0].after, "[Redacted]");
  // A Step the snapshot withholds is neither named nor compared.
  const step = run.snapshot!.definition.steps![1].loop!.steps[0];
  Object.assign(step, { visibility: "restricted" });
  assert.deepEqual(changeWords(run)[0], {
    path: model.path,
    subject: "A restricted Step",
    before: "Restricted",
    after: "Restricted",
  });
  run.snapshot = { visibility: "restricted", ...run.snapshot } as never;
  assert.equal(changeWords(run)[0].subject, undefined);
});
