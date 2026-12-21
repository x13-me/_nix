# hardware.orangepi5 - Orange Pi 5 (rk3588s) boot/initrd integration.
#
# The patched mainline kernel comes from pkgs.linuxPackages_orangepi5 (shipped
# by this flake's overlay). Opting in here applies the rest of the boot setup.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.hardware.orangepi5;
in
{
  options.hardware.orangepi5 = {
    enable = lib.mkEnableOption "Orange Pi 5 (rk3588s) initrd and bootloader setup";
  };

  config = lib.mkIf cfg.enable {
    # Served through pkgs so a host can also set
    #   boot.kernelPackages = pkgs.linuxPackages_orangepi5;
    # Declared here rather than in pkgs/ because a kernel package set is not a
    # derivation and the flake's package output (built by CI) only accepts ones.
    nixpkgs.overlays = [
      (
        final: prev:
        let
          kernelPatches = import ./patches/orangepi5.nix { lib = prev.lib; };
        in
        {
          linuxPackages_orangepi5 = prev.linuxPackagesFor (
            prev.linux_latest.override {
              ignoreConfigErrors = true;
              inherit kernelPatches;
            }
          );
        }
      )
    ];

    # The former armbian-kernel NixOS module only set these two options; it
    # shipped no kernel or DTB that this board ever used.
    hardware.enableAllHardware = lib.mkForce false;

    boot = {
      kernelPackages = pkgs.linuxPackages_orangepi5;
      binfmt = {
        emulatedSystems = lib.mkForce [ ];
        preferStaticEmulators = lib.mkForce false;
      };
      initrd = {
        allowMissingModules = true;
        availableKernelModules = [
          "nvme"
          "usb_storage"
          "uas"
          "phy_rockchip_usbdp"
          "phy_rockchip_naneng_combphy"
          "phy_rockchip_samsung_hdptx"
          "rockchip_rga"
          "rockchipdrm"
          "snd_soc_rockchip_i2s_tdm"
          "rockchip_saradc"
          "spi_rockchip_sfc"
          "rockchip_thermal"
          "rockchip_dfi"
        ];
        kernelModules = [
          "nvme"
        ];

        supportedFilesystems = {
          zfs = lib.mkForce false;
        };
        systemd = {
          emergencyAccess = true;
          initrdBin = [
            pkgs.util-linux
            pkgs.pciutils
            pkgs.busybox
          ];
        };
      };
      loader = {
        efi.canTouchEfiVariables = false;
        generic-extlinux-compatible.enable = true;
        grub.enable = false;
        systemd-boot.enable = false;
      };
      kernelModules = [ ];
      extraModulePackages = [ ];
      supportedFilesystems = {
        zfs = lib.mkForce false;
        btrfs = true;
      };
    };

  };
}
