#!/bin/bash
# Run only inside stage.py's private, networkless build namespace.
set -euo pipefail
umask 022
mkdir home cache buildtools
tar xf /inputs/mesa.tar.xz
python3 -m zipfile -e /inputs/meson.whl py
for package in /inputs/*.deb; do
    dpkg-deb -x "$package" buildtools
done

# Relocate the headers and pkg-config records without installing packages.
prefix=$PWD/buildtools/usr
lib=$prefix/lib/x86_64-linux-gnu
for pc in "$lib"/pkgconfig/*.pc "$prefix"/share/pkgconfig/*.pc; do
    sed -i "s|^prefix=/usr$|prefix=$prefix|" "$pc"
done
for link in "$lib"/*.so; do
    if [[ -L "$link" && ! -e "$link" ]]; then
        target=/usr/lib/x86_64-linux-gnu/$(basename "$(readlink "$link")")
        if [[ -f "$target" ]]; then
            ln -sfn "$target" "$link"
        fi
    fi
done

export HOME=$PWD/home XDG_CACHE_HOME=$PWD/cache
export PATH="$prefix/bin:/usr/bin:/bin"
export PYTHONPATH="$PWD/py:$prefix/lib/python3/dist-packages"
export BISON_PKGDATADIR="$prefix/share/bison" M4="$prefix/bin/m4"
export PKG_CONFIG_PATH="$lib/pkgconfig:$prefix/share/pkgconfig"
export LD_LIBRARY_PATH="$lib" LIBRARY_PATH="$lib"
export C_INCLUDE_PATH="$prefix/include:$prefix/include/libdrm"
export CPLUS_INCLUDE_PATH="$C_INCLUDE_PATH"

meson setup build mesa-26.1.6 --prefix=/usr --libdir=lib/x86_64-linux-gnu \
    --buildtype=release -Doptimization=2 -Dplatforms=x11 -Dgallium-drivers=softpipe \
    -Dvulkan-drivers= -Dllvm=disabled -Dglvnd=enabled -Dglx=dri -Dgbm=enabled \
    -Degl=enabled -Dlibunwind=disabled -Dgallium-va=disabled -Dvideo-codecs= \
    --wrap-mode=nodownload
ninja -C build -j12
DESTDIR="$PWD/out" meson install --no-rebuild -C build
cd out/usr/lib/x86_64-linux-gnu
install -m644 libEGL_mesa.so.0.0.0 libGLX_mesa.so.0.0.0 libgbm.so.1.0.0 \
    libgallium-26.1.6.so /runtime/
# Mesa installs swrast as a symlink. Export just the regular library.
test "$(readlink dri/swrast_dri.so)" = libdril_dri.so
install -m644 dri/libdril_dri.so /runtime/swrast_dri.so
