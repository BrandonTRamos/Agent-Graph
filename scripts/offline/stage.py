#!/usr/bin/python3 -I
"""Stage a private, offline Linux image from verified public distribution files."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'service/src/execution'))
from offline import receipt

# rustdoc from the matching 1.100.1 GNU rustc distribution. The quality
# SDK stages only the compiler. Cargo also needs rustdoc to list doctests.
RUSTDOC = '0328c718cde614cfd697d164e09e4fd586aaecc9b34bf466dc5db6c9b8d57282'
# Rust 1.100.1 x86_64-unknown-linux-gnu, llvm-tools-preview, 2026-11-27
LLVM = '0b5daa0ac9606041741552495a5bd8824623afe723a05d7f5deb657264c696bd'
# Ubuntu noble webkit2gtk-driver 2.52.6-0ubuntu0.24.04.2
DRIVER = 'f789015ff4711d545758b834ddda87d05bcd857c24c5cbb15416b397dd560fc8'
TOOLS = """
ar as awk basename bash bwrap cat chmod cmp cp cut dash date dbus-daemon dbus-run-session
desktop-file-validate dirname env expr false fc-list fc-match file find flock fmt gcc getopt git
grep head hostname install ld ln ls make mcookie mkdir mktemp mv notify-send pkgconf
python3.12 ranlib readlink realpath rm rmdir sed setsid sha256sum sleep sort stat stty
systemd-analyze tail tar tee timeout touch tr true uname uniq wc which xauth xkbcomp
Xvfb xvfb-run xz xdg-dbus-proxy glib-compile-schemas
""".split()
PUBLIC = """
include lib/gcc libexec/gcc lib/git-core lib/python3.12 lib/python3/dist-packages/gi
lib/python3/dist-packages/dbus lib/python3/dist-packages/websockets lib/firefox
lib/x86_64-linux-gnu/webkit2gtk-4.1 lib/x86_64-linux-gnu/girepository-1.0
lib/x86_64-linux-gnu/gdk-pixbuf-2.0 lib/x86_64-linux-gnu/dri lib/x86_64-linux-gnu/gio
lib/x86_64-linux-gnu/gconv lib/x86_64-linux-gnu/gtk-3.0 lib/x86_64-linux-gnu/systemd
share/X11/xkb share/X11/locale share/fonts/truetype/dejavu share/fonts/truetype/liberation
share/fonts/truetype/ubuntu share/glib-2.0/schemas share/glvnd share/git-core
share/icons/Adwaita share/dbus-1 share/mime share/gir-1.0 share/zoneinfo/Etc
lib/systemd/user
""".split()


def verify(path, expected):
    with path.open('rb') as stream:
        if hashlib.file_digest(stream, 'sha256').hexdigest() != expected:
            sys.exit('Archive checksum mismatch')


def mesa_sources(inputs, dest):
    # Copy before verification. Only these private, verified copies enter the build.
    dest.mkdir()
    for line in Path(__file__).with_name('mesa-inputs.lock').read_text().splitlines():
        digest, name, *_ = line.split()
        source = inputs / name
        if source.is_symlink() or not source.is_file():
            sys.exit(f'Expected regular Mesa input: {name}')
        data = source.read_bytes()
        if hashlib.sha256(data).hexdigest() != digest:
            sys.exit(f'Mesa checksum mismatch: {name}')
        (dest / name).write_bytes(data)


def build_mesa(inputs):
    here = Path(__file__).resolve().parent
    with tempfile.TemporaryDirectory() as temp:
        sources, runtime = Path(temp, 'inputs'), Path(temp, 'runtime')
        mesa_sources(inputs, sources)
        runtime.mkdir()
        subprocess.run([
            '/usr/bin/bwrap', '--unshare-user', '--unshare-all', '--die-with-parent', '--new-session',
            '--cap-drop', 'ALL', '--disable-userns', '--assert-userns-disabled',
            '--ro-bind', '/usr', '/usr', '--symlink', 'usr/bin', '/bin',
            '--symlink', 'usr/lib', '/lib', '--symlink', 'usr/lib64', '/lib64',
            '--ro-bind', '/etc/alternatives', '/etc/alternatives',
            '--proc', '/proc', '--dev', '/dev', '--tmpfs', '/tmp',
            '--ro-bind', sources, '/inputs', '--bind', runtime, '/runtime',
            '--ro-bind', here / 'build-mesa.sh', '/build-mesa.sh',
            '--dir', '/tmp/mesa', '--chdir', '/tmp/mesa',
            '--clearenv', '--setenv', 'PATH', '/usr/bin:/bin', '--setenv', 'LANG', 'C.UTF-8',
            '/bin/bash', '/build-mesa.sh',
        ], check=True, stdout=sys.stderr)
        pins = [line.split() for line in (here / 'mesa-runtime.sha256').read_text().splitlines()]
        if set(runtime.iterdir()) != {runtime / Path(name).name for _, name in pins}:
            sys.exit('Unexpected Mesa build outputs')
        libraries = {}
        for digest, name in pins:
            source = runtime / Path(name).name
            if source.is_symlink() or not source.is_file():
                sys.exit(f'Expected regular Mesa output: {name}')
            data = source.read_bytes()
            if hashlib.sha256(data).hexdigest() != digest:
                sys.exit(f'Mesa output mismatch: {name}')
            libraries[name] = data
        return libraries


def stage(root, sdk, llvm, driver, inputs):
    if root.exists() or root.is_symlink():
        sys.exit('Image already exists')
    verify(llvm, LLVM)
    verify(driver, DRIVER)
    libraries = build_mesa(inputs)
    root.mkdir(mode=0o700)
    for folder in ['dev', 'proc', 'input', 'tmp', 'sdk', 'etc/fonts', 'usr/bin', 'usr/lib', 'usr/lib64']:
        (root / folder).mkdir(parents=True)
    toolchain = Path(subprocess.check_output(['rustc', '--print', 'sysroot'], text=True).strip())
    rustdoc = toolchain / 'bin/rustdoc'
    verify(rustdoc, RUSTDOC)
    shutil.copy(rustdoc, root / 'usr/bin/rustdoc')
    (root / 'usr/lib/rustlib').symlink_to('/sdk/lib/rustlib')
    for alias in ['bin', 'lib', 'lib64']:
        (root / alias).symlink_to('usr/' + alias)
    (root / 'usr/lib64/ld-linux-x86-64.so.2').symlink_to('../lib/x86_64-linux-gnu/ld-linux-x86-64.so.2')
    uid, gid = os.getuid(), os.getgid()
    (root / 'etc/passwd').write_text(f'tester:x:{uid}:{gid}::/tmp/home:/bin/sh\n')
    (root / 'etc/group').write_text(f'tester:x:{gid}:\n')
    (root / 'etc/hosts').write_text('127.0.0.1 localhost offline\n')
    (root / 'etc/machine-id').write_text('0123456789abcdef0123456789abcdef\n')
    (root / 'etc/fonts/fonts.conf').write_text(
        '<fontconfig><dir>/usr/share/fonts</dir><cachedir>/tmp/fonts</cachedir>'
        '<include>/etc/fonts/conf.d</include></fontconfig>')
    # Never copy a Host directory wholesale. Only distribution-owned regular
    # files matching package metadata, then pin the full result with SHA-256.
    known = {}
    for manifest in Path('/var/lib/dpkg/info').glob('*.md5sums'):
        for line in manifest.read_text(errors='replace').splitlines():
            if len(line) > 34:
                known['/' + line[34:]] = line[:32]

    copies = {}

    def copy(path, target=None):
        src = path.resolve(strict=True)
        dest = root / (target or str(path).lstrip('/'))
        if dest.exists() or dest.is_symlink():
            return
        dest.parent.mkdir(parents=True, exist_ok=True)
        identity = (src.stat().st_dev, src.stat().st_ino)
        if identity in copies:
            os.link(copies[identity], dest)
            return
        copies[identity] = dest
        if str(src) not in known or hashlib.md5(src.read_bytes()).hexdigest() != known[str(src)]:
            sys.exit(f'Unverified package file {src}')
        shutil.copy(src, dest)
        dest.chmod(0o755 if os.access(src, os.X_OK) else 0o644)

    for name in ['10-hinting-slight', '10-yes-antialias', '30-metric-aliases',
                 '45-latin', '49-sansserif', '56-language-selector-prefer', '60-latin']:
        copy(Path('/usr/share/fontconfig/conf.avail', name + '.conf'), 'etc/fonts/conf.d/' + name + '.conf')
    for style in ['Regular', 'Bold', 'Italic', 'BoldItalic']:
        copy(Path(f'/usr/share/fonts/truetype/noto/NotoSans-{style}.ttf'))
    for name in TOOLS:
        copy(Path('/usr/bin', name))
    for alias, target in [('python3', 'python3.12'), ('sh', 'dash'), ('cc', 'gcc'), ('pkg-config', 'pkgconf'),
                          ('firefox', '../lib/firefox/firefox')]:
        (root / 'usr/bin' / alias).symlink_to(target)
    for path in Path("/usr/lib/python3/dist-packages").glob("_dbus*.so"):
        copy(path)
    for folder in PUBLIC:
        for path in Path('/usr', folder).rglob('*'):
            if '.wants' in str(path) or path.name in ['libgiolibproxy.so', 'libgioremote-volume-monitor.so', 'libgvfsdbus.so']:
                continue
            if path.is_file() and str(path.resolve()) in known:
                copy(path)
    libs = Path('/usr/lib/x86_64-linux-gnu')
    for path in libs.iterdir():
        if path.is_file() and ('.so' in path.name or path.suffix == '.o' or
                               path.name in ['libc_nonshared.a', 'libutil.a', 'libpthread.a', 'librt.a', 'libdl.a']):
            if str(path.resolve()) not in known:
                continue
            if path.is_symlink() and path.resolve().parent == libs:
                (root / str(path).lstrip('/')).symlink_to(path.resolve().name)
            else:
                copy(path)
    for name in ['webkit2gtk-4.1', 'javascriptcoregtk-4.1', 'gtk-3', 'gdk-3', 'atk-1.0',
                 'pango-1.0', 'cairo', 'gdk_pixbuf-2.0', 'soup-3.0', 'pangocairo-1.0',
                 'cairo-gobject', 'harfbuzz', 'pangoft2-1.0', 'dbus-1']:
        link = root / f'usr/lib/x86_64-linux-gnu/lib{name}.so'
        if not link.is_symlink() and not link.exists():
            link.symlink_to(next(link.parent.glob(link.name + '.[0-9]')).name)
    with tempfile.TemporaryDirectory() as temp:
        subprocess.run(['dpkg-deb', '-x', driver, temp], check=True)
        shutil.copy(Path(temp, 'usr/bin/WebKitWebDriver'), root / 'usr/bin')
    with tarfile.open(llvm) as archive:
        for item in archive:
            if Path(item.name).name in ['llvm-cov', 'llvm-profdata']:
                dest = root / 'usr/bin' / Path(item.name).name
                dest.write_bytes(archive.extractfile(item).read())
                dest.chmod(0o755)
    subprocess.run(['glib-compile-schemas', root / 'usr/share/glib-2.0/schemas'], check=True)
    # Distribution DRI paths may share an inode. Never truncate one in place.
    for name, data in libraries.items():
        dest = root / name
        dest.unlink(missing_ok=True)
        with dest.open('xb') as stream:
            stream.write(data)
        dest.chmod(0o644)
    print(receipt(root, sdk))


if __name__ == '__main__':
    if len(sys.argv) != 6:
        sys.exit('Usage: stage.py NEW_IMAGE QUALITY_SDK LLVM_TOOLS.tar.xz WEBKIT_DRIVER.deb MESA_INPUTS')
    os.umask(0o077)
    stage(*map(Path, sys.argv[1:]))
