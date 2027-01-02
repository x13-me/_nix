# TLS-terminated nginx route in front of the daemon, for LAN clients that
# skip the relay. The daemon stays on loopback; nginx is the only listener.
{
  config,
  lib,
  ...
}:
let
  cfg = config.services.paseo;
  inherit (cfg) proxy;
  inherit (import ../tls-proxy.nix { inherit lib; }) mkProxyConfig mkProxyOptions;
  vhost = proxy.hostname;
in
{
  # TODO: v4 only for now — LAN v6 sources are denied and fall back to
  # the relay until v6 ranges are added to the allowedClients default.
  options.services.paseo.proxy = mkProxyOptions {
    defaultHostname = "paseo.${config.networking.fqdnOrHostName}";
    allowedClientsDescription = "Source CIDR ranges allowed to reach the proxy vhost. Clients outside these ranges get 403 from this vhost only and should use the relay; an empty list denies all clients.";
    enableDescription = "nginx TLS proxy in front of the daemon. Requires a DNS record for the configured hostname pointing at this host's LAN address and the ACME environment file; nginx retries cert issuance until both exist.";
    hostnameDescription = "Public hostname the proxy activates on. Used both as the nginx vhost name and as the entry allowlisted in the daemon's Host check, so proxied WebSocket clients pass DNS-rebinding protection.";
  };

  config = lib.mkIf (cfg.enable && proxy.enable) (
    lib.mkMerge [
      (mkProxyConfig {
        inherit config proxy;
        backend = "http://127.0.0.1:${toString cfg.port}";
      })
      {
        # Env var, not settings: types.attrs merges shallowly (foldl' //), so a
        # settings leaf would collide with service.nix's daemon attrset and one
        # would silently drop the other. Env vars merge per key via attrsOf.
        services.paseo.environment.PASEO_HOSTNAMES = vhost;
      }
    ]
  );
}
