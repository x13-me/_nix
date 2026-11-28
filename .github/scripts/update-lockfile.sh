#!/usr/bin/env bash
# Run `nix flake update`, report whether flake.lock changed via the `changed`
# step output, and leave the updated lock in the working tree (the caller
# uploads it as an artifact).
set -euo pipefail

# All flake inputs are public; no git auth needed.
nix flake update --accept-flake-config || echo "FAILED TO UPDATE AT LEAST ONE INPUT"
git diff --stat -- flake.lock || true

if git diff --quiet -- flake.lock; then
  echo "changed=false" >> "$GITHUB_OUTPUT"
else
  echo "changed=true" >> "$GITHUB_OUTPUT"
fi
