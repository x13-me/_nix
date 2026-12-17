{
  _inputs,
  config,
  lib,
  pkgs,
  ...
}:
let
  enable = (config.x.isGraphical && config.x.isPhysical);
  # 26.05 pins 1.13.0, which lacks YUBIKEY_TOUCH_DETECTOR_NOTIFY_TITLE/BODY (added in 1.14)
  ytd =
    let
      pkg =
        _inputs."nixpkgs-unstable".legacyPackages.${pkgs.stdenv.hostPlatform.system}.yubikey-touch-detector;
    in
    pkg.overrideAttrs (old: {
      postPatch = (old.postPatch or "") + ''
        substituteInPlace notifier/libnotify.go --replace-fail 'AppName: "yubikey-touch-detector"' 'AppName: "human required"'
        substituteInPlace notifier/libnotify.go --replace-fail 'AppIcon: "yubikey-touch-detector"' 'AppIcon: "human required"'
      '';
    });
in
{
  imports = [ ../x ];

  nixpkgs.overlays = [
    (final: prev: {
      yubikey-touch-detector = ytd;
    })
  ];

  programs = {
    yubikey-touch-detector = {
      enable = enable;
    };
  };

  systemd = {
    user = {
      services = {
        yubikey-touch-detector = lib.mkIf enable {
          environment = {
            YUBIKEY_TOUCH_DETECTOR_NOTIFY_TITLE = "verification required for {{.Reasons}}";
            YUBIKEY_TOUCH_DETECTOR_NOTIFY_BODY = "touch token to approve";
          };
          # The detector proxies $SSH_AUTH_SOCK and sends a gpg-agent LEARN for every
          # relayed read. Without the variable it never finds the socket to proxy, so
          # it stops reading the token's OpenPGP applet on each ssh exchange.
          serviceConfig = {
            UnsetEnvironment = [ "SSH_AUTH_SOCK" ];
          };
        };
      };
    };
  };
}
