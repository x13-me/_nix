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
  vhost = proxy.hostname;
in
{
  options = {
    services = {
      paseo = {
        proxy = {
          enable = lib.mkOption {
            type = lib.types.bool;
            default = true;
            description = "nginx TLS proxy in front of the daemon. Requires a DNS record for the configured hostname pointing at this host's LAN address and the ACME environment file; nginx retries cert issuance until both exist.";
          };
          hostname = lib.mkOption {
            type = lib.types.str;
            default = "paseo.${config.networking.fqdn}";
            description = "Public hostname the proxy activates on. Used both as the nginx vhost name and as the entry allowlisted in the daemon's Host check, so proxied WebSocket clients pass DNS-rebinding protection.";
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
            http2 = false;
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
              proxy_set_header Host $host;
              proxy_set_header Upgrade $http_upgrade;
              proxy_set_header Connection "upgrade";
            '';
          };
        };
      };
      # Env var, not settings: types.attrs merges shallowly (foldl' //), so a
      # settings leaf would collide with service.nix's daemon attrset and one
      # would silently drop the other. Env vars merge per key via attrsOf.
      paseo.environment.PASEO_HOSTNAMES = vhost;
    };
  };
}
