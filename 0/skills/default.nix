{
  lib,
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
