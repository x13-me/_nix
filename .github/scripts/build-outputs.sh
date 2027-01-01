#!/usr/bin/env bash
# Build every target in $TARGETS_JSON for $SYSTEM. On failure, write the
# failed target list to the `failed` step output and exit 1 (the caller's
# triage steps then run). All flake inputs are public; no git auth needed.
set -uo pipefail

repo="$(pwd -P)"

: "${SYSTEM:?SYSTEM is required}"
: "${TARGETS_JSON:?TARGETS_JSON is required}"
if ! jq -e . >/dev/null 2>&1 <<<"$TARGETS_JSON"; then
  echo "::error::TARGETS_JSON is not valid JSON" >&2
  exit 1
fi

failed_build=()

build_one() {
  local attr="$1" label="$2"
  echo "::group::nix build: ${attr}"
  nix build \
    ".#${attr}" \
    --keep-going \
    --print-build-logs \
    --accept-flake-config \
    --out-link "result-${label}" \
  || failed_build+=("$label")
  echo "::endgroup::"
}

# A nixosModule cannot be built directly; instantiate it in a minimal NixOS
# system and build that system's toplevel.
build_module() {
  local mod="$1"
  echo "::group::nix build: nixosModules.${mod} (as nixos toplevel)"
  local expr_file
  expr_file="$(mktemp /tmp/build-module-XXXXXX.nix)"
  cat > "$expr_file" <<EOF
let
  flake = builtins.getFlake "path:${repo}";
  # module smoke-build: any nixpkgs lib works, prefer the pinned stable input
  lib = (flake.inputs."nixpkgs-26_11" or flake.inputs.nixpkgs-unstable).lib;
in
(lib.nixosSystem {
  modules = [
    flake.nixosModules."${mod}"
    {
      system.stateVersion = "26.05";
      fileSystems."/".device = "/dev/null";
      fileSystems."/".fsType = "ext4";
      boot.loader.grub.devices = [ "/dev/null" ];
      users.users.user.isNormalUser = true;
      users.users.user.group = "user";
      users.groups.user = {};
      nixpkgs.hostPlatform = "${SYSTEM}";
      security.acme.acceptTerms = true;
    }
  ];
}).config.system.build.toplevel
EOF
  nix build \
    --impure \
    --no-link \
    --keep-going \
    --print-build-logs \
    --accept-flake-config \
    -f "$expr_file" \
  || failed_build+=("nixosModules.${mod}")
  echo "::endgroup::"
}

while IFS=$'\t' read -r kind name; do
  case "$kind" in
    packages)
      build_one "packages.${SYSTEM}.${name}" "pkg-${name}"
      ;;
    devShells)
      build_one "devShells.${SYSTEM}.${name}" "shell-${name}"
      ;;
    checks)
      build_one "checks.${SYSTEM}.${name}" "check-${name}"
      ;;
    nixosModules)
      build_module "$name"
      ;;
    formatter)
      [[ "$name" == "true" ]] || continue
      build_one "formatter.${SYSTEM}" "fmt-${SYSTEM}"
      ;;
    *)
      echo "::warning::Unknown target kind '${kind}', skipping '${name}'"
      ;;
  esac
done < <(printf '%s' "$TARGETS_JSON" | jq -r '
  .[] | to_entries[]
  | .key as $k
  | (if (.value | type) == "array" then .value[] else "true" end)
  | [$k, .] | @tsv
')

if [[ ${#failed_build[@]} -gt 0 ]]; then
  echo "::error::Build failed for: ${failed_build[*]}"
  if [[ -n "${GITHUB_OUTPUT:-}" ]]; then
    echo "failed=${failed_build[*]}" >> "$GITHUB_OUTPUT"
  fi
  exit 1
fi
