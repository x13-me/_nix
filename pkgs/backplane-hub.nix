# Backplane hub built from source. Versions/hashes live in
# ./backplane-hub-versions.nix (bumped by
# .github/scripts/updaters/update-backplane-hub.sh). Carries a vendored patch
# (./backplane-hub-vibe.patch) adding Mistral Vibe as an agent; re-base it
# when the upstream pin moves.
{
  pkgs,
  system,
  lib,
}:
let
  data = import ./backplane-hub-versions.nix;
  hub = pkgs.rustPlatform.buildRustPackage {
    pname = "backplane-hub";
    version = data.version;

    src = pkgs.fetchFromGitHub {
      owner = "BackplaneWorks";
      repo = "Backplane";
      rev = data.rev;
      hash = data.hash;
    };

    # Vendored patch: Mistral Vibe as a Backplane agent (provider "vibe",
    # cli vibe-acp). Applied at the source root before postPatch.
    patches = [
      ./backplane-hub-vibe.patch
    ];

    # The cargo workspace root is native/host, not the repo root. cargoRoot is
    # used for vendoring and lock validation; the build hook cds into
    # buildAndTestSubdir (target/ stays at the source root).
    cargoRoot = "native/host";
    buildAndTestSubdir = "native/host";

    # Upstream's native/host/.cargo/config.toml adds -C link-arg=-fuse-ld=mold
    # for faster links; mold is not available in the nix build environment, so
    # the link fails. Drop the rustflags (the linker key is already overridden
    # by the nix rustc wrapper). --replace-fail keeps upstream edits loud.
    postPatch = ''
      substituteInPlace native/host/.cargo/config.toml \
        --replace-fail 'rustflags = ["-C", "link-arg=-fuse-ld=mold"]' 'rustflags = []'
    '';

    cargoHash = data.cargoHash;

    # The workspace carries a very large inline test suite; compiling it would
    # roughly double build time. Tests belong to CI, not the package build.
    doCheck = false;

    # Plain cargo build, without cargo-auditable instrumentation.
    auditable = false;

    meta = {
      description = "Backplane headless hub, built from source";
      homepage = "https://github.com/BackplaneWorks/Backplane";
      license = lib.licenses.mit;
      mainProgram = "backplane-hub";
      platforms = [
        "x86_64-linux"
        "aarch64-linux"
      ];
    };
  };
in
{
  backplane-hub = hub;
}
