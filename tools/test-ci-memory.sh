#!/usr/bin/env bash
# Exercise the real guard against private files. The production guard has
# no test switch, path override or trusted "already bounded" flag.
set -euo pipefail
cd "$(dirname "$0")"
base=$(mktemp -d)
trap 'rm -rf "$base"' EXIT
export base PATH="$base:$PATH"
unset GITHUB_ACTIONS RUNNER_ENVIRONMENT
sed -e "s|/sys/fs/cgroup|$base/cg|g" -e "s|/proc/self/cgroup|$base/member|g" \
    ci-memory.sh > "$base/guard"
cd "$base"
mkdir -p cg/job
touch cg/cgroup.controllers cg/job/cgroup.controllers
echo '0::/job' > member
echo 'oom_kill 0' > cg/job/memory.events
echo 6442450944 > cg/job/memory.high
echo 8589934592 > cg/job/memory.max
echo 12884901888 > cg/job/memory.swap.max
cat > systemd-run <<'SH'
#!/usr/bin/env bash
set -eu
while [[ $1 != -- ]]; do shift; done
shift
# Claim success without applying the requested limits.
exec "$@"
SH
cat > nested <<'SH'
#!/usr/bin/env bash
set -euo pipefail
source "$base/guard"
[[ $CARGO_BUILD_JOBS == 1 && $LEAN_NUM_THREADS == 1 && $1 == "two words" ]]
touch started
exit 37
SH
chmod +x systemd-run
refuse() {
    rm -f started
    if bash guard touch started >log 2>&1 || [[ -e started ]]; then
        echo "uncapped command or unexpected success" >&2
        exit 1
    fi
}
status=0
bash guard bash nested 'two words' || status=$?
[[ $status == 37 && -e started ]]
for file in memory.high memory.max memory.swap.max; do
    save=$(<"cg/job/$file")
    for bad in max garbage "$((save+4096))"; do
        echo "$bad" > "cg/job/$file"
        refuse
    done
    rm "cg/job/$file"
    refuse
    echo "$save" > "cg/job/$file"
done
echo 0 > cg/job/memory.swap.max
echo 4294967296 > cg/job/memory.max
bash guard true
if bash guard bash -c 'echo "oom_kill 1" > cg/job/memory.events'; then exit 1; fi
bash guard --require true
echo '0::/' > member
rm -f started
if bash guard --require touch started || [[ -e started ]]; then exit 1; fi
refuse
rm cg/cgroup.controllers
refuse
touch cg/cgroup.controllers

# Mock hosted runner control writes, PID placement and kernel readback.
cat > sudo <<'SH'
#!/usr/bin/env bash
set -eu
[[ $1 == -n ]]
case "$2" in
    mkdir) mkdir "$3"; cp "$base"/cg/job/* "$3/";;
    tee)
        [[ $3 != */"${FAIL_WRITE:-none}" ]] || exit 1
        tee "$3"
        if [[ $3 == */cgroup.procs && ${NO_MOVE:-0} == 0 ]]; then
            echo "0::/$(basename "$(dirname "$3")")" > "$base/member"
        fi;;
    rmdir) [[ $3 == "$base"/cg/transfer-build-* ]]; rm -rf "$3"; echo '0::/' > "$base/member";;
    *) exit 1;;
esac
SH
chmod +x sudo
export GITHUB_ACTIONS=true RUNNER_ENVIRONMENT=github-hosted
for file in memory.high memory.max memory.swap.max cgroup.procs; do
    FAIL_WRITE=$file refuse
done
NO_MOVE=1 refuse
status=0
bash guard bash nested 'two words' || status=$?
[[ $status == 37 && -e started ]]
! compgen -G 'cg/transfer-build-*' >/dev/null || exit 1
echo "memory guard tests passed"
