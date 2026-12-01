#!/usr/bin/env bash
# Run the shipped projects' updaters (they bump pkgs/*-versions.nix), then
# `nix flake update`, report whether anything changed via the `changed` step
# output, and leave the changes in the working tree (the caller uploads
# flake.lock + pkgs as an artifact).
set -euo pipefail

# All flake inputs are public; no git auth needed.

for updater in .github/scripts/update-*.sh; do
  [[ -e "$updater" ]] || continue
  # This driver matches update-*.sh too; never run it as an updater or the
  # loop recurses into itself until the job times out.
  if [[ "$updater" == */update-lockfile.sh ]]; then
    continue
  fi
  echo "::group::running $updater"
  bash "$updater" || echo "::warning::$updater failed"
  echo "::endgroup::"
done

nix flake update --accept-flake-config || echo "FAILED TO UPDATE AT LEAST ONE INPUT"
git diff --stat -- flake.lock pkgs || true

if git diff --quiet -- flake.lock pkgs; then
  echo "changed=false" >> "$GITHUB_OUTPUT"
else
  echo "changed=true" >> "$GITHUB_OUTPUT"
fi
