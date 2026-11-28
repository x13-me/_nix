# CI failure triage

Repo: $GITHUB_REPOSITORY.
Failed run: $RUN_URL (run_id $RUN_ID), ref $REF, sha $SHA,
job "$JOB_NAME". Failed targets: $FAILED_TARGETS.

1. Read the failing logs: gh run view $RUN_ID --log-failed
   (GH_TOKEN is set).
2. You are already in the repo checkout at the failing sha;
   reproduce with nix if useful.
3. Find the root cause in flake.nix or 0/ and implement a
   minimal fix. Do NOT modify flake.lock (CI owns it).
4. Do NOT push to branch $REF directly. Instead run
   git checkout -b ci/opencode-fix-$RUN_ID, commit the fix
   there, push that branch (the checkout keeps GITHUB_TOKEN
   credentials; this job has contents: write), and open a PR
   against $REF with gh pr create --base $REF --title
   "ci: fix (short description)" --body "...". The PR body
   must include the failed run URL, the failed targets, the
   root cause, and the fix. A human will review and approve
   it.

Once the PR is merged, the next scheduled run (every 30 min)
rebuilds everything and pushes the lockfile only if green.
End with a summary of the root cause, the fix, and the PR
URL.
