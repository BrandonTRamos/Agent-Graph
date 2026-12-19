#!/usr/bin/python3 -I
"""Public Command acceptance on a trusted checkout with disposable service state."""
import asyncio
import hashlib
from contextlib import asynccontextmanager, suppress
import json
import fcntl
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import uuid
import websockets


@asynccontextmanager
async def connection():
    ws = await websockets.unix_connect(str(state / 'control.sock'), max_size=8 << 20)
    try:
        yield ws
    finally:
        # The service closes a single-operation connection immediately after its reply.
        with suppress(websockets.exceptions.ConnectionClosed):
            await ws.close()


async def request(data):
    async with connection() as ws:
        await ws.send(json.dumps(data))
        return json.loads(await asyncio.wait_for(ws.recv(), 10))


async def start(argv, env=None):
    source = dict(file=uuid.uuid4().hex + '.workflow.json', project=str(repo))
    empty = dict(type='object', properties={})
    step = dict(id='test', profile='developer', command=dict(
        argv=argv, cwd='.', environment=env or {}, timeoutSeconds=1200,
        resolveEnvironment='AG_TEST_CONTEXT' in (env or {})))
    props = dict(stdout='string', stderr='string', exitCode='integer', durationMs='integer', timedOut='boolean')
    step['outputs'] = dict(type='object', properties={k: dict(type=v) for k, v in props.items()}, required=list(props))
    workflow = dict(version=1, name='Offline proof', inputs=empty, steps=[step])
    saved = await request(dict(op='saveWorkflow', source=source, definition=workflow))
    assert 'revision' in saved, saved
    run = (await request(dict(op='startWorkflow', source=source, inputs={})))['run']
    decision = run['authorization']['pending']
    reply = await request(dict(op='decide', id=run['id'], decision=decision['id'],
                               approve=True, reason='Disposable acceptance'))
    return reply['run']['id']


async def finished(run_id):
    async with connection() as ws:
        await ws.send(json.dumps(dict(op='watch', after=0)))
        async for frame in ws:
            for run in json.loads(frame)['runs']:
                if run['id'] == run_id and run.get('finishedAt'):
                    assert len(run['steps']) == 1
                    attempt = run['steps'][0]['attempts'][0]
                    assert 'outputs' in attempt, attempt
                    result = attempt['outputs']
                    print(run['status'], {**result, 'stdout': '\n'.join(
                        line for line in result['stdout'].splitlines() if not line.startswith('Pixels-v1 '))}, flush=True)
                    return result
    raise AssertionError('Watch closed')


async def active(run_id):
    async with connection() as ws:
        await ws.send(json.dumps(dict(op='watch', after=0)))
        async for frame in ws:
            for run in json.loads(frame)['runs']:
                if run['id'] == run_id:
                    assert not run.get('finishedAt'), run['steps'][0]['attempts'][0]
                    path = Path(run['workspace']['path']) / 'README.md'
                    with path.open() as marker:
                        try:
                            fcntl.flock(marker, fcntl.LOCK_EX | fcntl.LOCK_NB)
                        except BlockingIOError:
                            return path
    raise AssertionError('Watch closed')


async def developer():
    result = await finished(await start(['sh', 'scripts/offline/developer.sh']))
    assert result['exitCode'] == 0 and 'Developer probe complete' in result['stdout']
    assert 'PASS desktop ' in result['stdout']


def commit():
    subprocess.run(['git', '-C', repo, 'add', 'scripts', 'desktop'], check=True)
    subprocess.run(['git', '-C', repo, '-c', 'user.name=Test', '-c', 'user.email=test@example.org',
                    'commit', '-qm', 'Evidence fixture'], check=True)
    return subprocess.check_output(['git', '-C', repo, 'rev-parse', 'HEAD'], text=True).strip()


