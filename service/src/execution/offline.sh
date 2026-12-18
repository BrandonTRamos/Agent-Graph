umask 077
trap 'echo "SETUP Offline test environment unavailable"; exit 78' EXIT
export LD_LIBRARY_PATH=/sdk/lib
mkdir "$HOME"
for i in llvm-cov llvm-profdata; do "$i" --version | grep 'LLVM version 23'; done
test "$(node --version)" = v22.24.0
test "$(git -C /input rev-parse HEAD)" = "$AG_HEAD"
test -z "$(git -C /input --no-optional-locks status --porcelain)"
git clone --quiet --no-local --template= /input /tmp/repo
cd /tmp/repo
git remote remove origin
test "$(git rev-parse HEAD)" = "$AG_HEAD"
trap - EXIT
exec /bin/sh scripts/offline/run.sh
