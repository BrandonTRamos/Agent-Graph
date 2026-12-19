"""Drive the debug service exclusively through private desktop IPC and the recovery adapter."""
import asyncio
from contextlib import asynccontextmanager, suppress
import ctypes
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import websockets


def check(condition, name):
    global checks
    checks += 1
    if not condition:
        failures.append(name)


async def together(*commands):
    ready = asyncio.Barrier(len(commands))

    async def send(data):
        async with connection() as ws:
            await ready.wait()
            await ws.send(json.dumps(data))
            await ready.wait()
            return json.loads(await ws.recv())

    return await asyncio.gather(*(send(data) for data in commands))


def unique(replies, field):
    winners = [r for r in replies if field in r]
    check(len(winners) == 1 and sum('error' in r for r in replies) == 1, 'contested ' + field)
    return winners[0]


def states(frame, run):
    return [b['status'] for b in by_id(frame, run)['steps'][0]['parallel']['branches']]


async def race(at, order, victim):
    global cursor
    trace = ['writers']
    async with connection() as slow:
        await slow.send(json.dumps(dict(op='watch', after=cursor)))
        initial = json.loads(await slow.recv())
        check(initial['cursor'] == cursor and not initial['events'], 'initial watch')
        ids = await together(*(dict(op='startWorkflow', source=sources[name], inputs={}) for name in ['left','right']))
        ids = [r['run']['id'] for r in ids]
        if victim:
            ids.reverse()
        held = [await receive(), await receive()]
        check({req['runId'] for req, _ in held} == set(ids), 'writers')
        check(all(req['action'] == 'execute' for req, _ in held), 'execute')
        pending = {req['runId']: writer for req, writer in held}
        measure()
        check(len({req['key'] for req, _ in held}) == 2, 'write keys')
        for operation in order:
            trace.append(operation)
            if operation == 'queue':
                first = await start('queue')
                queued = (await request(op='startWorkflow', source=sources['queue'], inputs={}))['request']
                check(queued['status'] == 'queued', 'overlap')
            elif operation == 'approve':
                gate = await start('gate')
                run = by_id(await request(op='watch', after=cursor), gate)
                decision = run['authorization']['pending']['id']
                replies = await together(*(dict(op='decide', id=gate, decision=decision,
                                                 approve=True, reason=who) for who in ['Alice', 'Bob']))
                winner = unique(replies, 'run')
                check(winner['run']['status'] == 'succeeded', 'independent progress')
            elif operation == 'edit':
                source = sources['edit']
                before = await request(op='loadWorkflow', source=source)
                replies = await together(*(dict(op='saveWorkflow', source=source, revision=before['revision'],
                    definition=dict(before['definition'], name=who + str(at))) for who in ['Alice', 'Bob']))
                saved = unique(replies, 'revision')
                check(await request(op='loadWorkflow', source=source) == saved, 'stale edit')
            else:
                batch = await start('batch')
                retry = await start('retry')
        snapshot = await request(op='watch', after=cursor)
        overlap = sum(r['status'] == 'running' for r in snapshot['runs'])
        measure()
        check(states(snapshot, batch) == ['running', 'running', 'ready'], 'cap')
        check(by_id(snapshot, retry)['retryAt'] == at + 1000, 'delay')
        cancel = asyncio.create_task(request(op='cancel', id=ids[0]))
        while True:
            frame = await request(op='watch', after=initial['cursor'])
            if by_id(frame, ids[0])['status'] == 'cancelled':
                break
        check(not cancel.done(), 'cancellation barrier')
        trace.extend(['cancel-right' if victim else 'cancel-left', 'late-ack'])
        await acknowledge(pending[ids[0]], 7)
        result = (await cancel)['run']
        check(result['status'] == 'cancelled', 'cancel')
        fast = await request(op='watch', after=initial['cursor'])
        events = []
        ordered = True
        cursor = initial['cursor']
        while cursor < fast['cursor']:
            update = json.loads(await slow.recv())
            ordered = ordered and update['events'] and update['events'][-1]['seq'] == update['cursor'] > cursor
            events.extend(update['events'])
            cursor = update['cursor']
        check(ordered, 'slow cursor')
        trace.append('drain')
        check(events == fast['events'] and update['runs'] == fast['runs'], 'slow watch')
        check(by_id(fast, ids[0]) == result, 'late completion')
        cursor = fast['cursor']
    await settle()
    stop()
    pending[ids[1]].close()
    trace.append('restart')
    launch(at + 1000)
    verify, writer = await receive()
    key = next(req['key'] for req, _ in held if req['runId'] == ids[1])
    check((verify['action'], verify['key']) == ('verify', key), 'duplicate effect')
    trace.append('verify')
    await acknowledge(writer, 42)
    while True:
        resumed = await request(op='watch', after=cursor)
        started = [e for e in resumed['events'] if e.get('request', {}).get('id') == queued['id']
                   and e['request']['status'] == 'started']
        if started and by_id(resumed, ids[1])['status'] == 'succeeded':
            break
    finished = [e['seq'] for e in resumed['events'] if e.get('runId') == first and e['kind'] == 'succeeded']
    check(len(finished) == 1 and finished[0] < started[0]['seq'], 'queue predecessor')
    check(by_id(resumed, first)['status'] == 'succeeded', 'queue order')
    check(states(resumed, batch) == ['running', 'succeeded', 'running'], 'refill')
    await settle()
    stop()
    trace.append('restart')
    launch(at + 3000)
    final = await request(op='watch', after=cursor)
    history = await request(op='watch', after=0)
    check(history['events'][cursor:] == final['events'] and history['runs'] == final['runs'], 'reconnect')
    check(final['events'][:len(resumed['events'])] == resumed['events'], 'prefix')
    check(by_id(final, ids[0]) == result, 'cancellation persisted')
    check(by_id(final, ids[1])['steps'][0]['attempts'][0]['outputs'] == {'id': 42}, 'recovery')
    current = [r for r in final['runs'] if r['id'] >= min(ids)]
    check(len(current) == 7 and all(r['status'] == 'succeeded' for r in current
                                    if r['id'] != ids[0]), 'completion')
    check(states(final, batch) == ['succeeded'] * 3, 'join')
    check([e['branchId'] for e in final['events'] if e['kind'] == 'branchStepStarted'] ==
          ['last'], 'admission')
    attempts = by_id(final, retry)['steps'][0]['attempts']
    check([a['number'] for a in attempts] == [1, 2] and attempts[1]['recovery']['fallback'] == 'stop',
          'retry limit')
    events = fast['events'] + final['events']
    check([e['seq'] for e in events] == list(range(initial['cursor'] + 1, final['cursor'] + 1)), 'ordering')
    check(len([e for e in events if e.get('request', {}).get('id') == queued['id']
               and e['request']['status'] == 'started']) == 1, 'dequeue once')
    check([e['branchId'] for e in events if e['kind'] == 'branchSucceeded'] == ['fast', 'last', 'slow'], 'branches')
    check(inbox.empty(), 'extra write')
    check(sum(e['kind'] == 'started' for e in events) == 7, 'run count')
    check(sum(e['kind'] == 'approved' for e in events) == 1, 'approval count')
    check(sum(e['kind'] == 'retryScheduled' for e in events) == 1, 'retry count')
    check(sum(e['kind'] == 'writeConfirmed' for e in events) == 1, 'verification count')
    cancelled = [e['kind'] for e in events if e.get('runId') == ids[0]]
    check(cancelled[-1] == 'cancelled' and 'succeeded' not in cancelled, 'cancel history')
    trace.append('reconnect')
    cursor = final['cursor']
    return dict(trace=trace, overlap=overlap, writers=len(held), events=len(events),
                branches=states(snapshot, batch).count('running'), slowEvents=len(fast['events']))


