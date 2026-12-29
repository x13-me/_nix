{
  lib,
  ...
}:
{
  imports = [
    ./proxy.nix
    ./service.nix
  ];
  services = {
    esphome = {
      enable = lib.mkDefault true;
    };
  };
}
