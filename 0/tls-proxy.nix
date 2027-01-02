# Shared nginx TLS-terminating proxy used by the esphome and paseo modules.
# Not a NixOS module; imported by modules that need a TLS proxy vhost.
{ lib }:
let
  mkAllowedClientsOption =
    description:
    lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [
        "10.0.0.0/8"
        "172.16.0.0/12"
        "192.168.0.0/16"
      ];
      inherit description;
    };
in
{
  mkProxyOptions =
    {
      defaultHostname,
      allowedClientsDescription,
      enableDescription,
      hostnameDescription,
    }:
    {
      allowedClients = mkAllowedClientsOption allowedClientsDescription;
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = enableDescription;
      };
      hostname = lib.mkOption {
        type = lib.types.str;
        default = defaultHostname;
        description = hostnameDescription;
      };
    };

  # Config fragment for a proxy vhost. Per-service differences go in
  # vhostAttrs (e.g. http3/kTLS) and locationExtraConfig (extra proxy headers).
  mkProxyConfig =
    {
      config,
      proxy,
      backend,
      vhostAttrs ? { },
      locationExtraConfig ? "",
    }:
    let
      allowRules = lib.concatMapStringsSep "\n" (
        cidr: "                allow ${cidr};"
      ) proxy.allowedClients;

      # nixpkgs 26.11+ requires each ACME cert to declare exactly one challenge
      # method. The vhosts below use acmeRoot = null to inherit the method from
      # security.acme.defaults (typically dnsProvider + environmentFile on a
      # host). Standalone module builds have no such defaults, so fall back to
      # webroot only when no other method is configured.
      acme = config.security.acme;
      cert = acme.certs.${proxy.hostname} or { };
      hasAcmeMethod = builtins.any (x: x != null) [
        acme.defaults.dnsProvider
        acme.defaults.listenHTTP
        (cert.dnsProvider or null)
        (cert.listenHTTP or null)
        (cert.s3Bucket or null)
      ];
    in
    {
      # mkDefault lets a host's own security.acme.defaults.webroot win.
      security.acme.defaults.webroot = lib.mkIf (!hasAcmeMethod) (
        lib.mkDefault "/var/lib/acme/acme-challenge"
      );

      networking.firewall.allowedTCPPorts = [ 443 ];

      services.nginx = {
        enable = lib.mkDefault true;
        virtualHosts.${proxy.hostname} = {
          onlySSL = true;
          http2 = false;
          enableACME = true;
          acmeRoot = null;

          locations."/" = {
            proxyPass = backend;
            extraConfig = ''
              ${allowRules}
              deny all;
              client_max_body_size 256m;
              proxy_http_version 1.1;
              proxy_read_timeout 1h;
              proxy_send_timeout 1h;
              proxy_set_header Connection "upgrade";
              proxy_set_header Host $host;
              proxy_set_header Upgrade $http_upgrade;
              ${locationExtraConfig}
            '';
          };
        }
        // vhostAttrs;
      };
    };
}