@asynccontextmanager
async def connection():
    ws = await websockets.unix_connect(str(root / 'state/agent-graph/control.sock'), max_size=8 << 20,
                                       max_queue=1, close_timeout=1)
    try:
        yield ws
    finally:
        with suppress(websockets.exceptions.ConnectionClosed):
            await ws.close()


async def request(**data):
    async with connection() as ws:
        await ws.send(json.dumps(data))
        return json.loads(await ws.recv())


def by_id(frame, run):
    return next(r for r in frame['runs'] if r['id'] == run)


async def start(name):
    reply = await request(op='startWorkflow', source=sources[name], inputs={})
    return reply['run']['id']


async def accept(reader, writer):
    await inbox.put((json.loads(await reader.readline()), writer))


async def receive():
    return await asyncio.wait_for(inbox.get(), 5)


async def acknowledge(writer, value):
    writer.write(json.dumps(dict(outputs=dict(id=value))).encode())
    await writer.drain()
    writer.close()
    await writer.wait_closed()


def launch(at):
    global service
    service = subprocess.Popen([root / 'agent-graph-service'], env={
        **private, 'AGENT_GRAPH_TEST_ADAPTER': str(root / 'remote'),
        'AGENT_GRAPH_TEST_KIND': 'write', 'AGENT_GRAPH_TEST_NOW_MS': str(at),
        'TOKIO_WORKER_THREADS': '4', 'MALLOC_ARENA_MAX': '2',
    }, stdout=subprocess.PIPE)
    if not service.stdout.readline().startswith(b'Ready'):
        raise RuntimeError('startup')


