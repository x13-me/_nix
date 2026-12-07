{
  _inputs,
  config,
  lib,
  pkgs,
  ...
}:
let
  # See ./service.nix: the upstream nix desktop crashes on launch with React
  # #130 until the dependency patches apply (getpaseo/paseo#7673).
  desktopPackage =
    (_inputs.paseo.packages.${pkgs.stdenv.hostPlatform.system}.desktop).overrideAttrs
      (old: {
        preBuild = "npm run postinstall\n" + (old.preBuild or "");
      });

  installDesktop = config.services.paseo.enable && config.x.isGraphical;
in
{
  imports = [
    ../x
    # service.nix uses the patched vibe ACP binary from this overlay; without
    # it, standalone nixosModules.paseo falls back to nixpkgs' mistral-vibe
    # and its unfree textual-speedups dependency fails evaluation.
    ../mistral-vibe
    ./proxy.nix
    ./service.nix
  ];

  environment.systemPackages =
    lib.optionals config.services.paseo.enable [ pkgs.paseo-tui ]
    ++ lib.optionals installDesktop [ desktopPackage ];

  services.paseo.enable = lib.mkDefault true;
}
