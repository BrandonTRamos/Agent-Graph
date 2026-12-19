// The delivery group checks the reviewed minimum. The runner independently
// discovers and requires every identity below in its owning group.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const minimum = JSON.parse(
  readFileSync(new URL("test-inventory.json", import.meta.url)),
);
function visual(name) {
  const rows = minimum.visual.filter((id) =>
    new RegExp("^webkit-v1/" + name + "@[a-f0-9]{64}$").test(id),
  );
  assert.equal(rows.length, 1, name);
  return "visual/" + rows[0];
}
const installedJourney =
  "installed/scripts/smoke.sh#production+ready+keyboard+save+reopen+reconnect+gate+conflict+connect+correction+mcp+disconnected+watch+replay+layout+notifications+review";
const scenarios = {
  A01: [
    "runs#no_clients_needed_for_completion_and_reconnect_only_replays_missed_events",
    "mcp#operate_and_observe_share_desktop_history_without_crossing_grants",
    installedJourney,
  ],
  A02: [
    installedJourney,
    visual("edit"),
    "mcp#competing_editors_preserve_the_running_route_and_watch_agrees_after_restart",
    "mcp#validation_requires_authoring_and_identifies_bad_references_without_writing",
    "decisions/fault/service-route",
  ],
  A03: [
    "github#implement::quick_test_failure_then_review_and_ci_fixes_recheck_each_commit",
    "repair#a_test_that_changes_head_cannot_release_a_candidate_for_review_or_delivery",
    "delivery/scripts/delivery.test.mjs#Run tests keeps delivery and desktop regressions independent of the offline image",
    "delivery/scripts/delivery.test.mjs#Rust units require complete nonempty service and API results before review",
    "repair#duplicate_exports_require_a_passing_rebuild_and_two_new_approvals",
    "sdk/service/test/github#implement::offline_repair_reviews_and_publishes_only_the_checked_fix",
    "sdk/service/test/github#implement::offline_unverifiable_candidate_stops_without_review_or_publication",
  ],
  A04: [
    "github#implement::delivery_takes_another_pass_after_ci_fails_then_merges_the_reviewed_commit",
    "github#delivery::issue_to_pr_retests_and_reviews_a_ci_fix_then_verifies_only_the_merge",
    "github#first_publication_observes_a_matching_pull_another_actor_opened",
    "github#publishes_exact_private_commit_and_recovers_one_pull_after_lost_reply",
    "github#delivery_requires_current_linux_success_without_branch_protection",
    "github#inspection_requires_named_checks_from_this_repositorys_actions",
    "github#merge_refuses_stale_unknown_pending_failed_and_unreviewed_revisions",
    "github#confirmed_merge_reports_the_merged_pull_state",
    "github#implement::delivery_fails_a_pass_whose_linux_check_was_skipped",
    "commands#sandbox_verifies_large_npm_trees_and_sweeps_only_after_merge",
  ],
  A05: [
    installedJourney,
    visual("reviews"),
    "reviews#overlapping_fresh_read_only_sessions_return_attributed_split_decision",
    "reviews#moving_candidate_during_review_blocks_approval_and_new_head_needs_fresh_sessions",
    "decisions/fault/service-stale",
  ],
  A06: [
    "github#implement::delivery_pauses_after_four_failed_passes_and_publishes_only_approved_commits",
    "desktop/desktop/test/presentation.test.ts#the delivery Workflow is one column and one return rail",
    visual("edit"),
    "composition#inline_loop_repeats_by_route_and_fallback_then_later_steps_read_the_final_pass",
    "composition#inline_loop_limit_pauses_for_extension_fails_or_takes_its_fallback",
    "composition#a_body_result_uses_its_typed_fallback_when_the_pass_skips_the_step",
  ],
  A07: [
    "commands#boundaries::a_valid_mcp_override_cannot_supply_merge_authority",
    visual("gate"),
    "approvals#approval_tracks_execution_across_file_edits_and_uses_only_the_reviewed_snapshot",
    "composition#a_body_gate_asks_on_every_pass_under_one_execution_review",
    "mcp#only_override_can_adjust_a_paused_attempt_within_the_frozen_graph",
    "legacy#unfinished_stored_runs_that_call_workflows_fail_on_load_and_keep_their_evidence",
    "projects#legacy_session_expiry_requires_unique_ownership_and_an_old_enough_directory",
  ],
  A08: [
    "commands#full_verification_needs_human_approval_and_fails_without_the_image",
    "delivery/scripts/feature-tests.test.mjs#Full verification alone pins every reviewed group and inventory digest",
    "commands#boundaries::concurrent_projects_keep_distinct_sdks_git_and_cancelled_work",
    "commands#boundaries::only_verified_outputs_are_disposable_after_merge",
    "decisions/fault/boundary-classification",
    "approvals#independent_grants_scope_reads_controls_and_decisions_to_a_workflow",
    "mcp#combined_grants_cannot_remove_skip_or_satisfy_human_decisions",
    "commands#developer_compiles_tests_and_commits_privately_with_no_network_or_delivery_secrets",
    "agents#readiness_separates_installation_account_and_exact_model_efforts",
    "agents#tools_only_touch_private_workspace_and_resume_is_explicit",
    "agents#claude_controls",
    "agents#agy_controls",
  ],
  A09: [
    "recovery#gated_correction_survives_crash_and_preserves_completed_attempts",
    "recovery#safe_network_backoff_and_rate_limit_reset_survive_pause_and_reboot",
    "recovery#lost_write_response_reuses_confirmed_result_even_after_second_crash",
    "scripts#restart_after_accepted_write_only_checks_status_and_pauses_on_wrong_revision",
    "github#interrupted_create_reconciles_after_restart_and_updates_same_issue",
    "decisions/fault/service-duplicate",
  ],
  A10: [
    "stress/stress/v1/fixed",
    "stress/stress/v1/generated",
    "agents#writers::restart_retains_interrupted_writer_and_retries_only_unfinished_work",
    "runs#parallel::cap_and_join_survive_restarts_and_reverse_completion",
    "runs#parallel::each_item_waits_for_its_exact_milestone",
  ],
  A11: [
    "triggers#incoming_triggers_obey_every_policy_while_a_matching_run_awaits_approval",
    "github#repository_trigger_obeys_every_policy_while_a_matching_run_awaits_approval",
  ],
  A12: [
    "commands#boundaries::split_secrets_stay_out_of_watch_repair_and_mcp_history",
    "desktop/desktop/test/evidence.test.ts#Replay drops withdrawn history while retaining public siblings and masking nested evidence",
    "decisions/fault/boundary-visibility",
    "benchmark/scripts/smoke.sh --benchmark#startup+idle+pan+zoom+input+redraw+cycles+replay",
    visual("large"),
    visual("failure"),
    visual("replay"),
    "desktop/desktop/test/frames.test.ts#each seek derives Replay's passes from its own event",
    installedJourney,
  ],
  A13: [
    "desktop/desktop/test/effects.test.ts#notifications withdraw revoked Attempts and mask nested requests before display and native delivery",
    "github#a_rate_limited_write_waits_for_reset_and_renews_the_gate",
    "github#github_read_pauses_for_sign_in_then_observes_server_reset",
    "recovery#offline_linux_notifications_use_saved_preferences_and_fixed_text",
  ],
};

for (let number = 1; number <= 13; number++) {
  const scenario = "A" + String(number).padStart(2, "0");
  test(scenario + " requires pinned offline checks", () => {
    assert.ok(scenarios[scenario]?.length);
    for (const row of scenarios[scenario]) {
      const slash = row.indexOf("/");
      const [group, id] =
        slash < 0
          ? ["service", "service/test/" + row]
          : [row.slice(0, slash), row.slice(slash + 1)];
      assert.equal(minimum[group].filter((name) => name === id).length, 1, row);
    }
  });
}
