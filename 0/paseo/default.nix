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
  # The upstream services.paseo module is spliced in via flake-imports.nix.
  imports = [
    ../x
    ./proxy.nix
    ./service.nix
  ];

  environment.systemPackages =
    lib.optionals config.services.paseo.enable [
      pkgs.paseo-tui
      pkgs.decide
    ]
    ++ lib.optionals installDesktop [ desktopPackage ];

  services.paseo.enable = lib.mkDefault true;
}
