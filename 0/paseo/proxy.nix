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
  cfg = config.services.paseo;
  proxy = cfg.proxy;
in
{
  options.services.paseo.proxy = {
    enable = lib.mkEnableOption "nginx TLS proxy in front of the daemon";

    domain = lib.mkOption {
      type = lib.types.str;
      default = "${config.networking.hostName}.x13.me";
      defaultText = lib.literalExpression ''"\''${config.networking.hostName}.x13.me"'';
      description = "Server name for the vhost and its ACME certificate. The DNS record must point at this host's LAN address.";
    };
  };

  config = lib.mkIf (cfg.enable && proxy.enable) {
    networking.firewall.allowedTCPPorts = [ 443 ];

    services.nginx = {
      enable = true;

      virtualHosts.${proxy.domain} = {
        enableACME = true;
        acmeRoot = null;

        locations."/".proxyPass = "http://127.0.0.1:${toString cfg.port}";

        extraConfig = ''
          client_max_body_size 256m;
          proxy_read_timeout 1h;
          proxy_send_timeout 1h;
          proxy_http_version 1.1;
          proxy_set_header Upgrade $http_upgrade;
          proxy_set_header Connection "upgrade";
        '';
      };
    };
  };
}