async def verdicts():
    # Bound this exercise to two groups in a new clone. The full inventory is
    # never rewritten in the source checkout or in a delivery Workspace.
    base = subprocess.check_output(['git', '-C', repo, 'rev-parse', 'HEAD'], text=True).strip()
    cases = repo / 'desktop/test'
    cases.rename(root / 'original-cases')
    cases.mkdir()
    (repo / 'scripts/offline/run.sh').write_text('exec node scripts/feature-tests.mjs --isolated\n')
    inventory = repo / 'scripts/test-inventory.json'
    original = inventory.read_bytes()
    inventory.write_text(json.dumps(dict(desktop=['desktop/test/repair.test.mjs#fault'],
                                         delivery=['scripts/after.test.mjs#later'])))
    for path in (repo / 'scripts').glob('*.test.mjs'):
        path.unlink()
    (repo / 'scripts/after.test.mjs').write_text('import test from "node:test";test("later",()=>{});')
    for sample, code in [
        ("test('fault',()=>assert.fail('planted-private'))", 42),
        ("test.skip('fault',()=>{})", 78),
        ("test('fault',()=>assert.ok(true))", 0),
    ]:
        (cases / 'repair.test.mjs').write_text(
            'import test from "node:test";import assert from "node:assert/strict";' + sample)
        env = dict(AG_HEAD=commit(), AG_TEST_CONTEXT='service-v1', AG_TEST_GROUPS='desktop,delivery',
                   AG_TEST_INVENTORY=hashlib.sha256(inventory.read_bytes()).hexdigest())
        result = await finished(await start(['agent-graph-offline-tests'], env))
        assert result['exitCode'] == code
        assert 'START desktop' in result['stdout']
        assert ('NOT RUN delivery' in result['stdout']) == (code != 0)
        assert ('PASS delivery 1/1' in result['stdout']) == (code == 0)
        if code == 78:
            assert "Stopped desktop skipped" in result["stdout"]
        if code == 42:
            assert 'assertion=desktop/test/repair.test.mjs#fault' in result['stdout']
        assert ('REPAIR desktop' in result['stdout']) == (code == 42)
        assert ('Verified ' in result['stdout']) == (code != 78)
        assert 'planted-private' not in str(result)
    # A driver can stop after real input but before the next checkpoint.
    # Keep only the known checkpoint and a bounded location, never raw browser diagnostics.
    inventory.write_text(json.dumps(dict(installed=json.loads(original)['installed'])))
    (repo / 'scripts/smoke.sh').write_text(
        'echo "Journey production"\necho "Journey ready"\necho "Stopped installed incomplete interaction=private"\necho "Incomplete editor_journey.py:78"\nexit 1\n')
    env = dict(AG_HEAD=commit(), AG_TEST_CONTEXT='service-v1', AG_TEST_GROUPS='installed',
               AG_TEST_INVENTORY=hashlib.sha256(inventory.read_bytes()).hexdigest())
    result = await finished(await start(['agent-graph-offline-tests'], env))
    assert result['exitCode'] == 78
    assert 'Stopped installed incomplete interaction=keyboard location=editor_journey.py:78' in result['stdout']
    assert all(marker not in result['stdout'] for marker in ('interaction=private', 'Verified ', 'REPAIR '))
    subprocess.run(['git', '-C', repo, 'restore', '--source=' + base, 'scripts'], check=True)
    inventory.write_bytes(original)
    cases.rename(root / 'verdict-cases')
    (root / 'original-cases').rename(cases)


