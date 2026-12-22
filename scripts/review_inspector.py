"""Combined and individual review views on the installed desktop Watch interface."""
import asyncio
import json
from keyboard import exercise_tabs


async def exercise_reviews(app, ws, runs, seq):
    from monitor import run, step, event
    app.click("Dashboard")
    review = step("assess", "running")
    run_id = 192
    runs.insert(0, run(run_id, "Relay", "Independent reviews", "running", [review]))
    secret = "NEVER_REVIEW_THIS"
    session = dict(id="review-session", turn="turn1", provider="codex", model="fixture", effort="high",
                   actions=["reply", "interrupt"], request="Which tenant?", apiKey=secret)
    path = [dict(file="review.workflow.json", stepId="evaluate", iteration=1, attempt=1)]
    base, head = "a" * 40, "e862f10" + "b" * 33
    rows = [dict(id="Codex", provider="codex", model="fixture", effort="high", area="Data isolation"),
            dict(id="Claude Code", provider="claude", model="fixture", effort="high", area="Concurrency")]

    def item(kind, **fields):
        nonlocal seq
        seq += 1
        # The service sends these events without a message of their own.
        return event(seq, "assess", None, kind=kind, runId=run_id, callPath=path, **fields)

    async def send(events):
        await ws.send(json.dumps(dict(cursor=seq, runs=runs, events=events)))

    await send([item("reviewStarted", data=dict(repository="test/demo", base=base, head=head,
                                                reviewers=rows, strategy="specialized", diff="+insertOrGet(key)")),
                item("reviewerStarted", reviewerIndex=0, data=dict(prompt="Check tenant boundaries")),
                item("reviewerStarted", reviewerIndex=1, data=dict(prompt="Check for races")),
                item("agentMessage", reviewerIndex=0, data=dict(text="Tracing the export key")),
                item("agentMessage", reviewerIndex=1, data=dict(text="Auditing concurrent requests")),
                item("agentMessage", reviewerIndex=0, visibility="restricted", data=dict(text=secret)),
                item("agentMessage", reviewerIndex=0, data=dict(visibility="restricted", text=secret)),
                item("sessionWaiting", reviewerIndex=0, data=session)])
    await asyncio.to_thread(app.expect, "Independent reviews")
    app.click("Independent reviews")
    app.expect("Parallel review")
    names = app.names(".review-card")
    assert names[0].startswith("Codex Running › Data isolation · codex"), names
    assert names[1].startswith("Claude Code Running › Concurrency · claude"), names
    app.expect("Parallel review", "e862f10", "Unanimous", "0/2 verdicts", "Which tenant?",
               "Auditing concurrent requests", "Data isolation", "Concurrency")
    app.click_xpath("//button[@class='review-card' and .//strong='Codex']")
    app.expect("Codex review", "Data isolation", "Reviewer started", "Tracing the export key",
               "Waiting for a response", "Unanimous", "0/2 verdicts")
    assert "Auditing concurrent requests" not in app.text()
    # Labels and sentences, never event names or JSON, until asked for.
    for raw in ["reviewerStarted", "agentMessage", "sessionWaiting", '"text"', "Check tenant boundaries"]:
        assert raw not in app.text(), app.text()
    # The reviewer's tabs replace the Step's.
    assert app.evaluate("return document.querySelectorAll('aside [role=tablist]').length") == 1
    exercise_tabs(app, "aside", ["Activity", "Findings", "Changes", "Details"])
    raw = "//article[contains(.,'%s')]//button[normalize-space(.)='Raw JSON']"
    app.click_xpath(raw % "Tracing the export key")
    app.expect('"text": "Tracing the export key"')
    app.click_xpath(raw % "Reviewer started")
    app.expect('"prompt": "Check tenant boundaries"')
    app.click_xpath(raw % "Waiting for a response")
    app.expect('"apiKey": "[Redacted]"')
    app.expect("Which tenant?", "Reply", "Interrupt")
    app.click("Findings")
    app.expect("Verdict pending.")
    app.click("Changes")
    app.expect("+insertOrGet(key)", "test/demo", "e862f10")
    app.click("Details")
    app.legible()
    app.expect("Check tenant boundaries", "review-session", "Read-only", "linux-01", "assess")
    assert secret not in app.evaluate("return document.documentElement.outerHTML")
    app.click("Both reviews")
    await send([item("reviewerFinished", reviewerIndex=1, data=dict(report=dict(
        reviewer="Claude Code", verdict="approve", findings=[], rationale="Unique constraint", head=head, base=base)))])
    await asyncio.to_thread(app.expect, "1/2 verdicts", "Approved", "Unique constraint")
    app.click_xpath("//button[@class='review-card' and .//strong='Claude Code']")
    app.expect("Auditing concurrent requests")
    app.click("Findings")
    app.expect("Approved", "Unique constraint", "No findings.")
    app.click("Both reviews")
    finding = dict(location="export.ts:42", severity="high", evidence="Missing user ID")
    await send([item("reviewerFinished", reviewerIndex=0, data=dict(report=dict(
        reviewer="Codex", verdict="requestChanges", findings=[finding], rationale="Scope the key", head=head, base=base))),
        item("reviewFinished", result=dict(verdict="requestChanges", rationale="Both approvals required"))])
    await asyncio.to_thread(app.expect, "2/2 verdicts", "Changes requested", "Both approvals required")
    app.click_xpath("//button[@class='review-card' and .//strong='Codex']")
    app.click("Findings")
    app.legible()
    app.expect("Changes requested", "Scope the key", "High", "export.ts:42", "Missing user ID")
    app.click("Both reviews")
    app.click("Replay")
    app.click("Previous event")
    app.click("Previous event")
    app.expect("1/2 verdicts", "Unique constraint")
    assert "Missing user ID" not in app.text() and "Scope the key" not in app.text()
    assert "Both approvals required" not in app.text()
    app.click_xpath("//button[@class='review-card' and .//strong='Codex']")
    app.click("Findings")
    app.expect("Verdict pending.")
    app.click("Details")
    app.expect("Check tenant boundaries")
    app.click("Activity")
    app.expect("Tracing the export key")
    assert "Missing user ID" not in app.text() and "Scope the key" not in app.text()
    assert not app.evaluate("return !!document.querySelector('section[aria-label=\"Agent Session\"]')")
    app.click("Live")
    app.expect("2/2 verdicts", "Scope the key")

    # A retry inside a Loop pass keeps the Loop's Attempt and one report.
    app.click("Dashboard")
    run_id = 193
    runs.insert(0, run(run_id, "Relay", "Recover review", "running", [step("assess", "running")]))
    report = dict(reviewer="Claude Code", verdict="approve", findings=[], rationale="Retained assessment",
                  head=head, base=base)
    assignment = dict(repository="test/demo", base=base, head=head, reviewers=rows,
                      strategy="specialized", diff="+insertOrGet(key)")
    await send([item("reviewStarted", data=assignment),
                item("reviewerFinished", reviewerIndex=1, data=dict(report=report)),
                item("reviewerFinished", reviewerIndex=0, data=dict(error="Invalid report")),
                item("reviewFinished"),
                item("retryScheduled", recovery=dict(category="invalidOutput",
                     nextAction="Request a corrected result", retryAt=1797500400000))])
    await asyncio.to_thread(app.expect, "Recover review")
    app.click("Recover review")
    app.expect("1/2 verdicts", "Pending", "Invalid report", "Request a corrected result", "Retry scheduled for")
    assert "Retry to recover" not in app.text()
    app.click_xpath("//button[@class='review-card' and .//strong='Codex']")
    app.click("Findings")
    app.expect("The report failed", "Invalid report")
    app.click("Both reviews")
    path = [dict(path[0], attempt=2)]
    await send([item("reviewStarted", data=dict(assignment, reviewers=[rows[0], dict(rows[1], report=report)])),
                item("reviewerStarted", reviewerIndex=0, data=dict(prompt="Correct the report")),
                item("agentMessage", reviewerIndex=0, data=dict(text="Checking again"))])
    # A round a reader opened stays open when the next one starts.
    await asyncio.to_thread(app.expect, "Review history", "1/2 verdicts", "Invalid report")

    def choose_round(number):
        app.call(app.element(f"//aside//option[starts-with(normalize-space(.),'Round {number}')]") + "/click", {})

    choose_round(2)
    app.expect("1/2 verdicts", "Checking again", "Retained assessment")
    assert "Invalid report" not in app.text()
    # The earlier round stays open to inspection, for one reviewer too.
    app.click_xpath("//button[@class='review-card' and .//strong='Codex']")
    app.expect("Checking again")
    choose_round(1)
    app.click("Findings")
    app.expect("Codex review", "No verdict", "The report failed", "Invalid report")
    app.click("Both reviews")
    app.expect("Invalid report", "Retry scheduled for")
    app.click("Replay")
    for _ in range(3):
        app.click("Previous event")
    app.expect("1/2 verdicts", "Pending", "Invalid report", "Retry scheduled for")
    assert "Checking again" not in app.text()
    print("Journey review", flush=True)
