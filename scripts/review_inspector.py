"""Combined and individual review views on the installed desktop Watch interface."""
import asyncio
import json


async def exercise_reviews(app, ws, runs, seq):
    from monitor import run, step, event
    app.click("Dashboard")
    review = step("assess", "running")
    runs.append(run(191, "Relay", "Independent reviews", "running", [review]))
    path = [dict(file="review.workflow.json", stepId="evaluate", iteration=1, attempt=1)]
    base, head = "a" * 40, "e862f10" + "b" * 33
    rows = [dict(id="Codex", provider="codex", model="fixture", effort="high", area="Data isolation"),
            dict(id="Claude Code", provider="claude", model="fixture", effort="high", area="Concurrency")]

    def item(kind, **fields):
        nonlocal seq
        seq += 1
        return event(seq, "assess", kind, kind=kind, runId=191, callPath=path, **fields)

    async def send(events):
        await ws.send(json.dumps(dict(cursor=seq, runs=runs, events=events)))

    await send([item("reviewStarted", data=dict(repository="test/demo", base=base, head=head,
                                                reviewers=rows, strategy="specialized", diff="+insertOrGet(key)")),
                item("reviewerStarted", reviewerIndex=0, data=dict(prompt="Check tenant boundaries")),
                item("reviewerStarted", reviewerIndex=1, data=dict(prompt="Check for races")),
                item("agentMessage", reviewerIndex=0, data=dict(text="Tracing the export key")),
                item("agentMessage", reviewerIndex=1, data=dict(text="Auditing concurrent requests"))])
    await asyncio.to_thread(app.expect, "Independent reviews")
    app.click("Independent reviews")
    app.expect("Parallel review", "e862f10", "Unanimous", "0/2 verdicts", "Tracing the export key",
               "Auditing concurrent requests", "Data isolation", "Concurrency")
    app.click("Inspect Codex")
    app.expect("Tracing the export key")
    assert "Auditing concurrent requests" not in app.text()
    app.click("Prompt")
    app.expect("Check tenant boundaries")
    app.click("Diff")
    app.expect("+insertOrGet(key)")
    app.click("Both reviews")
    await send([item("reviewerFinished", reviewerIndex=1, data=dict(report=dict(
        reviewer="Claude Code", verdict="approve", findings=[], rationale="Unique constraint", head=head, base=base)))])
    await asyncio.to_thread(app.expect, "1/2 verdicts", "Approved", "Unique constraint")
    app.click("Inspect Claude Code")
    app.expect("Auditing concurrent requests")
    app.click("Findings")
    app.expect("Unique constraint")
    app.click("Both reviews")
    finding = dict(location="export.ts:42", severity="high", evidence="Missing user ID")
    await send([item("reviewerFinished", reviewerIndex=0, data=dict(report=dict(
        reviewer="Codex", verdict="requestChanges", findings=[finding], rationale="Scope the key", head=head, base=base))),
        item("reviewFinished", result=dict(verdict="requestChanges", rationale="Both approvals required"))])
    await asyncio.to_thread(app.expect, "2/2 verdicts", "Changes requested", "Both approvals required")
    app.click("Inspect Codex")
    app.click("Findings")
    app.expect("export.ts:42", "Missing user ID", "high")
    app.click("Both reviews")
    app.click("Replay")
    app.click("Previous event")
    app.click("Previous event")
    app.expect("1/2 verdicts", "Unique constraint")
    assert "Missing user ID" not in app.text() and "Scope the key" not in app.text()
    assert "Both approvals required" not in app.text()
    app.click("Live")
    app.expect("2/2 verdicts", "Scope the key")