async def visual():
    # The exercise uses only the trusted, prebuilt release in a disposable clone.
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'visual'))
    from calibrate import inject, restore
    release = Path(os.environ['CARGO_TARGET_DIR']).resolve() / 'release'
    staged = repo / 'scripts/visual/release'
    staged.mkdir()
    for binary in ['agent-graph', 'agent-graph-service', 'agent-graph-mcp', 'agent-graph-test']:
        shutil.copy(release / binary, staged)
    capture = repo / 'scripts/visual/capture.py'
    original = capture.read_bytes()
    inject(repo, 'rail')
    inventory = repo / 'scripts/test-inventory.json'
    inventory.write_text(json.dumps(dict(visual=json.loads(inventory.read_bytes())['visual'])))
    (repo / 'scripts/offline/run.sh').write_text(
        'mkdir /tmp/.X11-unix || exit 78\nexport CARGO_TARGET_DIR="$PWD/scripts/visual"\n'
        'exec node scripts/feature-tests.mjs --isolated\n')
    env = dict(AG_HEAD=commit(), AG_TEST_CONTEXT='service-v1', AG_TEST_GROUPS='visual',
               AG_TEST_INVENTORY=hashlib.sha256(inventory.read_bytes()).hexdigest())
    run_id = await start(['agent-graph-offline-tests'], env)
    result = await finished(run_id)
    assert result['exitCode'] == 42 and 'REPAIR visual view=edit' in result['stdout']
    # Read again via a fresh Watch after the worker and its tmpfs have gone away.
    assert not list((state / 'sandboxes').glob('command-*'))
    saved = await finished(run_id)
    assert saved == result
    expected, actual, diff = restore(saved['stdout'], root / 'comparison')
    assert expected != actual and b'\xff\x00\x00' in diff
    print('PASS visual Command retention', env['AG_HEAD'], flush=True)
    capture.write_bytes(original)
    env['AG_HEAD'] = commit()
    corrected = await finished(await start(['agent-graph-offline-tests'], env))
    assert corrected['exitCode'] == 0 and 'PASS visual 6/6' in corrected['stdout']
    assert 'Verified ' in corrected['stdout'] and 'Pixels-v1 ' not in corrected['stdout']


async def lifecycle():
    global service
    # A hostile fixture must not be able to reach its source, state, sibling
    # SDK, or Host machine. Bind identical endpoints in two concurrent Runs.
    fixture = f"""
set -eu
test ! -e {root}/private
test ! -e {repo}/.git
test ! -e {state}/developer-sdk-other
test ! -e {state}/control.sock
python3 -IB scripts/offline/preflight.py
exec setsid python3 -c '
import fcntl, socket, time
tcp = socket.socket()
tcp.bind(("127.0.0.1", 34567))
tcp.listen()
marker = open("/input/README.md")
fcntl.flock(marker, fcntl.LOCK_EX)
print("START python", flush=True)
time.sleep(120)'
"""
    runner = repo / 'scripts/offline/run.sh'

    # Even a zero exit cannot pass without a report. Follow with a real
    # bounded inventory through the same Command and evidence check.
    runner.write_text('exit 0\n')
    env = dict(AG_HEAD=commit(), AG_TEST_CONTEXT='service-v1', AG_TEST_GROUPS='desktop',
               AG_TEST_INVENTORY='a' * 64)
    result = await finished(await start(['agent-graph-offline-tests'], env))
    assert result['exitCode'] == 78 and 'SETUP' in result['stdout']
    runner.write_text('exec node scripts/feature-tests.mjs --isolated\n')
    inventory = repo / 'scripts/test-inventory.json'
    inventory.write_text(json.dumps(dict(python=json.loads(inventory.read_bytes())['python'])))
    env.update(AG_HEAD=commit(), AG_TEST_GROUPS='python',
               AG_TEST_INVENTORY=hashlib.sha256(inventory.read_bytes()).hexdigest())
    result = await finished(await start(['agent-graph-offline-tests'], env))
    assert result['exitCode'] == 0 and 'PASS python ' in result['stdout'] and 'Verified ' in result['stdout']
    runner.write_text(fixture)
    head = commit()

    async def worker():
        # Exercise cancellation through the same stream supervisor as Full verification.
        run = await start(['agent-graph-offline-tests'], {**env, 'AG_HEAD': head})
        return run, await active(run)

    first, second = await asyncio.gather(worker(), worker())
    # Recovery can start fresh inspection sandboxes of its own. Pin the
    # records for the two active payloads before interrupting them.
    records = list((state / 'sandboxes').glob('command-*'))
    assert len(records) >= 2
    draft = first[1].parent / 'draft'
    draft.write_text('keep')
    cancelled = await request(dict(op='cancel', id=first[0]))
    assert cancelled['run']['status'] == 'cancelled'
    with first[1].open() as marker:
        fcntl.flock(marker, fcntl.LOCK_EX | fcntl.LOCK_NB)
    service.kill()
    service.wait()
    service = launch()
    runs = (await request(dict(op='watch', after=0)))['runs']
    assert next(r for r in runs if r['id'] == second[0])['status'] == 'failed'
    with second[1].open() as marker:
        fcntl.flock(marker, fcntl.LOCK_EX | fcntl.LOCK_NB)
    assert draft.read_text() == 'keep'
    assert not any(record.exists() for record in records)
    print('PASS concurrent endpoints, cancellation, restart, draft retention', flush=True)
    (state / 'developer-sdk-project/bin/clippy-driver').unlink()
    result = await finished(await start(['agent-graph-offline-tests', 'probe'], dict(AG_HEAD=head)))
    assert result['exitCode'] == 78 and 'SETUP' in result['stdout']


