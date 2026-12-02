#!/bin/sh
# Spec 053 P-3 on a copy of a real volume, in a Kubernetes namespace of its
# own: the same three questions as p3-hop.sh, asked of a store a patched
# release wrote over its whole life rather than of a fresh first boot.
#
#   p3-hop-k8s.sh <namespace> <source-pvc> <cell-image> <bin-dir>
#
# <source-pvc> is the restored copy; it is never mounted writable and never
# served. Every run is on a copy of it, made in the namespace:
#
#   base    the cell's own image (patched Rauthy) on a copy: the baseline state
#   hop     a copy of base after the baseline stop: 0.37.2, then 0.38.0
#   direct  a copy of base: 0.38.0 straight on the patched store, then
#           0.37.2 on what that left, to learn whether an accidental direct
#           start costs the volume or only the boot
#
# <bin-dir> holds rauthy-0.37.2 and rauthy-0.38.0 (linux/amd64, copied from
# the upstream images' /app/rauthy) and the two shim-* scripts beside this
# file; they are uploaded to a `p3-tools` PVC mounted at /opt/up. Each Rauthy
# runs under the cell's own supervisor through RAHI_RAUTHY_BIN, so it sees
# the environment, configuration and working directory the cell renders.
#
# The namespace must already hold the Secrets `ghcr-pull` and `rahi-keys` and
# the ConfigMap `p3-cell-config` (the cell's configuration with every
# object-store key removed, so no run can reach the production bucket).
# Needs kubectl (KUBECONFIG set), curl, jq and dig. Prints PASS or FAIL per check;
# logs land in $P3_OUT (default: a new directory under ${TMPDIR:-/tmp}).
set -eu

ns="${1:?usage: p3-hop-k8s.sh <namespace> <source-pvc> <cell-image> <bin-dir>}"
src="${2:?source pvc}"
image="${3:?cell image}"
bins="${4:?bin dir}"
out="${P3_OUT:-$(mktemp -d "${TMPDIR:-/tmp}/p3-k8s.XXXXXX")}"
storage_class="${P3_STORAGE_CLASS:-hcloud-volumes}"
size="${P3_SIZE:-10Gi}"
failures=0
k() { kubectl -n "$ns" "$@"; }
say() { printf '%s\n' "$*" >&2; }
# A value with no line break in it, so it can be one header or one argument.
one_line() { [ "$(printf '%s' "$1" | wc -l | tr -d ' ')" = 0 ] && ! printf '%s' "$1" | grep -q "$(printf '\r')"; }
pass() { say "PASS  $1"; }

# Every value below reaches a generated manifest, so each is checked against
# its own grammar before any YAML is written: no newline, no quote, no flow
# punctuation can reach a pod spec.
dns_label() { printf '%s' "$1" | grep -Eq '^[a-z0-9]([-a-z0-9]{0,61}[a-z0-9])?$'; }
image_ref() { printf '%s' "$1" | grep -Eq '^[A-Za-z0-9][A-Za-z0-9._/:@-]{0,254}$'; }
quantity() { printf '%s' "$1" | grep -Eq '^[0-9]+(Ki|Mi|Gi|Ti)$'; }
case "$(printf '%s%s%s%s%s' "$ns" "$src" "$image" "$storage_class" "$size" | wc -l | tr -d ' ')" in
  0) ;;
  *) say "an argument carries a newline; refusing"; exit 2 ;;
esac
dns_label "$ns" || { say "namespace '$ns' is not a DNS label; refusing"; exit 2; }
dns_label "$src" || { say "source pvc '$src' is not a DNS label; refusing"; exit 2; }
image_ref "$image" || { say "cell image '$image' is not an image reference; refusing"; exit 2; }
dns_label "$storage_class" || { say "storage class '$storage_class' is not a DNS label; refusing"; exit 2; }
quantity "$size" || { say "size '$size' is not a binary quantity such as 10Gi; refusing"; exit 2; }
fail() { say "FAIL  $1"; failures=$((failures + 1)); }
say "logs: $out"

for f in rauthy-0.37.2 rauthy-0.38.0 shim-0.37.2 shim-0.38.0; do
  [ -f "$bins/$f" ] || { say "missing $bins/$f"; exit 3; }
