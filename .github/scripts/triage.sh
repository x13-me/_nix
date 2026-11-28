#!/usr/bin/env bash
# In-flow failure triage: render .github/prompt.md with the run context and
# run opencode (free opencode/* model, no API token) in this checkout so it
# can diagnose the failure and open a PR with the fix for human review.
# Runs while the job is failing; never masks the original build failure.
set -uo pipefail

repo="${GITHUB_WORKSPACE:-$PWD}"
cd "$repo"

git config user.name "github-actions[bot]"
git config user.email "github-actions[bot]@users.noreply.github.com"

nix shell nixpkgs#gettext -c envsubst \
  '$GITHUB_REPOSITORY $RUN_URL $RUN_ID $REF $SHA $JOB_NAME $FAILED_TARGETS' \
  < "$repo/.github/prompt.md" > /tmp/triage-prompt.md

# All opencode/* models are free and unauthenticated; they come and go, so
# validate the configured model against `opencode models` and fall back to
# another opencode/* model.
available_models="$(opencode models 2>/dev/null || true)"
pick_opencode_model() {
  printf '%s\n' "$available_models" | grep -E '^opencode/' | grep -vx "$1" | head -n 1
}
if ! printf '%s\n' "$available_models" | grep -qx "$OPENCODE_MODEL"; then
  echo "::warning::model '$OPENCODE_MODEL' is not in 'opencode models'; selecting an opencode/* model"
  OPENCODE_MODEL="$(pick_opencode_model "$OPENCODE_MODEL")"
  if [[ -z "$OPENCODE_MODEL" ]]; then
    echo "::error::no opencode/* model available"
    exit 0
  fi
  echo "selected model: $OPENCODE_MODEL"
fi

run_opencode() {
  timeout 60m opencode run --model "$1" "$(cat /tmp/triage-prompt.md)" --auto 2>&1 | tee "$repo/opencode-output.txt"
  return "${PIPESTATUS[0]}"
}

set +e
run_opencode "$OPENCODE_MODEL"
exit_code=$?
set -e

# If the model vanished between listing and running, retry once with a
# different opencode/* model.
if grep -q "Model unavailable" "$repo/opencode-output.txt"; then
  fallback="$(pick_opencode_model "$OPENCODE_MODEL")"
  if [[ -n "$fallback" ]]; then
    echo "::warning::model '$OPENCODE_MODEL' unavailable at runtime; retrying with '$fallback'"
    OPENCODE_MODEL="$fallback"
    set +e
    run_opencode "$OPENCODE_MODEL"
    exit_code=$?
    set -e
  fi
fi

echo "opencode exit code: $exit_code (job is already failing; this does not mask the build failure)"
