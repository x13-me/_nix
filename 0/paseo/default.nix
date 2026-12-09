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
    # service.nix uses pkgs.mistral-vibe; this module supplies the patched
    # (permissively licensed) overlay attr, so a standalone paseo build does
    # not fall back to nixpkgs' unfree mistral-vibe.
    ../mistral-vibe
    ../x
    ./proxy.nix
    ./service.nix
  ];

  environment.systemPackages =
    lib.optionals config.services.paseo.enable [ pkgs.paseo-tui ]
    ++ lib.optionals installDesktop [ desktopPackage ];

  services.paseo.enable = lib.mkDefault true;
}
