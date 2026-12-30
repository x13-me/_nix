# Stateless permission decision translator. Bend owns the CLI shape,
# route selection and exit policy; a Rust staticlib owns strict JSON
# config, credential files, blocking HTTPS with timeouts and byte caps.
# The pinned Bend release archive is fetched here so this package keeps
# the repo's { pkgs, system, lib } convention without a new flake input.
{
  pkgs,
  system,
  lib,
}:
let
  data = import ./versions.nix;
  archive = data.bend.systems.${system};

  # Keep local Cargo and build-script outputs out of the source snapshots.
  sourceFilter =
    path: _type:
    !(builtins.elem (baseNameOf path) [
      "bin"
      "build"
      "default.nix"
      "target"
      "versions.nix"
    ]);

  bend = pkgs.stdenv.mkDerivation {
    pname = "bend";
    inherit (data.bend) version;

    src = pkgs.fetchurl {
      url = "https://github.com/bendlang/bend/releases/download/v${data.bend.version}/bend-${data.bend.version}-${archive.target}.tar.gz";
      inherit (archive) hash;
    };

    nativeBuildInputs = [
      pkgs.autoPatchelfHook
      pkgs.makeWrapper
    ];

    dontBuild = true;
    dontStrip = true;

    installPhase = ''
      mkdir -p $out/libexec/bend $out/bin
      cp -r . $out/libexec/bend
      makeWrapper $out/libexec/bend/bin/bend $out/bin/bend \
        --prefix PATH : "${pkgs.lib.makeBinPath [ pkgs.clang ]}"
    '';
  };

  # The Rust static library, built with its own cargo vendor derivation so
  # the pinned deps are hash-verified. reqwest's rustls feature selects the
  # aws-lc-rs provider, whose aws-lc builds with cmake.
  rust = pkgs.rustPlatform.buildRustPackage {
    pname = "decide-rust";
    inherit (data) version;

    src = builtins.filterSource sourceFilter ./src/rust;
    cargoHash = "sha256-fZ7aMktbVM4CRGXDUCGXnar/v7+9NU7onBLBimK2qMs=";

    nativeBuildInputs = [ pkgs.cmake ];
    nativeCheckInputs = [ pkgs.cacert ];

    # Keep aws-lc vendored so the static library is self-contained.
    # The final derivation runs the local-mock CLI suite separately.
    doCheck = true;
    dontCargoUseSystemLibs = true;

    meta = {
      description = "Rust static library of the decide decision translator";
      platforms = [
        "aarch64-linux"
        "x86_64-linux"
      ];
    };
  };
in
{
  decide = pkgs.stdenv.mkDerivation {
    pname = "decide";
    inherit (data) version;

    src = builtins.filterSource sourceFilter ./.;

    nativeBuildInputs = [
      bend
      pkgs.clang
      pkgs.rustc
    ];
    nativeCheckInputs = [ pkgs.cacert ];

    doCheck = true;
    dontConfigure = true;

    buildPhase = ''
      runHook preBuild
      export BEND=${bend}/bin/bend
      export CLANGWRAP=${pkgs.clang}/bin
      export OUT=build
      export RUSTC=${pkgs.rustc}/bin/rustc
      export RUSTLIB=${rust}/lib/libtranslator.a
      export TESTS=1
      bash build.sh
      runHook postBuild
    '';

    checkPhase = ''
      runHook preCheck
      ./build/policy-driver ./build/decide
      runHook postCheck
    '';

    installPhase = ''
      runHook preInstall
      install -Dm755 build/decide $out/bin/decide
      ln -s decide $out/bin/decide-stdio
      ln -s decide $out/bin/decide-routes
      runHook postInstall
    '';

    meta = {
      description = "Stateless permission decision translator (Bend CLI policy, Rust core)";
      mainProgram = "decide";
      platforms = [
        "aarch64-linux"
        "x86_64-linux"
      ];
    };
  };
}
