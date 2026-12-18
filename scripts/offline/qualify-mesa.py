"""Maintainer test of trusted image provisioning, outside candidate Commands."""
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def provision(image, inputs):
    return subprocess.run([sys.executable, '-IB', Path(__file__).with_name('stage.py'),
                           image, sdk, llvm, driver, inputs], text=True, capture_output=True)


if __name__ == '__main__':
    if len(sys.argv) != 8:
        sys.exit('Usage: qualify-mesa.py SDK LLVM DRIVER MESA_INPUTS PREVIOUS_IMAGE PREVIOUS_PIN NEW_IMAGE')
    _, sdk, llvm, driver, sources, previous, previous_pin, image = sys.argv
    sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'service/src/execution'))
    from offline import receipt
    previous, image, sdk = map(Path, (previous, image, sdk))
    with tempfile.TemporaryDirectory() as tmp:
        inputs = Path(tmp, 'inputs')
        inputs.mkdir()
        (inputs / 'mesa.tar.xz').write_bytes(b'corrupt')
        bad = Path(tmp, 'image')
        result = provision(bad, inputs)
        if not (result.returncode and 'Mesa checksum mismatch' in result.stderr
                and not result.stdout and not bad.exists()):
            sys.exit(f'Expected corrupt source refusal before staging: {result.stderr}')

        (inputs / 'mesa.tar.xz').unlink()
        (inputs / 'mesa.tar.xz').symlink_to(Path(sources).resolve() / 'mesa.tar.xz')
        result = provision(bad, inputs)
        if not (result.returncode and 'Expected regular Mesa input' in result.stderr
                and not result.stdout and not bad.exists()):
            sys.exit(f'Expected symlink refusal: {result.stderr}')

        sentinel = inputs / 'sentinel'
        sentinel.write_bytes(b'preserve')
        result = provision(inputs, inputs)
        if not (result.returncode and 'Image already exists' in result.stderr
                and not result.stdout and sentinel.read_bytes() == b'preserve'):
            sys.exit(f'Expected existing image refusal: {result.stderr}')

    if receipt(previous, sdk) != previous_pin:
        sys.exit('Original image or SDK mismatch')
    start = time.monotonic()
    result = provision(image, sources)
    if result.returncode:
        sys.exit(result.stderr)
    print(result.stderr, file=sys.stderr)
    print(f'Staging took {time.monotonic() - start:.3f} seconds', file=sys.stderr)
    if result.stdout.strip() != receipt(image, sdk):
        sys.exit('Missing or incorrect image receipt')
    if receipt(previous, sdk) != previous_pin:
        sys.exit('Original image or SDK changed')
    swrast = Path('usr/lib/x86_64-linux-gnu/dri/swrast_dri.so')
    siblings = [p.relative_to(previous) for p in (previous / swrast).parent.iterdir()
                if p != previous / swrast and p.samefile(previous / swrast)]
    if not siblings or (image / swrast).stat().st_nlink != 1:
        sys.exit('Expected a new private driver inode')
    for path in siblings:
        if (image / path).read_bytes() != (previous / path).read_bytes():
            sys.exit(f'Sibling driver changed: {path}')
    print(f'Preserved {len(siblings)} sibling drivers', file=sys.stderr)
    for line in Path(__file__).with_name('mesa-runtime.sha256').read_text().splitlines():
        digest, name = line.split()
        if hashlib.sha256((image / name).read_bytes()).hexdigest() != digest:
            sys.exit(f'Unexpected renderer: {name}')
    print(result.stdout.strip())
