# TLS-terminated nginx route in front of the daemon, for LAN clients that
# skip the relay. The daemon stays on loopback; nginx is the only listener.
{
  _inputs,
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.paseo;
  proxy = cfg.proxy;
  vhost = "paseo.${config.networking.fqdn}";
in
{
  options = {
    services = {
      paseo = {
        proxy = {
          enable = lib.mkOption {
            type = lib.types.bool;
            default = true;
            description = "nginx TLS proxy in front of the daemon. Requires a DNS record for `paseo.<fqdn>` pointing at this host's LAN address and the ACME environment file; nginx retries cert issuance until both exist.";
          };
        };
      };
    };
  };

  config = lib.mkIf (cfg.enable && proxy.enable) {
    networking = {
      firewall = {
        allowedTCPPorts = [ 443 ];
      };
    };

    services = {
      nginx = {
        virtualHosts = {
          ${vhost} = {
            onlySSL = true;
            enableACME = true;
            acmeRoot = null;

            locations = {
              "/" = {
                proxyPass = "http://127.0.0.1:${toString cfg.port}";
              };
            };

            extraConfig = ''
              client_max_body_size 256m;
              proxy_read_timeout 1h;
              proxy_send_timeout 1h;
              proxy_http_version 1.1;
              proxy_set_header Upgrade $http_upgrade;
              proxy_set_header Connection "upgrade";
            '';
          };
        };
      };
    };
  };
}
