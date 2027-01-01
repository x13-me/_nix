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
      proxy,
      backend,
      vhostAttrs ? { },
      locationExtraConfig ? "",
    }:
    let
      allowRules = lib.concatMapStringsSep "\n" (
        cidr: "                allow ${cidr};"
      ) proxy.allowedClients;
    in
    {
      networking.firewall.allowedTCPPorts = [ 443 ];

      # The vhost is LAN-only with just port 443 open, so ACME must use a
      # DNS-01 challenge rather than HTTP-01 (hence acmeRoot = null above).
      # Provide defaults so the module evaluates on its own; hosts can
      # override the provider and credentials environment file through
      # security.acme.certs.<hostname>. mkDefault (1000) beats nginx's
      # acmeRoot = null nudge (mkOverride 2000) while staying overridable.
      security.acme = {
        acceptTerms = lib.mkDefault true;
        certs.${proxy.hostname} = {
          dnsProvider = lib.mkDefault "cloudflare";
          environmentFile = lib.mkDefault "/etc/acme.env";
        };
      };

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
