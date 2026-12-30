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
  allowRules = lib.concatMapStringsSep "\n" (
    cidr: "              allow ${cidr};"
  ) proxy.allowedClients;
  cfg = config.services.paseo;
  proxy = cfg.proxy;
  vhost = proxy.hostname;
  # Real hosts use DNS-01 via security.acme.defaults and the ACME environment
  # file. When no challenge method is configured (e.g. module smoke builds),
  # fall back to nginx's HTTP-01 webroot so the ACME cert still validates.
  acmeDefaults = config.security.acme.defaults;
  hasAcmeChallenge =
    acmeDefaults.dnsProvider != null || acmeDefaults.webroot != null || acmeDefaults.listenHTTP != null;
in
{
  options = {
    services = {
      paseo = {
        proxy = {
          # TODO: v4 only for now — LAN v6 sources are denied and fall back to
          # the relay until v6 ranges are added to this default.
          allowedClients = lib.mkOption {
            type = lib.types.listOf lib.types.str;
            default = [
              "10.0.0.0/8"
              "172.16.0.0/12"
              "192.168.0.0/16"
            ];
            description = "Source CIDR ranges allowed to reach the proxy vhost. Clients outside these ranges get 403 from this vhost only and should use the relay; an empty list denies all clients.";
          };
          enable = lib.mkOption {
            type = lib.types.bool;
            default = true;
            description = "nginx TLS proxy in front of the daemon. Requires a DNS record for the configured hostname pointing at this host's LAN address and the ACME environment file; nginx retries cert issuance until both exist.";
          };
          hostname = lib.mkOption {
            type = lib.types.str;
            default = "paseo.${config.networking.fqdnOrHostName}";
            description = "Public hostname the proxy activates on. Used both as the nginx vhost name and as the entry allowlisted in the daemon's Host check, so proxied WebSocket clients pass DNS-rebinding protection.";
          };
        };
      };
    };
  };

  config = lib.mkIf (cfg.enable && proxy.enable) {
    security.acme.acceptTerms = lib.mkDefault true;

    networking = {
      firewall = {
        allowedTCPPorts = [ 443 ];
      };
    };

    services = {
      nginx = {
        enable = lib.mkDefault true;
        virtualHosts = {
          ${vhost} = {
            onlySSL = true;
            http2 = false;
            enableACME = true;
            acmeRoot = lib.mkDefault (if hasAcmeChallenge then null else "/var/lib/acme/acme-challenge");

            locations = {
              "/" = {
                proxyPass = "http://127.0.0.1:${toString cfg.port}";
              };
            };

            extraConfig = ''
              ${allowRules}
              deny all;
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