done
k get secret ghcr-pull rahi-keys >/dev/null
k get configmap p3-cell-config >/dev/null
if k get configmap p3-cell-config -o json | jq -e '.data | keys[] | select(test("OBJECT_STORE"))' >/dev/null; then
  say "p3-cell-config carries an object-store key; refusing"; exit 2
fi

pvc() {
  k apply -f - >/dev/null <<EOF
apiVersion: v1
kind: PersistentVolumeClaim
metadata: { name: $1 }
spec:
  accessModes: [ReadWriteOnce]
  storageClassName: $storage_class
  resources: { requests: { storage: $2 } }
EOF
}

# A short-lived root pod mounting the given claims; runs `cmd` and is removed.
with_pod() {
  name="$1"; mounts="$2"; cmd="$3"
  vols=""; vm=""
  for m in $mounts; do
    claim="${m%%:*}"; rest="${m#*:}"; path="${rest%%:*}"; ro="${rest#*:}"
    vols="$vols    - { name: $claim, persistentVolumeClaim: { claimName: $claim, readOnly: $ro } }
"
    vm="$vm        - { name: $claim, mountPath: $path, readOnly: $ro }
"
  done
  k delete pod "$name" --ignore-not-found --wait >/dev/null
  k apply -f - >/dev/null <<EOF
apiVersion: v1
kind: Pod
metadata: { name: $name }
spec:
  restartPolicy: Never
  containers:
    - name: c
      image: debian:bookworm-slim
      command: ["sh", "-c", "sleep 3600"]
      securityContext: { runAsUser: 0 }
      volumeMounts:
$vm  volumes:
$vols
EOF
  k wait --for=condition=Ready "pod/$name" --timeout=300s >/dev/null
  k exec "$name" -- sh -c "$cmd"
  k delete pod "$name" --wait >/dev/null
}

copy_pvc() {
  pvc "$2" "$size"
  with_pod "p3-copy-$2" "$1:/from:true $2:/to:false" 'cp -a /from/. /to/ && sync'
}

# Every pod here runs on a copy of production identity and configuration,
# so the namespace gets no egress at all: not the internet, not the bucket,
# not cluster DNS, not the API server, not the production cell. Image pulls
# are the node's, not a pod's, and port-forward enters through the kubelet,
# so neither needs a rule. The policy is applied first and then proven: a
# probe pod must fail every connection below, or the run stops before any
# copy of the volume is served.
k apply -f - >/dev/null <<'EOF'
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata: { name: p3-deny-egress }
spec:
  podSelector: {}
  policyTypes: [Egress]
  egress: []
EOF
# targets: "<label> <ip> <port>" per line; P3_EGRESS_TARGETS replaces the
# list, P3_EGRESS_EXTRA adds lines (the production cell's pod IP, say).
if [ -z "${P3_EGRESS_TARGETS:-}" ]; then
  object_store_ip="$(dig +short nbg1.your-objectstorage.com 2>/dev/null | tail -1)"
  [ -n "$object_store_ip" ] || { say "the object store's address did not resolve; set P3_EGRESS_TARGETS to name it, or the deny-all check is unproven"; exit 2; }
fi
egress_targets="${P3_EGRESS_TARGETS:-internet 1.1.1.1 443
object-store ${object_store_ip:-} 443
cluster-dns 10.43.0.10 53
api-server 10.43.0.1 443}"
[ -z "${P3_EGRESS_EXTRA:-}" ] || egress_targets="$egress_targets
$P3_EGRESS_EXTRA"
k delete pod p3-egress-probe --ignore-not-found --wait >/dev/null
k apply -f - >/dev/null <<'EOF'
apiVersion: v1
kind: Pod
metadata: { name: p3-egress-probe }
spec:
  restartPolicy: Never
  containers:
    - { name: c, image: "debian:bookworm-slim", command: ["sh", "-c", "sleep 600"] }
