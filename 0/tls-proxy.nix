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
      # host), while nginx nudges cert.webroot/dnsProvider to null. Standalone
      # module builds have no such defaults, so give just this vhost's cert a
      # webroot fallback when no other challenge method is configured. Setting
      # it on the cert rather than security.acme.defaults avoids leaking a
      # webroot into unrelated DNS-01 certs on the same host.
      acme = config.security.acme;
      cert = acme.certs.${proxy.hostname} or { };
      hasAcmeMethod = builtins.any (x: x != null) [
        acme.defaults.dnsProvider
        acme.defaults.webroot
        acme.defaults.listenHTTP
        (acme.defaults.s3Bucket or null)
        (cert.dnsProvider or null)
        (cert.listenHTTP or null)
        (cert.s3Bucket or null)
      ];
    in
    {
      # Keep acmeRoot = null's lower-priority nudge from leaving this cert
      # without a challenge method; mkDefault stays overridable by the host.
      security.acme.certs.${proxy.hostname}.webroot = lib.mkIf (!hasAcmeMethod) (
        lib.mkDefault "/var/lib/acme/acme-challenge"
      );

      # Enabling ACME requires accepting the CA terms on standalone systems.
      security.acme.acceptTerms = lib.mkDefault true;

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
