#!/bin/sh
# Run the reviewed copy from an administrator's private staging directory.
# No user binary, node runtime, hook or shell configuration is executed as root.
set -eu
PATH=/usr/sbin:/usr/bin:/sbin:/bin
export PATH
umask 022
[ "$(id -u)" = 0 ] && [ "$(pwd -P)" = /root/agent-graph-release ] || {
    echo 'Use the verified release in /root/agent-graph-release as administrator.' >&2
    exit 1
}
check_root() {
    [ ! -L "$1" ] && [ "$(stat -c %u "$1")" = 0 ] &&
        [ -z "$(find "$1" -maxdepth 0 -perm /022 -print)" ] || {
        echo "Unsafe ownership or permissions on $1" >&2
        exit 1
    }
}
for directory in /root . /opt /etc /etc/apparmor.d; do check_root "$directory"; done
for file in agent-graph agent-graph-service agent-graph-mcp agent-graph-node agent-graph.apparmor; do
    check_root "$file"
    [ -f "$file" ]
done
apparmor_parser -Q agent-graph.apparmor
dest=/opt/agent-graph
if [ ! -e "$dest" ] && [ ! -L "$dest" ]; then mkdir -m755 "$dest"; fi
check_root "$dest"
for file in agent-graph agent-graph-service agent-graph-mcp agent-graph-node; do
    install -T -o root -g root -m755 "$file" "$dest/$file"
done
install -T -o root -g root -m644 agent-graph.apparmor /etc/apparmor.d/agent-graph-service
apparmor_parser -r /etc/apparmor.d/agent-graph-service
