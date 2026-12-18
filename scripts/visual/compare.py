"""Lossless comparison at CSS scale 1, no masks or metadata in diagnostics."""
from pathlib import Path
import hashlib
import struct
import subprocess

import gi
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf

HERE = Path(__file__).parent


def prerequisites():
    pins = {
        "/usr/bin/WebKitWebDriver": "18f4fcab95f3c59e53296614e863677b3f9ba67783365ac27bd9ea99cc3378c6",
        "/usr/lib/x86_64-linux-gnu/libwebkit2gtk-4.1.so.0": "2983a129e5b223e44ce9bdf18565d51e020cafeb5f159f36fb635a43c9924618",
    }
    for family, digest in [
        ("Arial", "4659bc0c58c5028dd488ec928d41d9265db43d9b669fc14ca8b0832daca7b144"),
        ("sans-serif", "89c3c497f618fdaa0b2d1e98fef93582f28c71debd2c4a8cdf41f190ced2909d"),
        ("monospace", "c805f9436dbc268644c1d9584f01a601a653e028e08fd74b9b949f6cf8304d88"),
    ]:
        path = subprocess.check_output(["fc-match", "-f", "%{file}", family], text=True)
        with open(path, "rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
                raise RuntimeError("Unpinned font")
    for path, digest in pins.items():
        with open(path, "rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
                raise RuntimeError("Unpinned WebKitGTK")


def rgb(png, size):
    if (len(png) > 4 << 20 or not png.startswith(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR")
            or struct.unpack(">II", png[16:24]) != size):
        raise RuntimeError("Unexpected screenshot dimensions")
    loader = GdkPixbuf.PixbufLoader.new_with_type("png")
    loader.write(png)
    loader.close()
    image = loader.get_pixbuf()
    pixels = image.get_pixels()
    if image.get_has_alpha():
        if pixels[3::4].count(255) != size[0]*size[1]:
            raise RuntimeError("Transparent screenshot")
        pixels = bytearray(pixels)
        del pixels[3::4]
    if len(pixels) != size[0]*size[1]*3 or len(set(pixels)) < 32:
        raise RuntimeError("Blank screenshot")
    return bytes(pixels)


def compare(name, size, actual, geometry, retain):
    reference = HERE / "webkit-v1" / (name + ".png")
    expected = rgb(reference.read_bytes(), size)
    frame = dict(name=name, changed=0, **geometry)
    width, height = size
    if actual != expected:
        # Count pixels (not channels). Center the crop on the first difference.
        first = None
        for i in range(0, len(actual), 3):
            if actual[i:i+3] != expected[i:i+3]:
                if first is None:
                    first = i//3
                frame["changed"] += 1
    elif not geometry["errors"]:
        return frame
    else:
        first = width*height//2 + width//2
    if retain:
        x = min(width-96, max(0, first % width-48))
        y = min(height-64, max(0, first // width-32))

        def crop(data):
            return b"".join(data[offset:offset+288] for offset in
                            ((row*width+x)*3 for row in range(y, y+64))).hex()

        frame["crop"] = dict(x=x, y=y, expected=crop(expected), actual=crop(actual))
    return frame
