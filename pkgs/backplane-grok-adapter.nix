{
  pkgs,
  system,
  lib,
}:
let
  data = import ./backplane-grok-adapter-versions.nix;
  archive = data.bend.systems.${system};

  bend = pkgs.stdenv.mkDerivation {
    pname = "bend";
    version = data.bend.version;

    src = pkgs.fetchurl {
      url = "https://github.com/bendlang/bend/releases/download/v${data.bend.version}/bend-${data.bend.version}-${archive.target}.tar.gz";
      hash = archive.hash;
    };

    nativeBuildInputs = [ pkgs.autoPatchelfHook ];

    dontBuild = true;
    dontStrip = true;

    installPhase = ''
      mkdir -p $out/libexec/bend $out/bin
      cp -r . $out/libexec/bend
      ln -s $out/libexec/bend/bin/bend $out/bin/bend
    '';
  };
in
{
  backplane-grok-adapter = pkgs.stdenv.mkDerivation {
    pname = "backplane-grok-adapter";
    version = data.version;

    src = ./backplane-grok-adapter/src;

    nativeBuildInputs = [
      bend
      pkgs.clang
      pkgs.rustc
    ];

    env.GROK_ADAPTER_ENGINE_VERSION = data.engineVersion;

    dontConfigure = true;

    buildPhase = ''
      runHook preBuild
      rustc --edition 2021 -O -C panic=abort --crate-type staticlib \
        adapter.rs -o libadapter.a
      bend main.bend -o grok.c
      clang -std=c11 -O3 grok.c libadapter.a -lpthread -lm -o grok
      runHook postBuild
    '';

    installPhase = ''
      runHook preInstall
      install -Dm755 grok $out/bin/grok
      runHook postInstall
    '';

    meta = {
      description = "Grok-impersonating ACP adapter for Mistral Vibe";
      mainProgram = "grok";
      platforms = [
        "aarch64-linux"
        "x86_64-linux"
      ];
    };
  };
}