async def benchmark():
    # The exact release artifacts live only in this disposable Git fixture.
    release = Path(os.environ['CARGO_TARGET_DIR']).resolve() / 'release'
    staged = repo / 'scripts/benchmark-bin/release'
    staged.mkdir(parents=True)
    for binary in ['agent-graph', 'agent-graph-service', 'agent-graph-mcp', 'agent-graph-test']:
        shutil.copy(release / binary, staged)
    inventory = repo / 'scripts/test-inventory.json'
    inventory.write_text(json.dumps(dict(benchmark=json.loads(inventory.read_bytes())['benchmark'])))
    runner = repo / 'scripts/offline/run.sh'
    setup, boundary, _ = runner.read_text().partition('cp /sdk/config.toml')
    assert boundary and 'flock -sn 9' in setup
    runner.write_text(setup + 'trap - EXIT\nexport CARGO_TARGET_DIR="$PWD/scripts/benchmark-bin"\n'
                      'exec node scripts/feature-tests.mjs --isolated\n')
    env = dict(AG_HEAD=commit(), AG_TEST_CONTEXT='service-v1', AG_TEST_GROUPS='benchmark',
               AG_TEST_INVENTORY=hashlib.sha256(inventory.read_bytes()).hexdigest())
    run_id = await start(['agent-graph-offline-tests'], env)
    result = await finished(run_id)
    assert result['exitCode'] == 0 and 'PASS benchmark 1/1' in result['stdout']
    assert 'Verified ' in result['stdout'] and 'Desktop startupMs=' in result['stdout']
    assert 'steps=500 streams=20' in result['stdout'] and 'miss=none' in result['stdout']
    assert not list((state / 'sandboxes').glob('command-*'))
    assert await finished(run_id) == result
    print('PASS benchmark Command retention', env['AG_HEAD'], flush=True)


def check_progress(lines, groups):
    """Compare the real Command's live order and costs with its verified totals."""
    order = groups.copy()
    order.insert(order.index('canvas'), 'release')
    assert [line[6:] for line in lines if line.startswith('START ')] == order
    active = set()
    for line in lines:
        if line.startswith('START '):
            name = line[6:]
            assert not active or (name == 'python' and active == {'desktop'}), line
            active.add(name)
        elif line.startswith('Finished '):
            _, name, counts, duration = line.split()
            assert name in active and re.fullmatch(r'[1-9]\d*ms', duration), line
            active.remove(name)
            passed, total = map(int, counts.split('/'))
            assert passed == total > 0, line
            if name == 'release':
                assert counts == '1/1'
            else:
                assert f'PASS {name} {counts} {duration}' in lines, line
    assert not active
    assert any(line.startswith('Desktop startupMs=') and line.endswith('miss=none') for line in lines)


