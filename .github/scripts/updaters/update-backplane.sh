#!/usr/bin/env bash
# Bump pkgs/backplane-versions.nix to the latest stable BackplaneWorks/Backplane
# release. Nightlies are marked prerelease upstream, so releases/latest always
# resolves to a stable tag. Both tarball hashes are discovered with
# `nix store prefetch-file` (platform-independent, so no build is needed).
# The global `nix flake update` runs in update-lockfile.sh after all updaters,
# so this script does not repeat it.

repo="BackplaneWorks/Backplane"
api_base="https://api.github.com/repos/${repo}"
download_base="https://github.com/${repo}/releases/download"

versions_file="pkgs/backplane-versions.nix"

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

prefetch() {
  nix store prefetch-file --hash-type sha256 --json "$1" | jq -r '.hash'
}

write_versions_nix() {
  cat > "$versions_file" << EOF
{
  version = "$1";
  systems = {
    aarch64-linux = {
      url = "$2";
      hash = "$3";
    };
    x86_64-linux = {
      url = "$4";
      hash = "$5";
    };
  };
}
EOF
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
    echo "Local backplane version is up to date"
    if $ci; then
      echo "should_update=false" >> "$GITHUB_OUTPUT"
    fi
    exit 0
  fi

  echo "Local backplane version is outdated, updating from $local_version to $remote_version"

  if $only_check; then
    if $ci; then
      echo "should_update=true" >> "$GITHUB_OUTPUT"
    fi
    exit 0
  fi

  base_url="${download_base}/${remote_tag}/backplane-${remote_tag}"

  echo "Prefetching new hashes..."
  new_aarch64_url="${base_url}-linux-arm64-native.tar.gz"
  new_x86_64_url="${base_url}-linux-x64-native.tar.gz"
  new_aarch64_hash=$(prefetch "$new_aarch64_url")
  new_x86_64_hash=$(prefetch "$new_x86_64_url")

  echo "Updating ${versions_file}..."
  write_versions_nix \
    "$remote_version" \
    "$new_aarch64_url" "$new_aarch64_hash" \
    "$new_x86_64_url" "$new_x86_64_hash"

  echo "Updated backplane from $local_version to $remote_version"

  if $ci; then
    delimiter="EOF_$(date +%s)_$$"

    {
      echo "commit_message<<${delimiter}"
      echo "chore(update): backplane to ${remote_version}"
      echo "${delimiter}"
      echo "should_update=true"
      echo "version=${remote_version}"
    } >> "$GITHUB_OUTPUT"
  fi
}

main
