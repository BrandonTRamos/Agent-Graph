#!/usr/bin/python3 -I
"""Public Command acceptance on a trusted checkout with disposable service state."""
import asyncio
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import websockets


async def request(data):
    async with websockets.unix_connect(str(state / 'control.sock'), max_size=8 << 20) as ws:
        await ws.send(json.dumps(data))
        return json.loads(await asyncio.wait_for(ws.recv(), 10))


async def start(argv, env=None):
    source = dict(file='probe.workflow.json', project=str(repo))
    empty = dict(type='object', properties={})
    step = dict(id='test', profile='developer', command=dict(
        argv=argv, cwd='.', environment=env or {}, timeoutSeconds=1200))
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
    async with websockets.unix_connect(str(state / 'control.sock'), max_size=8 << 20) as ws:
        await ws.send(json.dumps(dict(op='watch', after=0)))
        async for frame in ws:
            for run in json.loads(frame)['runs']:
                if run['id'] == run_id and run.get('finishedAt'):
                    assert len(run['steps']) == 1
                    attempt = run['steps'][0]['attempts'][0]
                    assert 'outputs' in attempt, attempt
                    result = attempt['outputs']
                    print(run['status'], result, flush=True)
                    return result
    raise AssertionError('Watch closed')


async def prove():
    head = subprocess.check_output(['git', '-C', repo, 'rev-parse', 'HEAD'], text=True).strip()
    await request(dict(op='registerProject', path=str(repo)))
    result = await finished(await start(['agent-graph-offline-tests'], dict(AG_HEAD=head)))
    assert result['exitCode'] == 0 and 'Isolation probe complete' in result['stdout']
    result = await finished(await start(['sh', 'scripts/offline/developer.sh']))
    assert result['exitCode'] == 0 and 'Developer probe complete' in result['stdout']


def launch():
    service = subprocess.Popen([root / 'agent-graph-service'], stdout=subprocess.PIPE, env={
        'XDG_STATE_HOME': str(state.parent), 'XDG_CONFIG_HOME': str(root), 'HOME': str(root),
        'PATH': '/usr/bin:/bin', 'GH_TOKEN': 'synthetic',
        'AGENT_GRAPH_DEVELOPER_TOOLS': 'gcc,sdk', 'AGENT_GRAPH_SDK_LARGE_BUILDS': '1',
        'AGENT_GRAPH_PROJECT_SDKS': json.dumps({str(repo): 'project'}),
        'AGENT_GRAPH_OFFLINE_TESTS': json.dumps({str(repo): sys.argv[2:]}),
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
    else:
        root = Path(sys.executable).parent
        state = root / 'state' / 'agent-graph'
        repo = root / 'source'
        state.mkdir(parents=True)
        shutil.copytree(sys.argv[1], state / 'developer-sdk-project', symlinks=True)
        (state / 'developer-sdk-other').mkdir()
        (root / 'private').touch()
        subprocess.run(['git', 'clone', '-q', '--no-local', '.', repo], check=True)
        service = launch()
        try:
            asyncio.run(asyncio.wait_for(prove(), 1300))
        finally:
            service.kill()
            service.wait()
