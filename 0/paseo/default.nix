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

  # The vibe-acp command below forces pkgs.mistral-vibe, whose overridden
  # build pulls in textual-speedups (unfree) from this nixpkgs. The minimal
  # NixOS config used to build this module doesn't allow unfree packages, so
  # evaluation would otherwise abort with "Refusing to evaluate package".
  # Allow only that package rather than all unfree software.
  nixpkgs.config.allowUnfreePackages = [ "textual-speedups" ];

  environment.systemPackages =
    lib.optionals config.services.paseo.enable [ pkgs.paseo-tui ]
    ++ lib.optionals installDesktop [ desktopPackage ];

  services.paseo.enable = lib.mkDefault true;
}