async def manual(mode):
    """Run the shipped definition, with controlled candidate commits only in negative probes."""
    source = dict(file='full-verification.workflow.json', project=str(repo))
    loaded = await request(dict(op='loadWorkflow', source=source))
    definition = loaded['definition']
    assert definition['name'] == 'Full verification'
    assert not definition.get('triggers')
    checkout, test = definition['steps']
    assert test.get('approval'), 'Missing manual approval'
    assert checkout['profile'] == 'readOnly' and test['profile'] == 'developer'
    assert test['command']['argv'] == ['agent-graph-offline-tests']
    groups = ('delivery desktop python quality api service decisions fuzz stress sdk '
              'canvas installed visual benchmark').split()
    inventory = (repo / 'scripts/test-inventory.json').read_bytes()
    env = test['command']['environment']
    assert list(json.loads(inventory)) == groups == env['AG_TEST_GROUPS'].split(',')
    assert hashlib.sha256(inventory).hexdigest() == env['AG_TEST_INVENTORY']
    draft = repo / 'unrelated-draft'
    draft.write_text('keep')
    proofs = set()
    history = {}

    def git(*args):
        return subprocess.check_output(['git', '-C', repo, '-c', 'user.name=Test',
                                        '-c', 'user.email=test@example.org', *args], text=True).strip()

    async def exercise(fault, code, retry=None):
        head = git('rev-parse', 'HEAD')
        if retry is None:
            reply = await request(dict(op='startWorkflow', source=source, revision=loaded['revision'], inputs={}))
        else:
            reply = await request(dict(op='retry', id=retry))
        run_id = reply['run']['id']
        attempt = 1 if retry is None else 2
        approved = set()
        gates = 0
        progress = ''
        async with connection() as ws:
            await ws.send(json.dumps(dict(op='watch', after=0)))
            async for frame in ws:
                message = json.loads(frame)
                run = next(r for r in message['runs'] if r['id'] == run_id)
                for event in message['events']:
                    assert event['kind'] != 'sessionStarted'
                    if (event.get('runId') == run_id and event.get('stepId') == 'test'
                            and event.get('attempt') == attempt and event['kind'] == 'commandOutput'):
                        progress += event.get('stdout', '')
                decision = run['authorization'].get('pending')
                if decision and decision['id'] not in approved:
                    approved.add(decision['id'])
                    if decision['kind'] == 'gate':
                        gates += 1
                        assert run['steps'][0]['attempts'][0]['outputs']['stdout'] == head
                        assert len(run['steps'][1]['attempts']) == attempt - 1
                    else:
                        assert decision['kind'] == 'start'
                    approved_run = await request(dict(op='decide', id=run_id, decision=decision['id'],
                                                      approve=True, reason='Disposable manual verification'))
                    assert 'run' in approved_run
                if run.get('finishedAt'):
                    break
            else:
                raise AssertionError('Watch closed')
        assert gates == 1, 'Expected one manual approval per Attempt'
        assert run['workspace']['mode'] == 'isolated' and not run['authorization']['fullAccess']
        assert run['snapshot']['definition'] == definition
        assert run['workspace']['base'] == head == git('rev-parse', 'HEAD')
        assert draft.read_text() == 'keep' and git('status', '--porcelain') == '?? unrelated-draft'
        assert not list((state / 'sessions').glob('*'))
        assert [s['id'] for s in run['steps']] == ['checkout', 'test']
        attempts = run['steps'][1]['attempts']
        assert len(attempts) == attempt
        checkout_policy = run['steps'][0]['attempts'][0]['resources']
        assert not checkout_policy['credentials'] and not checkout_policy['network']
        policy = attempts[-1]['resources']
        assert policy['workspace'] == 'readOnly' and policy['network'] == 'loopback'
        assert policy['nestedUserNamespaces'] and not policy['credentials']
        assert policy['tools'] == ['offlineLinux', 'sdk'] and policy['imageSdkSha256'] == sys.argv[3]
        assert policy['limits'] == dict(cpus=8, memoryBytes=32 << 30, swapBytes=0,
                                        tasks=2048, scratchBytes=24 << 30, fileBytes=1 << 30, openFiles=4096)
        assert policy['environment']['AG_HEAD'] == head
        assert json.loads(policy['environment']['AG_TEST_CONTEXT']) == dict(
            run=run_id, attempt=attempt, iteration=1, step='test', workflow=run['snapshot']['revision'])
        result = attempts[-1]['outputs']
        assert 'planted-private' not in str(result)
        assert progress == result['stdout']
        lines = result['stdout'].splitlines()
        print(fault, head, 'Run', run_id, 'Attempt', attempt, run['status'], result['exitCode'],
              result['durationMs'], 'ms', flush=True)
        for line in lines:
            if not line.startswith('Pixels-v1 '):
                print(line, flush=True)
        assert result['exitCode'] == code and not result['timedOut']
        assert run['status'] == ('succeeded' if code == 0 else 'failed')
        replay = await request(dict(op='watch', after=0))
        history[run_id] = run
        assert {r['id']: r for r in replay['runs']} == history
        if code == 78:
            assert not any(line.startswith(('Verified ', 'REPAIR ')) for line in lines)
            if fault in ('no-sdk-tool', 'no-driver'):
                assert lines == ['SETUP Restage and verify the private offline Linux image and project SDK.']
        else:
            assert 'START delivery' in lines
            context = json.loads(next(line for line in lines if line.startswith('{')))
            assert context == dict(head=head, run=run_id, attempt=attempt, iteration=1,
                                   step='test', workflow=run['snapshot']['revision'])
            assert re.fullmatch(r'Verified [0-9a-f]{64}', lines[-1]) and lines[-1] not in proofs
            proofs.add(lines[-1])
            count = groups.index(fault) if code else len(groups)
            assert [line.split()[1] for line in lines if line.startswith('PASS ')] == groups[:count]
            assert [line[8:] for line in lines if line.startswith('NOT RUN ')] == groups[count + 1:]
            if fault == 'full':
                check_progress(lines, groups)
            if code:
                assert any(line.startswith('REPAIR ' + fault + ' ') and 'node scripts/' in line for line in lines)
        return run_id

    if mode in ('manual', 'manual-change'):
        await exercise('full', 0)
    if mode in ('manual-failure', 'manual-change'):
        (repo / 'scripts/candidate.test.mjs').write_text(
            'import test from "node:test"; test("candidate",()=>{throw Error("planted-private")});')
        commit()
        await exercise('delivery', 42)
    if mode == 'manual-change':
        git('revert', '--no-edit', 'HEAD')
        # Damage only disposable inputs. Keep the approved receipt fixed.
        for fault, path in [('no-sdk-tool', state / 'developer-sdk-project/bin/clippy-driver'),
                            ('no-driver', root / 'image/usr/bin/WebKitWebDriver')]:
            saved = root / path.name
            path.rename(saved)
            try:
                await exercise(fault, 78)
            finally:
                saved.rename(path)
        edited = dict(definition, name='Later edit')
        reply = await request(dict(op='saveWorkflow', source=source, definition=edited,
                                   revision=loaded['revision']))
        assert reply['revision'] != loaded['revision']
        replay = await request(dict(op='watch', after=0))
        assert len(history) == 4 and {r['id']: r for r in replay['runs']} == history
        print('PASS earlier Runs unchanged after new commits and Workflow edit', flush=True)
    elif mode == 'manual-matrix':
        (repo / 'scripts/offline/run.sh').write_text('exec node service/tests/fixtures/campaign.mjs\n')
        git('commit', '-am', 'Controlled suite results')
        for fault in [*groups, 'missing', 'skip', 'stale', 'duplicate', 'malformed', 'signal', 'dirty', 'move', 'pass']:
            git('commit', '--allow-empty', '-m', fault)
            code = 42 if fault in groups else 0 if fault == 'pass' else 78
            run_id = await exercise(fault, code)
            if fault == 'delivery':
                await exercise(fault, code, retry=run_id)


