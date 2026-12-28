#!/usr/bin/env bash
# Run the shipped projects' updaters in .github/scripts/updaters/ (they bump
# pkgs/*-versions.nix), then `nix flake update`, report whether anything changed
# via the `changed` step output, and leave the changes in the working tree (the
# caller uploads flake.lock + pkgs as an artifact).
set -euo pipefail

# All flake inputs are public; no git auth needed.

for updater in .github/scripts/updaters/*.sh; do
  [[ -e "$updater" ]] || continue
  echo "::group::running $updater"
  bash "$updater" || echo "::warning::$updater failed"
  echo "::endgroup::"
done

nix flake update --accept-flake-config || echo "FAILED TO UPDATE AT LEAST ONE INPUT"
git diff --stat -- flake.lock pkgs || true

if git status --porcelain -- flake.lock pkgs | grep -q .; then
  changed=true
else
  changed=false
fi
echo "changed=${changed}"
if [[ -n "${GITHUB_OUTPUT:-}" ]]; then
  echo "changed=${changed}" >> "$GITHUB_OUTPUT"
fi
