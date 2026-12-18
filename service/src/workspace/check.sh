# Fixed read-only probe. Git and grep must both complete successfully. Never
# pipe Git into a short-circuiting consumer or return raw paths to the Host.
export LC_ALL=C
entries=$2/entries
git_read() {
    git --no-optional-locks -c core.hooksPath=/dev/null -c core.fsmonitor=false "$@"
}
reject_except() {
    if grep -v "$1" "$entries" >/dev/null; then
        echo "$2"
        exit 0
    else
        test "$?" = 1
    fi
}
for marker in .git/info/grafts .git/objects/info/alternates .git/shallow; do
    test ! -e "$marker" && test ! -L "$marker" || exit 1
done
git_read status --porcelain --ignored -uall --ignore-submodules=none >"$entries"
reject_except '^!! ' changes
ignored=no
test ! -s "$entries" || ignored=yes
git_read ls-files -v --stage >"$entries"
reject_except '^H 100644 \|^H 100755 \|^H 120000 ' index
if test "$1" = finished; then
    # Historical objects can produce nonfatal diagnostics. Keep fsck's
    # exit status and unreachable output authoritative, even for large logs.
    git_read fsck --no-progress --no-reflogs --unreachable >"$entries" 2>"$2/fsck-errors"
    if test -s "$entries"; then echo unreachable; exit 0; fi
fi
if test "$ignored" = yes; then echo ignored; else echo clean; fi