async def prove():
    head = subprocess.check_output(['git', '-C', repo, 'rev-parse', 'HEAD'], text=True).strip()
    await request(dict(op='registerProject', path=str(repo)))
    mode = os.getenv('PROBE_ONLY')
    if mode in ('manual', 'manual-change', 'manual-failure', 'manual-matrix'):
        return await manual(mode)
    if mode:
        return await {'visual': visual, 'benchmark': benchmark, 'verdicts': verdicts,
                      'developer': developer, 'lifecycle': lifecycle, 'settings': settings}[mode]()
    result = await finished(await start(['agent-graph-offline-tests', 'probe'], dict(AG_HEAD=head)))
    assert result['exitCode'] == 0 and 'Isolation probe complete' in result['stdout']
    await developer()
    await verdicts()
    await lifecycle()


async def settings():
    """Malformed Host settings must fail before receipt hashing or candidate code."""
    global service
    head = subprocess.check_output(['git', '-C', repo, 'rev-parse', 'HEAD'], text=True).strip()
    normal = {str(repo): [str(image), sys.argv[3]]}
    for pins, large in [
        ({str(repo): [str(image), 'A' * 64]}, '1'),
        ({str(repo): [str(image / '..' / image.name), sys.argv[3]]}, '1'),
        ({**normal, 'relative': normal[str(repo)]}, '1'),
        ({**normal, '/other': ['relative', sys.argv[3]]}, '1'),
        (normal, '0'),
    ]:
        service.kill()
        service.wait()
        service = launch(pins, large)
        run_id = await start(['agent-graph-offline-tests', 'probe'], dict(AG_HEAD=head))
        async with connection() as ws:
            await ws.send(json.dumps(dict(op='watch', after=0)))
            async for frame in ws:
                run = next(r for r in json.loads(frame)['runs'] if r['id'] == run_id)
                if run.get('finishedAt'):
                    break
        attempt = run['steps'][0]['attempts'][0]
        assert 'outputs' not in attempt and 'Configure the project-specific offline' in attempt['error']
    print('PASS invalid settings stopped before launch')


