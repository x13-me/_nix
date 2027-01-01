# Fallback ACME configuration for a TLS proxy vhost. The proxy modules set
# `enableACME = true; acmeRoot = null;`, deferring the challenge method to
# `security.acme` so a host can supply its DNS-01 provider and environment
# file. Standalone evaluations (CI's module smoke builds) have no host config,
# so provide an HTTP-01 fallback that disappears as soon as any challenge
# method is configured at the defaults or cert level.
vhost: service:
{ config, lib, ... }:
let
  enabled = config.services.${service}.enable && config.services.${service}.proxy.enable;
  defaults = config.security.acme.defaults;
  cert = config.security.acme.certs.${vhost};
  # Exclude the option defined below to avoid recursive evaluation.
  hasOtherChallenge = builtins.any (x: x != null) [
    defaults.dnsProvider
    defaults.webroot
    defaults.listenHTTP
    cert.dnsProvider
    cert.webroot
    cert.s3Bucket
  ];
in
{
  config = lib.mkIf enabled {
    security.acme.acceptTerms = lib.mkDefault true;
    security.acme.certs.${vhost}.listenHTTP = lib.mkIf (!hasOtherChallenge) (lib.mkOverride 1400 ":80");
  };
}
