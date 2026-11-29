{ config, lib, ... }:
let
  enable = (config.x.isGraphical && config.x.isPhysical);
in
{
  imports = [ ../x ];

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
