{
  _inputs,
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.esphome;

  # 26.11's esphome predates the platformio/marshmallow fix; use the pinned
  # master nixpkgs input until the fix reaches a stable channel.
  esphome = _inputs."nixpkgs-versioned".legacyPackages.${pkgs.stdenv.hostPlatform.system}.esphome;

  dashboard = cfg.enable && !cfg.remoteBuildOnly;
in
{
  config = lib.mkMerge [
    {
      environment.systemPackages = [ esphome ];

      services.esphome = {
        openFirewall = lib.mkDefault true;
        remoteBuildOnly = lib.mkDefault true;
      };
    }

    (lib.mkIf dashboard {
      fileSystems = {
        "/var/lib/esphome" = {
          device = "/esphome";
          options = [ "bind" ];
        };
      };
      services = {
        avahi = {
          enable = lib.mkForce true;
          nssmdns4 = lib.mkForce true;
          nssmdns6 = lib.mkDefault true;
          openFirewall = lib.mkForce true;
        };
        esphome = {
          enableUnixSocket = lib.mkDefault true;
        };
      };
      systemd = {
        services = {
          esphome = {
            serviceConfig = {
              StateDirectory = lib.mkForce "/esphome";
              WorkingDirectory = lib.mkForce "/esphome";
              MemoryDenyWriteExecute = lib.mkForce false;
            };
          };
          nginx = {
            serviceConfig = {
              SupplementaryGroups = [ "esphome" ];
            };
          };
        };
      };
    })
  ];
}