def stop():
    global service
    if service is not None:
        if service.poll() is not None:
            service = None
            raise RuntimeError('premature service exit')
        service.kill()
        service.wait()
        service.stdout.close()
        service = None


empty = dict(type='object', properties={})
number = dict(type='object', properties=dict(id=dict(type='integer')), required=['id'])


async def save(name, project, steps, **fields):
    source = sources[name] = dict(project=str(root / project), file=name + '.workflow.json')
    definition = dict(version=1, name=name, inputs=empty, steps=steps, **fields)
    saved = await request(op='saveWorkflow', source=source, definition=definition)
    check('revision' in saved, 'save')
    reply = await request(op='setTrust', source=source, trust='trusted')
    check(reply.get('trust') == 'trusted', 'trust')


async def setup():
    for project in ['left', 'right']:
        path = root / project
        path.mkdir()
        for args in [['init', '-qb', 'main', '--template='],
                     ['-c', 'user.name=Stress', '-c', 'user.email=test@example.org',
                      'commit', '-qm', 'base', '--allow-empty']]:
            subprocess.run(['git', *args], cwd=path, env=private, check=True)
        registered = await request(op='registerProject', path=str(path))
        check('project' in registered, 'register')
        await save(project, project, [dict(id='external', result={}, prompt=project, outputs=number)])

    step = dict(id='work', outputs=empty, result={})
    await save('gate', 'left', [dict(step, approval='Proceed?')])
    await save('queue', 'right', [dict(step, waitSeconds=1)], overlap=dict(policy='queue'))
    await save('edit', 'left', [step])
    recovery = dict(invalidOutput=dict(maxRetries=1, delaySeconds=1, fallback='stop'))
    await save('retry', 'left', [dict(step, outputs=number, recovery=recovery), dict(step, id='stop')])
    branches = [dict(id=name, steps=[dict(step, waitSeconds=seconds)])
                for name, seconds in [('slow', 3), ('fast', 1), ('last', 1)]]
    row = dict(type='object', properties=dict(id=dict(type='string'), outputs=dict(type='object')),
               required=['id', 'outputs'])
    outputs = dict(type='object', properties=dict(results=dict(type='array', items=row)), required=['results'])
    await save('batch', 'right', [dict(id='batch', parallel=dict(concurrency=2, branches=branches), outputs=outputs)])


def children(pid):
    found = set()
    for task in Path(f'/proc/{pid}/task').iterdir():
        with suppress(FileNotFoundError):  # A transient helper thread can exit mid-sample.
            found.update(map(int, (task / 'children').read_text().split()))
    return found


def measure():
    proc = Path(f'/proc/{service.pid}')
    rss = int((proc / 'statm').read_text().split()[1]) * os.sysconf('SC_PAGE_SIZE')
    fds = len(list((proc / 'fd').iterdir()))
    processes = len(children('self') | children(service.pid))
    # The two installed binaries are immutable inputs. Count the SQLite history
    # and its journals separately from all other disposable fixture data.
    scratch = history = workspaces = 0
    for path in root.rglob('*'):
        if path in (root / 'agent-graph', root / 'agent-graph-service'):
            continue
        with suppress(FileNotFoundError):
            size = path.lstat().st_size
            if path.parent == root / 'state/agent-graph' and path.name.startswith('state.sqlite'):
                history += size
            elif path.is_relative_to(root / 'state/agent-graph/workspaces'):
                workspaces += size
            else:
                scratch += size
    sample = dict(rss=rss, fds=fds, processes=processes, scratch=scratch, history=history, workspaces=workspaces)
    for key, value in sample.items():
        peak[key] = max(peak.get(key, 0), value)
    return sample