def launch(pins=None, large='1'):
    service = subprocess.Popen([root / 'agent-graph-service'], stdout=subprocess.PIPE, env={
        'XDG_STATE_HOME': str(state.parent), 'XDG_CONFIG_HOME': str(root), 'HOME': str(root),
        'PATH': '/usr/bin:/bin', 'GH_TOKEN': 'synthetic',
        'AGENT_GRAPH_DEVELOPER_TOOLS': 'gcc,sdk', 'AGENT_GRAPH_SDK_LARGE_BUILDS': large,
        'AGENT_GRAPH_PROJECT_SDKS': json.dumps({str(repo): 'project'}),
        'AGENT_GRAPH_OFFLINE_TESTS': json.dumps(pins or {str(repo): [str(image), sys.argv[3]]}),
    })
    assert service.stdout.readline().startswith(b'Ready')
    return service


if __name__ == '__main__':
    if not __debug__:
        sys.exit('Run with assertions enabled')
    if len(sys.argv) == 5:
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            # The disposable service pins the test client's inode at startup.
            shutil.copy(sys.executable, root / 'agent-graph')
            shutil.copy(sys.argv[1], root / 'agent-graph-service')
            subprocess.run([root / 'agent-graph', '-I', __file__, *sys.argv[2:]], check=True)
    elif len(sys.argv) == 4 and Path(sys.executable).name == 'agent-graph':
        root = Path(sys.executable).parent
        state = root / 'state' / 'agent-graph'
        repo = root / 'source'
        state.mkdir(parents=True)
        shutil.copytree(sys.argv[1], state / 'developer-sdk-project', symlinks=True)
        image = Path(sys.argv[2])
        if os.getenv('PROBE_ONLY') == 'manual-change':
            image = shutil.copytree(image, root / 'image', symlinks=True)
        (state / 'developer-sdk-other').mkdir()
        (root / 'private').touch()
        subprocess.run(['git', 'clone', '-q', '--no-local', '--template=', '.', repo], check=True)
        subprocess.run(['git', '-C', repo, 'remote', 'remove', 'origin'], check=True)
        service = launch()
        try:
            long_run = os.getenv('PROBE_ONLY') in ('manual', 'manual-change')
            asyncio.run(asyncio.wait_for(prove(), 15000 if long_run else 3600))
        finally:
            service.kill()
            service.wait()
    else:
        sys.exit('Usage: acceptance.py SERVICE QUALITY_SDK IMAGE SHA256')
