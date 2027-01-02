#!/usr/bin/env bash
# Apeiron #157 phase budget. Available before Cargo fetches any dependencies.
# Source at the top of a Bash launcher, or run as ci-memory.sh command [args...].
set -euo pipefail
export CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0
export LEAN_NUM_THREADS=1 MALLOC_ARENA_MAX=1
cg_root=/sys/fs/cgroup
high=6442450944
hard=8589934592
swap=12884901888

within_limit() {
    local value
    read -r value < "$1" || return 1
    [[ $value =~ ^[0-9]{1,11}$ ]] && (( 10#$value <= $2 ))
}

# Never trust an environment marker or the success of systemd-run alone.
bounded() {
    local path
    path=$(awk -F '::' '/^0::/ {print substr($0,4)}' /proc/self/cgroup) || return 1
    [[ $path == /* && /$path/ != */../* ]] || return 1
    group=$cg_root$path
    [[ -r $group/cgroup.controllers && -r $group/memory.events ]] &&
        within_limit "$group/memory.high" "$high" &&
        within_limit "$group/memory.max" "$hard" &&
        within_limit "$group/memory.swap.max" "$swap"
}

if [[ ${BASH_SOURCE[0]} != "$0" ]]; then
    if bounded; then return 0; fi
    exec bash "${BASH_SOURCE[0]}" bash "$0" "$@"
fi
(( $# )) || { echo "usage: $0 command [args...]" >&2; exit 2; }

run_phase() {
    bounded || { echo "Cannot verify cgroup v2 limits. Refusing to start $1." >&2; exit 1; }
    local status=0 before after
    before=$(awk '$1=="oom_kill" {print $2}' "$group/memory.events")
    [[ $before =~ ^[0-9]+$ ]] || exit 1
    printf 'cgroup %s high=%s max=%s swap.max=%s bytes\n' "$group" \
        "$(<"$group/memory.high")" "$(<"$group/memory.max")" "$(<"$group/memory.swap.max")" >&2
    "$@" || status=$?
    after=$(awk '$1=="oom_kill" {print $2}' "$group/memory.events")
    for key in memory.peak memory.swap.peak memory.events; do
        if [[ -r $group/$key ]]; then sed "s/^/$key /" "$group/$key" >&2; fi
    done
    if [[ $before != "$after" && $status == 0 ]]; then status=1; fi
    exit "$status"
}

# Cargo can spawn many tools. Refuse to put each in an independent
# scope because their combined memory would then escape the phase cap.
if [[ $1 == --require ]]; then
    shift
    bounded || { echo "Run the entire build under bash tools/ci-memory.sh cargo ..." >&2; exit 1; }
    exec "$@"
fi
if [[ $1 == --verify ]]; then
    shift
    run_phase "$@"
fi
if bounded; then run_phase "$@"; fi
if [[ ! -f $cg_root/cgroup.controllers ]]; then
    echo "No cgroup v2 mount. Refusing uncapped execution of $1." >&2
    exit 1
fi
if [[ ${GITHUB_ACTIONS:-} != true || ${RUNNER_ENVIRONMENT:-} != github-hosted ]]; then
    exec systemd-run --user --scope --quiet -p MemoryHigh="$high" \
        -p MemoryMax="$hard" -p MemorySwapMax="$swap" -- bash "$0" --verify "$@"
fi

# Disposable hosted Ubuntu runner without a user bus. Only administer the
# cgroup with sudo. Never elevate the compiler, solver or test command.
scope=$cg_root/transfer-build-$$
sudo -n mkdir "$scope"
trap 'sudo -n rmdir "$scope" || echo "could not remove $scope" >&2' EXIT
set_limit() {
    [[ -f $scope/$1 ]]
    echo "$2" | sudo -n tee "$scope/$1" >/dev/null
    [[ $(<"$scope/$1") == "$2" ]]
}
set_limit memory.high "$high"
set_limit memory.max "$hard"
set_limit memory.swap.max "$swap"
(
    child=$BASHPID
    echo "$child" | sudo -n tee "$scope/cgroup.procs" >/dev/null
    grep -Fxq "$child" "$scope/cgroup.procs"
    exec bash "$0" --verify "$@"
)