async def settle():
    # Wait for closed clients and any helpers to drain. Sample repeatedly,
    # including across repeated churn without a service restart.
    previous = None
    async with asyncio.timeout(3):
        while True:
            sample = measure()
            if sample['processes'] == 1 and sample['fds'] == previous:
                return sample
            previous = sample['fds']
            await asyncio.sleep(0.025)


async def churn():
    starts = await together(*(dict(op='start', seconds=10) for _ in range(6)))
    ids = {s['run']['id'] for s in starts}
    live = await request(op='watch', after=cursor)
    count = sum(r['status'] == 'running' and r['id'] in ids for r in live['runs'])
    measure()
    done = await together(*(dict(op='cancel', id=i) for i in sorted(ids)))
    check(all(r['run']['status'] == 'cancelled' for r in done), 'churn cancellation')
    return count


def schedule(seed, index):
    order = ['queue', 'approve', 'edit', 'parallel']
    if seed == 'fixed':
        return order, False
    def rank(key):
        return hashlib.sha256(f'{seed}/{index}/{key}'.encode()).digest()
    # Rotate the first checkpoint to guarantee distinct generated schedules.
    first = order.pop((int(seed[:2], 16) + index) % len(order))
    return [first, *sorted(order, key=rank)], bool(rank('victim')[0] % 2)


async def run(seed):
    global cursor
    server = await asyncio.start_unix_server(accept, root / 'remote')
    try:
        at = 1000
        launch(at)
        await setup()
        baseline = await settle()
        for index in range(3):
            started = time.monotonic()
            order, victim = schedule(seed, index)
            row = await race(at, order, victim)
            at += 3000
            before = await settle()
            row['waves'] = [await churn() for _ in range(3)]
            frame = await request(op='watch', after=cursor)
            check([e['seq'] for e in frame['events']] == list(range(cursor+1, cursor+37)), 'wave history')
            cursor = frame['cursor']
            row['settled'] = await settle()
            row['baseline'] = before
            row['durationMs'] = math.ceil((time.monotonic() - started) * 1000)
            cycles.append(row)
    finally:
        server.close()
        stop()
    orphaned = len(children('self'))
    check(orphaned == 0, 'orphan')
    check(inbox.empty(), 'adapter drained')
    check(peak['rss'] <= 128 << 20 and peak['fds'] <= 64 and peak['processes'] <= 16, 'peak resources')
    check(peak['scratch'] <= 2 << 20 and peak['history'] <= 4 << 20 and
          peak['workspaces'] <= 8 << 20, 'peak disk')
    for row in cycles:
        after = row['settled']
        for before in [baseline, row['baseline']]:
            check(after['fds'] <= before['fds'], 'descriptor growth')
            check(after['rss'] <= before['rss'] + (16 << 20), 'retained memory')
            check(after['scratch'] <= before['scratch'] + 4096, 'temporary growth')
    print(json.dumps(dict(seed=seed, baseline=baseline, peak=peak, cycles=cycles,
                          orphaned=orphaned, checks=checks, failures=failures)))
    return int(bool(failures))


if __name__ == '__main__':
    if not __debug__:
        sys.exit(78)
    if len(sys.argv) == 3:
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            shutil.copy(sys.executable, root / 'agent-graph')
            shutil.copy(sys.argv[1], root / 'agent-graph-service')
            sys.exit(subprocess.call([root / 'agent-graph', '-IB', __file__, sys.argv[2]]))
    root = Path(sys.executable).parent
    if Path(sys.executable).name != 'agent-graph':
        sys.exit(78)
    private = dict(HOME=str(root), XDG_STATE_HOME=str(root / 'state'), XDG_CONFIG_HOME=str(root / 'config'),
                   TMPDIR=str(root), PATH='/usr/bin:/bin', GIT_CONFIG_NOSYSTEM='1')
    # Adopt any orphaned descendants even if they change process group.
    if ctypes.CDLL(None).prctl(36, 1, 0, 0, 0) != 0:
        sys.exit(78)
    cursor, checks, peak, cycles, failures = 0, 0, {}, [], []
    service, inbox, sources = None, asyncio.Queue(), {}
    try:
        sys.exit(asyncio.run(asyncio.wait_for(run(sys.argv[1]), 45)))
    finally:
        stop()
