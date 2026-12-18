# Stop the Run unless HEAD is the reported commit, the tree is clean and the commit is new.
test "$(git rev-parse HEAD)" = "$AG_HEAD" || { echo 'HEAD is not the reported commit' >&2; exit 2; }
status=$(git --no-optional-locks status --porcelain)
test -z "$status" || { echo 'Commit or remove uncommitted changes' >&2; exit 2; }
last=$AG_PREVIOUS
test "$last" != 0000000000000000000000000000000000000000 || last=$AG_BASE
test "$AG_HEAD" != "$last" && git merge-base --is-ancestor "$last" HEAD || { echo 'Commit on top of the last candidate' >&2; exit 2; }
# Install from the offline cache and build. A failure takes another pass.
export MALLOC_ARENA_MAX=2 NODE_OPTIONS="--max-old-space-size=4096 --v8-pool-size=2 --disable-wasm-trap-handler"
export LD_LIBRARY_PATH=/sdk/lib
export RAYON_NUM_THREADS=2 GOMAXPROCS=2 UV_THREADPOOL_SIZE=2
mkdir -p target && cp -R /sdk/agent-graph-npm/. target/npm-cache/ &&
  npm --prefix desktop ci --offline --cache="$PWD/target/npm-cache" --no-fund --no-audit &&
  npm --prefix desktop run build || exit 1
