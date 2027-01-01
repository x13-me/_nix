# TLS-terminated nginx route in front of the esphome service, LAN clients
# only. Remote-build mode serves the peer-link WebSocket on the remote build
# port; dashboard mode serves the dashboard over the unix socket.
{
  config,
  lib,
  ...
}:
let
  cfg = config.services.esphome;
  inherit (cfg) proxy;
  vhost = proxy.hostname;
  allowRules = lib.concatMapStringsSep "\n" (
    cidr: "                allow ${cidr};"
  ) proxy.allowedClients;
  backend =
    if cfg.remoteBuildOnly then
      "http://127.0.0.1:${toString cfg.remoteBuildPort}"
    else
      "http://unix:/run/esphome/esphome.sock";
  # `acmeRoot = null` inherits the challenge mechanism from
  # `security.acme.defaults` on the host (e.g. DNS-01 via an environment file).
  # Standalone/smoke-build configs don't set those, so fall back to a
  # self-contained HTTP-01 webroot to satisfy nixpkgs' ACME assertions.
  acmeDefaults = config.security.acme.defaults;
  useWebrootFallback =
    acmeDefaults.dnsProvider == null && acmeDefaults.webroot == null && acmeDefaults.listenHTTP == null;
in
{
  options.services.esphome.proxy = {
    allowedClients = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [
        "10.0.0.0/8"
        "172.16.0.0/12"
        "192.168.0.0/16"
      ];
      description = "Source CIDR ranges allowed to reach the esphome proxy vhost. Clients outside these ranges get 403 from this vhost only; an empty list denies all clients.";
    };
    enable = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "nginx TLS proxy in front of the esphome service. Requires a DNS record for the configured hostname pointing at this host's LAN address and the ACME environment file; nginx retries cert issuance until both exist.";
    };
    hostname = lib.mkOption {
      type = lib.types.str;
      default = "esphome.${config.networking.fqdnOrHostName}";
      description = "Hostname the esphome proxy activates on. Used as the nginx vhost name.";
    };
  };

  config = lib.mkIf (cfg.enable && proxy.enable) {
    networking.firewall.allowedTCPPorts = [ 443 ];

    security.acme.acceptTerms = lib.mkDefault true;

    services.nginx = {
      enable = lib.mkDefault true;
      virtualHosts = {
        ${vhost} = {
          onlySSL = true;
          http2 = false;
          enableACME = true;
          acmeRoot = if useWebrootFallback then "/var/lib/acme/acme-challenge" else null;

          http3 = true;
          quic = true;
          kTLS = true;

          locations = {
            "/" = {
              proxyPass = backend;
              extraConfig = ''
                ${allowRules}
                deny all;
                client_max_body_size 256m;
                chunked_transfer_encoding off;
                proxy_buffering off;
                proxy_cache off;
                proxy_http_version 1.1;
                proxy_read_timeout 1h;
                proxy_redirect http:// https://;
                proxy_send_timeout 1h;
                proxy_set_header Accept-Encoding identity;
                proxy_set_header Connection "upgrade";
                proxy_set_header Host $host;
                proxy_set_header Upgrade $http_upgrade;
                proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
                proxy_set_header X-Real-IP $remote_addr;
              '';
            };
          };
        };
      };
    };
  };
}
