# ACME fallback for the TLS proxy vhosts. The proxies use `enableACME` with
# `acmeRoot = null`, deferring the challenge method to `security.acme`. Real
# hosts supply their own DNS-01 provider and environment file; standalone
# evaluations (e.g. CI's module smoke builds) have no `security.acme` config,
# so fall back to a standalone HTTP-01 challenge on port 80.
vhost: service:
{ config, lib, ... }:
let
  enabled = config.services.${service}.enable && config.services.${service}.proxy.enable;
  cert = config.security.acme.certs.${vhost};
  defaults = config.security.acme.defaults;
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
    security.acme.certs.${vhost}.listenHTTP = lib.mkIf (!hasOtherChallenge) (lib.mkDefault ":80");
  };
}
