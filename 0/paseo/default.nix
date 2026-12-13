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
    ./proxy.nix
    ./service.nix
  ];

  environment.systemPackages =
    lib.optionals config.services.paseo.enable [ pkgs.paseo-tui ]
    ++ lib.optionals installDesktop [ desktopPackage ];

  services.paseo.enable = lib.mkDefault true;

  # The configured mistral-vibe ACP provider pulls in textual-speedups, which
  # nixpkgs marks unfree. Allow just that package so this module evaluates in
  # CI, which does not set NIXPKGS_ALLOW_UNFREE.
  nixpkgs.config.allowUnfreePredicate = pkg: builtins.elem (lib.getName pkg) [ "textual-speedups" ];
}
