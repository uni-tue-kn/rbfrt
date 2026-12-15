#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
target=${1:-tofino}
case "$target" in
  tofino) in_port=0; out_port=4 ;;
  tofino2) in_port=8; out_port=16 ;;
  *) echo "usage: $0 [tofino|tofino2] [compiled bundle]" >&2; exit 2 ;;
esac
image=unituekn/unicornp4-netsim@sha256:5097cb2c444c9a47caa1da195b508854c26b00b8e7fe8ddaecd7c1f614bbf2e4
work=$(mktemp -d)
container=
cleanup() {
  if [[ -n "$container" ]]; then
    if [[ "$1" != 0 ]]; then
      docker logs --tail 100 "$container" >&2 || true
      docker exec "$container" sh -c 'tail -n 40 /run/model/*.log' >&2 || true
    fi
    docker rm -f "$container" >/dev/null || true
  fi
  rm -rf "$work"
}
trap 'cleanup $?' EXIT
bundle=${2:-"$work/bundle"}
if [[ $# -lt 2 ]]; then tests/ci/compile-p4.sh "$target" "$bundle"; fi
bundle=$(realpath "$bundle")
container=$(docker run -d --cap-drop ALL --cap-add NET_ADMIN --cap-add NET_RAW \
  --security-opt no-new-privileges:true -p 127.0.0.1::50052 \
  -v "$bundle:/bundle:ro" -e TARGET="$target" -e IN_PORT="$in_port" -e OUT_PORT="$out_port" \
  --entrypoint bash "$image" -ec '
    for p in "$IN_PORT" "$OUT_PORT"; do
      ip link add "p$p" type veth peer name "q$p"
      ip link set "p$p" up
      ip link set "q$p" up
    done
    echo "{\"PortToIf\":[{\"device_port\":$IN_PORT,\"if\":\"p$IN_PORT\"},{\"device_port\":$OUT_PORT,\"if\":\"p$OUT_PORT\"}]}" >/tmp/map.json
    exec python3 -m runtime.tofino.supervisor --name rbfrt-test \
      --bundle /bundle --architecture "$TARGET" --work-dir /run/model \
      --port-map /tmp/map.json --bfrt-port 50052 --model-port-base 18001 --status-port 17777
  ')
deadline=$((SECONDS + 240))
until docker exec "$container" grep -q '"status": "ready"' /run/model/state.json 2>/dev/null; do
  if [[ $(docker inspect -f '{{.State.Running}}' "$container") != true || $SECONDS -gt $deadline ]]; then
    echo 'Model failed to become ready' >&2
    exit 1
  fi
  sleep 2
done
endpoint=$(docker port "$container" 50052/tcp)
export RBFRT_TEST_PORT=${endpoint##*:}
export RBFRT_TARGET="$target"
export RBFRT_CONTAINER="$container"
timeout 180 cargo test --locked --lib tests::model_read_stream -- --exact --ignored --nocapture
timeout 180 cargo test --locked --test model -- --ignored --test-threads=1 --nocapture
