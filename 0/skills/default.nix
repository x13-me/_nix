{
  _inputs,
  config,
  lib,
  pkgs,
  ...
}:
{
  imports = [ ./service.nix ];
  services = {
    agent-skills = {
      enable = lib.mkDefault true;
    };
  };
}
