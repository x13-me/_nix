# paseo-tui, community terminal client for Paseo (emielvangoor/paseo-tui).
#
# Upstream releases, not source: the Go binary embeds a JS bridge that the
# upstream build bundles from a pinned Paseo monorepo checkout (npm ci +
# build:server), so a source build would rebuild Paseo itself. The release
# binary ships with the bridge embedded. Hashes are the upstream
# checksums.txt from the release.
{
  pkgs,
  system,
  lib,
}:
let
  version = "0.12.0";
  arch =
    {
      "x86_64-linux" = "amd64";
      "aarch64-linux" = "arm64";
    }
    .${system};
in
{
  paseo-tui = pkgs.stdenv.mkDerivation {
    inherit version;
    pname = "paseo-tui";

    src = pkgs.fetchurl {
      url = "https://github.com/emielvangoor/paseo-tui/releases/download/v${version}/paseo-tui_linux_${arch}.tar.gz";
      hash =
        {
          "x86_64-linux" = "sha256:aa30e7be36050c82e2c7507391efc6f9df1e51342ae2a066ffab6813c4ef5645";
          "aarch64-linux" = "sha256:0578670493dbdb4a3040ca20ed7134bdb4ef81d9bbb43dc812ea7a9270ee54b1";
        }
        .${system};
    };

    dontConfigure = true;
    dontBuild = true;

    installPhase = ''
      runHook preInstall
      # unpackPhase descends into the archive's single top-level directory.
      install -Dm755 paseo-tui $out/bin/paseo-tui
      runHook postInstall
    '';

    meta = {
      description = "Keyboard-first terminal client for Paseo";
      homepage = "https://github.com/emielvangoor/paseo-tui";
      license = lib.licenses.asl20;
      mainProgram = "paseo-tui";
      platforms = [
        "x86_64-linux"
        "aarch64-linux"
      ];
    };
  };
}