EOF
k wait --for=condition=Ready pod/p3-egress-probe --timeout=300s >/dev/null
reached=0
printf '%s\n' "$egress_targets" > "$out/egress-targets.txt"
valid_ipv4() {
  case "$1" in *[!0-9.]*|.*|*.|*..*) return 1 ;; esac
  oldifs=$IFS; IFS=.; set -- $1; IFS=$oldifs
  [ $# -eq 4 ] || return 1
  for octet in "$@"; do
    case "$octet" in ''|0?*) [ "$octet" = 0 ] || return 1 ;; esac
    [ ${#octet} -le 3 ] && [ "$octet" -le 255 ] || return 1
  done
}
valid_port() {
  case "$1" in ''|*[!0-9]*|0*) return 1 ;; esac
  [ ${#1} -le 5 ] && [ "$1" -le 65535 ]
}
while read -r label ip port; do
  [ -n "${ip:-}" ] || { say "egress target $label has no address; refusing"; exit 2; }
  # The address and port reach a remote shell as text: accept only a dotted
  # IPv4 address and a decimal port, nothing a shell could read as code.
  valid_ipv4 "$ip" || { say "egress target $label: '$ip' is not a dotted IPv4 address; refusing"; exit 2; }
  valid_port "${port:-}" || { say "egress target $label: '${port:-}' is not a port in 1-65535; refusing"; exit 2; }
  if k exec p3-egress-probe -- timeout 5 bash -c "</dev/tcp/$ip/$port" 2>/dev/null; then
    say "egress REACHED $label $ip:$port"; reached=1
    echo "reached $label $ip:$port" >> "$out/egress.txt"
  else
    echo "blocked $label $ip:$port" >> "$out/egress.txt"
  fi
done < "$out/egress-targets.txt"
if k exec p3-egress-probe -- timeout 5 getent hosts example.com >/dev/null 2>&1; then
  say "egress REACHED dns lookup"; reached=1; echo "reached dns lookup example.com" >> "$out/egress.txt"
else
  echo "blocked dns lookup example.com" >> "$out/egress.txt"
fi
k delete pod p3-egress-probe --wait >/dev/null
if [ "$reached" -ne 0 ]; then fail "deny-all egress does not hold in $ns (see the REACHED lines above)"; say "refusing to serve a copy with egress open"; exit 2; fi
pass "deny-all egress holds in $ns ($(wc -l < "$out/egress.txt" | tr -d ' ') targets blocked)"

# Upload the binaries once.
pvc p3-tools 10Gi
k delete pod p3-loader --ignore-not-found --wait >/dev/null
k apply -f - >/dev/null <<EOF
apiVersion: v1
kind: Pod
metadata: { name: p3-loader }
spec:
  restartPolicy: Never
  containers:
    - name: c
      image: debian:bookworm-slim
      command: ["sh", "-c", "sleep 3600"]
      volumeMounts: [{ name: tools, mountPath: /opt/up }]
  volumes: [{ name: tools, persistentVolumeClaim: { claimName: p3-tools } }]
EOF
k wait --for=condition=Ready pod/p3-loader --timeout=300s >/dev/null
for f in rauthy-0.37.2 rauthy-0.38.0 shim-0.37.2 shim-0.38.0; do k cp "$bins/$f" "p3-loader:/opt/up/$f"; done
k exec p3-loader -- sh -c 'chmod 0755 /opt/up/* && sha256sum /opt/up/rauthy-*' >&2
k delete pod p3-loader --wait >/dev/null

# The cell, as the production StatefulSet runs it, on `claim`.
start_cell() {
  name="$1"; claim="$2"; bin="$3"
  rb=""
  [ -n "$bin" ] && rb="        - { name: RAHI_RAUTHY_BIN, value: /opt/up/$bin }"
  k delete pod "$name" --ignore-not-found --wait >/dev/null
  k apply -f - >/dev/null <<EOF
apiVersion: v1
kind: Pod
metadata: { name: $name, labels: { app.kubernetes.io/name: p3-cell } }
spec:
  hostname: statecraft-cell-0
  subdomain: statecraft-cell-hl
  restartPolicy: Never
  terminationGracePeriodSeconds: 60
  securityContext: { runAsNonRoot: true, runAsUser: 10001, runAsGroup: 10001, fsGroup: 10001, fsGroupChangePolicy: OnRootMismatch }
  imagePullSecrets: [{ name: ghcr-pull }]
  containers:
    - name: cell
      image: $image
      envFrom: [{ configMapRef: { name: p3-cell-config } }]
      env:
$rb
        - { name: P3_RUN, value: "$name" }
      readinessProbe: { httpGet: { path: /readyz, port: 8443 }, periodSeconds: 5 }
      resources: { requests: { cpu: 250m, memory: 512Mi }, limits: { memory: 2Gi } }
      volumeMounts:
        - { name: data, mountPath: /data }
        - { name: keys, mountPath: /data/keys, readOnly: true }
        - { name: tools, mountPath: /opt/up, readOnly: true }
  volumes:
    - { name: data, persistentVolumeClaim: { claimName: $claim } }
    - { name: keys, secret: { secretName: rahi-keys, defaultMode: 0400 } }
    - { name: tools, persistentVolumeClaim: { claimName: p3-tools, readOnly: true } }
EOF
}

ready_within() {
  name="$1"; seconds="$2"; i=0
  while [ "$i" -lt "$seconds" ]; do
    phase="$(k get pod "$name" -o jsonpath='{.status.phase}' 2>/dev/null || true)"
    case "$phase" in Succeeded|Failed) return 1 ;; esac
    if [ "$(k get pod "$name" -o jsonpath='{.status.containerStatuses[0].ready}' 2>/dev/null)" = "true" ]; then return 0; fi
    sleep 2; i=$((i + 2))
  done
  return 1
}

# Keys, clients and users, read through a port-forward with the rendered
# bootstrap API key.
state() {
  name="$1"
  # The env file is chosen inside the pod, in one single-quoted script:
  # nothing the pod prints is interpolated into a later command.
  key="$(k exec "$name" -- sh -c '
    envf=""
    for f in /data/rauthy-env/rauthy.env /data/rauthy/rauthy.env; do
      [ -f "$f" ] && { envf="$f"; break; }
    done
    [ -n "$envf" ] || exit 1
    BOOTSTRAP_API_KEY=$(sed -n "s/^BOOTSTRAP_API_KEY=//p" "$envf" | tr -d "\"")
    BOOTSTRAP_API_KEY_SECRET=$(sed -n "s/^BOOTSTRAP_API_KEY_SECRET=//p" "$envf" | tr -d "\"")
    n=$(printf %s "$BOOTSTRAP_API_KEY" | base64 -d | sed -n "s/.*\"name\":\"\([^\"]*\)\".*/\1/p")
    printf "API-Key %s\$%s" "$n" "$BOOTSTRAP_API_KEY_SECRET"')" || return 1
  port=$((20000 + $$ % 10000))
  k port-forward "pod/$name" "$port:8443" >/dev/null 2>&1 &
  pf=$!
  # Wait for the forward itself, up to 30 s, so a slow forward reads as
  # what it is and never as a failed hop.
  i=0
  until curl -s -o /dev/null --max-time 2 "http://127.0.0.1:$port/"; do
    i=$((i + 1))
    if [ "$i" -ge 30 ] || ! kill -0 "$pf" 2>/dev/null; then
      kill "$pf" 2>/dev/null
      say "the port-forward to $name never answered; the hop's state was not read"
      return 1
    fi
    sleep 1
  done
  host="$(k get configmap p3-cell-config -o jsonpath='{.data.RAHI_PUBLIC_URL}' | sed 's|^https\{0,1\}://||; s|/.*||')"
  # Both header values come from the cluster, so each is checked before it
  # reaches curl: one line, a host name with an optional port, and an API
  # key of visible ASCII. No CR, LF or space can start another header.
  one_line "$host" && printf '%s' "$host" | grep -Eq '^[A-Za-z0-9.-]+(:[0-9]{1,5})?$' \
    || { kill "$pf" 2>/dev/null; say "RAHI_PUBLIC_URL's host is not a host name; refusing"; return 1; }
  one_line "$key" && printf '%s' "$key" | grep -Eq '^API-Key [!-~]+$' \
    || { kill "$pf" 2>/dev/null; say "the bootstrap API key is not one header value; refusing"; return 1; }
  hdr="Host: $host"
  {
    curl -fsS -H "$hdr" -H "X-Forwarded-Proto: https" "http://127.0.0.1:$port/auth/v1/oidc/certs" | jq -c '[.keys[].kid] | sort'
    curl -fsS -H "$hdr" -H "X-Forwarded-Proto: https" -H "Authorization: $key" "http://127.0.0.1:$port/auth/v1/clients" | jq -c '[.[].id] | sort'
    curl -fsS -H "$hdr" -H "X-Forwarded-Proto: https" -H "Authorization: $key" "http://127.0.0.1:$port/auth/v1/users" | jq -c '[.[].id] | sort'
  } || { kill "$pf" 2>/dev/null; return 1; }
  kill "$pf" 2>/dev/null || true
}

# Serve `claim` once: ready, read state, SIGTERM PID 1 (the supervisor), and
# report its exit code. Echoes the state; returns 1 when it never got ready.
serve_once() {
  label="$1"; claim="$2"; bin="$3"; name="p3-$label"
  start_cell "$name" "$claim" "$bin"
  if ! ready_within "$name" 300; then
    k logs "$name" > "$out/$label.log" 2>&1 || true
    k get pod "$name" -o jsonpath='{.status.containerStatuses[0].state}' > "$out/$label.state" 2>&1 || true
    say "$label: not ready; state $(cat "$out/$label.state"); log tail:"; tail -25 "$out/$label.log" >&2
    k delete pod "$name" --ignore-not-found --wait >/dev/null
    return 1
  fi
  if ! st="$(state "$name")"; then
    say "$label: ready, but its state could not be read"
    k logs "$name" > "$out/$label.log" 2>&1 || true
    k delete pod "$name" --wait >/dev/null
    return 1
  fi
  k exec "$name" -- kill -TERM 1
  k wait --for=jsonpath='{.status.phase}'=Succeeded "pod/$name" --timeout=90s >/dev/null 2>&1 || true
  code="$(k get pod "$name" -o jsonpath='{.status.containerStatuses[0].state.terminated.exitCode}')"
  k logs "$name" > "$out/$label.log" 2>&1 || true
  k delete pod "$name" --wait >/dev/null
  say "$label: stopped with exit $code"
  printf '%s\n' "$st"
}

# 1. Baseline: the cell's own image on a copy.
copy_pvc "$src" p3-base
before="$(serve_once patched p3-base "")" || { fail "the patched cell did not become ready on the copy"; exit 1; }
say "patched state:"; say "$before"
printf '%s\n' "$before" > "$out/state-patched.txt"
with_pod p3-check-base "p3-base:/data:true" 'ls -l /data/stop.json; find /data -path "*state_machine/lock"' >&2 || true

# 2. The hop.
copy_pvc p3-base p3-hop
if after37="$(serve_once up-0.37.2 p3-hop shim-0.37.2)"; then
  if [ "$after37" = "$before" ]; then pass "0.37.2 opens the real patched store with keys, clients and users unchanged"
  else fail "0.37.2 opened the real patched store but its state differs"; say "$after37"; fi
  if after38="$(serve_once up-0.38.0-after-hop p3-hop shim-0.38.0)"; then
    if [ "$after38" = "$before" ]; then pass "0.38.0 opens the store 0.37.2 left, state unchanged"
    else fail "0.38.0 opened the hopped store but its state differs"; say "$after38"; fi
  else
    fail "0.38.0 did not become ready on the store 0.37.2 left"
  fi
else
  fail "0.37.2 did not become ready on the real patched store"
fi

# 3. The control: 0.38.0 straight on the patched store, then 0.37.2 after it.
copy_pvc p3-base p3-direct
if serve_once up-0.38.0-direct p3-direct shim-0.38.0 >/dev/null; then
  fail "0.38.0 opened the real patched store directly: the hop is not required"
else
  pass "0.38.0 does not start on the real patched store (the crossing must enforce the order)"
  grep -h -i -E "memory allocation|panicked|error" "$out/up-0.38.0-direct.log" | tail -5 >&2 || true
  if after_direct="$(serve_once up-0.37.2-after-direct p3-direct shim-0.37.2)"; then
    if [ "$after_direct" = "$before" ]; then pass "a failed direct 0.38.0 start leaves the store crossable: 0.37.2 opens it unchanged"
    else fail "after a failed direct 0.38.0 start, 0.37.2 opens a different state"; say "$after_direct"; fi
  else
    fail "after a failed direct 0.38.0 start, 0.37.2 no longer opens the store"
  fi
fi

say "failures: $failures (logs: $out)"
[ "$failures" -eq 0 ]
