{
  _inputs,
  config,
  lib,
  pkgs,
  ...
}:
let
  # The flake's own package, built against the followed nixpkgs-unstable.
  # Upstream tracks unstable head for the prebuilt binaries' glibc baseline,
  # so the hub and desktop use this instead of a rebuild against the
  # consumer's nixpkgs (the upstream module's default package option).
  backplanePackage = _inputs.backplane-flake.packages.${pkgs.stdenv.hostPlatform.system}.backplane;
  # Mechanical CAD for the hub's agents, on the service PATH via extraPackages.
  solidcraftPackage = _inputs.solidcraft.packages.${pkgs.stdenv.hostPlatform.system}.solidcraft;
in
{
  # The upstream services.backplane module is spliced in via flake-imports.nix.
  imports = [
    ../x
  ];

  nixpkgs.overlays = [
    (final: prev: {
      backplane = backplanePackage;
    })
  ];

  services.backplane = {
    enable = lib.mkDefault true;
    extraPackages = [ solidcraftPackage ];
    package = lib.mkDefault backplanePackage;
  };

  environment.systemPackages = lib.mkIf config.x.isGraphical (
    lib.mkBefore [
      # from the overlay above
      pkgs.backplane
    ]
  );
}
