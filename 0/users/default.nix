_:
let
  release = "26.11";
  user = "user";
  wife = "wife";
in
{
  imports = [ ./u2f.nix ];

  home-manager = {
    users = {
      ${user} = {
        home = {
          stateVersion = release;
        };
      };
      ${wife} = {
        home = {
          stateVersion = release;
        };
      };
    };
  };

  nix = {
    settings = {
      trusted-users = [ user ];
    };
  };

  users = {
    users = {
      ${user} = {
        isNormalUser = true;
        description = user;
        extraGroups = [
          "audio"
          "cdrom"
          "dialout"
          "kvm"
          "libvirtd"
          "lp"
          "pcap"
          "pipewire"
          "pulseaudio"
          "scanner"
          "uinput"
          "wheel"
          "wireshark"
        ];
      };
      ${wife} = {
        isNormalUser = true;
        description = wife;
      };
    };
  };
}
