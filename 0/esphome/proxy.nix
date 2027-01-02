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
  inherit (import ../tls-proxy.nix { inherit lib; }) mkProxyConfig mkProxyOptions;
  backend =
    if cfg.remoteBuildOnly then
      "http://127.0.0.1:${toString cfg.remoteBuildPort}"
    else
      "http://unix:/run/esphome/esphome.sock";
in
{
  options.services.esphome.proxy = mkProxyOptions {
    defaultHostname = "esphome.${config.networking.fqdnOrHostName}";
    allowedClientsDescription = "Source CIDR ranges allowed to reach the esphome proxy vhost. Clients outside these ranges get 403 from this vhost only; an empty list denies all clients.";
    enableDescription = "nginx TLS proxy in front of the esphome service. Requires a DNS record for the configured hostname pointing at this host's LAN address and the ACME environment file; nginx retries cert issuance until both exist.";
    hostnameDescription = "Hostname the esphome proxy activates on. Used as the nginx vhost name.";
  };

  config = lib.mkIf (cfg.enable && proxy.enable) (mkProxyConfig {
    inherit config proxy backend;
    vhostAttrs = {
      http3 = true;
      quic = true;
      kTLS = true;
    };
    locationExtraConfig = ''
      chunked_transfer_encoding off;
      proxy_buffering off;
      proxy_cache off;
      proxy_redirect http:// https://;
      proxy_set_header Accept-Encoding identity;
      proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
      proxy_set_header X-Real-IP $remote_addr;
    '';
  });
}
