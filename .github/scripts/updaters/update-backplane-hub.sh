#!/usr/bin/env bash
# Bump pkgs/backplane-hub-versions.nix to the latest stable
# BackplaneWorks/Backplane release. Nightlies are marked prerelease upstream,
# so releases/latest always resolves to a stable tag. Tags are annotated, so
# the tag ref is dereferenced to its commit. Both fixed-output hashes
# (fetchFromGitHub source, cargo vendor) are discovered with the fakeHash
# loop: write the fake hash, build the target, parse the real hash from the
# "got:" line of the mismatch error, write it back. The hashes are
# platform-independent, so the x86_64-linux attr drives the loop on any
# runner. Shape mirrors update-helium.sh; the global `nix flake update` runs
# in update-lockfile.sh after all updaters, so this script does not repeat it.

repo="BackplaneWorks/Backplane"
api_base="https://api.github.com/repos/${repo}"

versions_file="pkgs/backplane-hub-versions.nix"
# 52 base32 chars: guaranteed to mismatch, so the build fails and reports the
# real hash in its error.
fake_hash="sha256-$(printf 'A%.0s' {1..52})="

ci=false
if echo "$@" | grep -qoE '(--ci)'; then
  ci=true
fi

only_check=false
if echo "$@" | grep -qoE '(--only-check)'; then
  only_check=true
fi

with_retry() {
  retries=5
  count=0
  output=""
  status=0

  while [ $count -lt $retries ]; do
    output=$("$@" 2>&1)
    status=$?

    if echo "$output" | grep -q 'Not Found'; then
      count=$((count + 1))
      echo "attempt $count/$retries: 404 Not Found encountered, retrying..." >&2
      sleep 1
    else
      echo "[TRACE] [cmd=$*] output: $output" 1>&2
      echo "$output" | tr -d '\000-\037'
      return $status
    fi
  done

  echo "max retries reached. last output: $output (cmd=$*)" >&2
  exit 1
}

get_latest_release() {
  echo "GETTING LATEST RELEASE" 1>&2
  if [ -n "$GH_TOKEN" ]; then
    echo "ATTEMPTING WITH TOKEN" 1>&2
    with_retry curl -s -H "Authorization: Bearer ${GH_TOKEN}" "${api_base}/releases/latest"
  else
    echo "GH_TOKEN NOT SET!!!!!" 1>&2
    with_retry curl -s "${api_base}/releases/latest"
  fi
}

parse_field() {
  field="$1"
  grep -o "\"${field}\": *\"[^\"]*\"" | head -1 | sed "s/\"${field}\": *\"//;s/\"$//"
}

check_api_response() {
  response="$1"
  message=$(echo "$response" | parse_field message)
  if [ -n "$message" ]; then
    echo "GitHub API error: $message" >&2
    exit 1
  fi
}

get_current_version() {
  grep -oE 'version = "[^"]+";' "$versions_file" | sed 's/version = "//;s/";//'
}

# Resolve a tag to the commit it points at. Backplane tags are annotated, so
# the ref points at a tag object that must be dereferenced once.
resolve_tag() {
  ref=$(with_retry curl -s "${api_base}/git/ref/tags/$1")
  check_api_response "$ref"
  sha=$(echo "$ref" | jq -r '.object.sha')
  type=$(echo "$ref" | jq -r '.object.type')
  if [ "$type" = "tag" ]; then
    obj=$(with_retry curl -s "${api_base}/git/tags/${sha}")
    check_api_response "$obj"
    sha=$(echo "$obj" | jq -r '.object.sha')
  fi
  echo "$sha"
}

write_versions_nix() {
  cat > "$versions_file" << EOF
{
  version = "$1";
  rev = "$2";
  hash = "$3";
  cargoHash = "$4";
}
EOF
}

# Build a flake target that is expected to fail on a fixed-output hash
# mismatch and print the real hash from the "got:" line of the error.
build_got_hash() {
  target="$1"
  if output=$(nix build --accept-flake-config --no-link ".#${target}" 2>&1); then
    echo "error: expected a hash mismatch building ${target}, but the build succeeded" >&2
    return 1
  fi
  got=$(echo "$output" | grep -oE 'got: +sha256-[A-Za-z0-9+/=]+' | head -1 | sed 's/got: *//')
  if [ -z "$got" ]; then
    echo "error: could not parse a 'got:' hash from the build output:" >&2
    echo "$output" >&2
    return 1
  fi
  echo "$got"
}

main() {
  set -e

  echo "Fetching latest Backplane release..."
  latest_release=$(get_latest_release)
  check_api_response "$latest_release"

  remote_tag=$(echo "$latest_release" | parse_field tag_name)

  if [ -z "$remote_tag" ] || [ "$remote_tag" = "null" ]; then
    echo "Error: could not parse tag_name from GitHub API response:" >&2
    echo "$latest_release" >&2
    exit 1
  fi

  # Tags are vX.Y.Z; the versions file carries the bare semver.
  remote_version=$(echo "$remote_tag" | sed 's/^v//')

  local_version=$(get_current_version)

  echo "Checking version... local=$local_version remote=$remote_version (tag=$remote_tag)"

  if [ "$local_version" = "$remote_version" ]; then
    echo "Local backplane-hub version is up to date"
    if $ci; then
      echo "should_update=false" >> "$GITHUB_OUTPUT"
    fi
    exit 0
  fi

  echo "Local backplane-hub version is outdated, updating from $local_version to $remote_version"

  if $only_check; then
    if $ci; then
      echo "should_update=true" >> "$GITHUB_OUTPUT"
    fi
    exit 0
  fi

  echo "Resolving tag ${remote_tag} to a commit..."
  new_rev=$(resolve_tag "$remote_tag")

  # If the hash loop dies midway, restore the original file so a half-written
  # fake hash is never left in the tree.
  original_versions=$(cat "$versions_file")
  trap 'echo "$original_versions" > "$versions_file"' ERR

  echo "Discovering hashes with the fakeHash loop..."
  write_versions_nix "$remote_version" "$new_rev" "$fake_hash" "$fake_hash"

  echo "Building src to learn the fetchFromGitHub hash..."
  new_hash=$(build_got_hash "packages.x86_64-linux.backplane-hub.src")
  write_versions_nix "$remote_version" "$new_rev" "$new_hash" "$fake_hash"

  echo "Building cargoDeps to learn the cargo vendor hash..."
  new_cargo_hash=$(build_got_hash "packages.x86_64-linux.backplane-hub.cargoDeps")
  write_versions_nix "$remote_version" "$new_rev" "$new_hash" "$new_cargo_hash"

  trap - ERR

  echo "Updated backplane-hub from $local_version to $remote_version"

  if $ci; then
    delimiter="EOF_$(date +%s)_$$"

    {
      echo "commit_message<<${delimiter}"
      echo "chore(update): backplane-hub to ${remote_version}"
      echo "${delimiter}"
      echo "should_update=true"
      echo "version=${remote_version}"
    } >> "$GITHUB_OUTPUT"
  fi
}

main
