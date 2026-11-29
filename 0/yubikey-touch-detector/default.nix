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
    _inputs."nixpkgs-unstable".legacyPackages.${pkgs.stdenv.hostPlatform.system}.yubikey-touch-detector;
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
            YUBIKEY_TOUCH_DETECTOR_NOTIFY_TITLE = "Verification required for {{.Reasons}}";
            YUBIKEY_TOUCH_DETECTOR_NOTIFY_BODY = "Touch token to approve";
          };
        };
      };
    };
  };
}
