# ACME defaults for the TLS proxy vhosts. The proxies defer challenge
# configuration to `security.acme.defaults` (acmeRoot = null) so a host can
# pick its own DNS-01 provider and environment file. Standalone evaluations
# (such as CI's module smoke builds) have no host config, so provide a
# fallback challenge here; any method configured by the host wins unchanged.
{ lib, config, ... }:
let
  acmeDefaults = config.security.acme.defaults;
  # Only read options not defined here to avoid recursive evaluation.
  hasOtherChallenge = builtins.any (x: x != null) [
    acmeDefaults.dnsProvider
    acmeDefaults.webroot
  ];
in
{
  security.acme.acceptTerms = lib.mkDefault true;
  security.acme.defaults.listenHTTP = lib.mkIf (!hasOtherChallenge) (lib.mkDefault ":80");
}
