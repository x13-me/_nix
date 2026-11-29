#!/usr/bin/env bash
# Emit the build matrix (steps.matrix.outputs.matrix / has_targets) for the
# _nix flake: per system, all packages/devShells/checks/formatter (including
# outputs re-exported from shipped flakes), plus every nixosModules.<name>
# built once on x86_64-linux.
set -euo pipefail

# All flake inputs are public; no git auth needed.
SYSTEMS=("x86_64-linux" "aarch64-linux")

runner_for_system() {
  case "$1" in
    x86_64-linux)  echo "ubuntu-26.04" ;;
    aarch64-linux) echo "ubuntu-26.04-arm" ;;
    *) return 1 ;;
  esac
}

list_per_system() {
  local kind="$1" system="$2"
  nix eval --json \
    --no-write-lock-file \
    --accept-flake-config \
    ".#${kind}.${system}" \
    --apply 'builtins.attrNames' \
    2>/dev/null \
    | jq -r '.[]' \
    || true
}

has_formatter() {
  local system="$1"
  nix eval \
    --no-write-lock-file \
    --accept-flake-config \
    ".#formatter.${system}.drvPath" \
    >/dev/null 2>&1
}

entries=()

# nixosModules is not system-scoped; build each module once on x86_64-linux
mods=$(nix eval --json \
  --no-write-lock-file \
  --accept-flake-config \
  '.#nixosModules' \
  --apply 'builtins.attrNames' \
  | jq -c '.')
echo "nixosModules: $mods"
entries+=("$(jq -nc --argjson m "$mods" \
  '{name:"modules", system:"x86_64-linux", runner:"ubuntu-26.04", targets:[{nixosModules:$m}]}')")

for system in "${SYSTEMS[@]}"; do
  runner="$(runner_for_system "$system")"

  pkgs=$(list_per_system packages "$system" | jq -cR . | jq -cs .)
  shells=$(list_per_system devShells "$system" | jq -cR . | jq -cs .)
  checks=$(list_per_system checks "$system" | jq -cR . | jq -cs .)

  targets=$(jq -nc \
    --argjson p "$pkgs" \
    --argjson s "$shells" \
    --argjson c "$checks" \
    --argjson f "$(has_formatter "$system" && echo true || echo false)" \
    '[ (if ($p | length) > 0 then {packages: $p} else empty end),
       (if ($s | length) > 0 then {devShells: $s} else empty end),
       (if ($c | length) > 0 then {checks: $c} else empty end),
       (if $f then {formatter: true} else empty end) ]')

  [[ "$(printf '%s' "$targets" | jq 'length')" == "0" ]] && continue

  entries+=("$(jq -nc \
    --arg name "$system" \
    --arg system "$system" \
    --arg runner "$runner" \
    --argjson targets "$targets" \
    '{name:$name, system:$system, runner:$runner, targets:$targets}')")
done

matrix=$(printf '%s\n' "${entries[@]}" | jq -sc '{include: .}')
echo "$matrix"

count=$(printf '%s' "$matrix" | jq '.include | length')
echo "matrix=${matrix}" >> "$GITHUB_OUTPUT"
if [[ "$count" -gt 0 ]]; then
  echo "has_targets=true" >> "$GITHUB_OUTPUT"
else
  echo "has_targets=false" >> "$GITHUB_OUTPUT"
fi
