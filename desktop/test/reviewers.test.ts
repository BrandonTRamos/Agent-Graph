// The reviewer count and IDs the editor gives a Review Step. Run with
// `node --test desktop/test/*.test.ts`.
import assert from "node:assert/strict";
import test from "node:test";
import {
  fitReviewers,
  newReviewer,
  reviewerCount,
} from "../src/editor/reviewers.ts";

test("a new reviewer never reuses an ID", () => {
  const two = [newReviewer([])];
  two.push(newReviewer(two));
  const three = [...two, newReviewer(two)];
  assert.deepEqual(
    three.map((r) => r.id),
    ["codex", "claude", "agy"],
  );
  // Every provider in use: the ID still differs.
  const four = newReviewer(three);
  assert.equal(four.provider, "codex");
  assert.equal(four.id, "codex-2");
  // An ID taken by a renamed reviewer is skipped too.
  assert.equal(
    newReviewer([{ id: "codex", provider: "claude" }]).id,
    "codex-2",
  );
});

test("the decision rule sets how many reviewers run", () => {
  assert.equal(reviewerCount("unanimous"), 2);
  assert.equal(reviewerCount("specialized"), 2);
  assert.equal(reviewerCount("sequential"), 2);
  assert.equal(reviewerCount("adjudicated"), 3);
  assert.equal(reviewerCount("sequentialAdjudicated"), 3);
  const two = fitReviewers([], "unanimous");
  assert.equal(two.length, 2);
  const three = fitReviewers(two, "adjudicated");
  assert.equal(three.length, 3);
  assert.deepEqual(three.slice(0, 2), two, "existing reviewers are kept");
  assert.equal(new Set(three.map((r) => r.id)).size, 3);
  // The adjudicator goes when the rule no longer adjudicates.
  assert.deepEqual(fitReviewers(three, "sequential"), two);
});
