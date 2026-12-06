{
  _inputs,
  config,
  lib,
  pkgs,
  ...
}:
let
  installDesktop = config.services.paseo.enable && config.x.isGraphical;
in
{
  imports = [
    ../x
    ./service.nix
  ];

  environment.systemPackages = lib.mkIf installDesktop [
    _inputs.paseo.packages.${pkgs.stdenv.hostPlatform.system}.desktop
  ];

  services.paseo.enable = lib.mkDefault true;
}
