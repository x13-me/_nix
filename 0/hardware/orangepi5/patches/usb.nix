# USB3/USB-C fixes for the Orange Pi 5: DTS patches plus the PHY/TYPE-C
# options they need.
{ lib }:

[
  {
    # USB-C (fc000000 / usbdp): fixes the Type-C orientation-switch bug on mainline. Adds the
    # load-bearing vbus-supply to u2phy0_otg + flips the connector try-power-role source->sink
    # + declares DP altmodes, so the OTG port negotiates and the SS lanes come up. Upstreamable
    # patch to rk3588s-orangepi-5.dtsi (validated: dtc clean, both disks 5000Mbps on hardware).
    name = "rk3588s-opi5-es8388-mclk-fix";
    patch = ./opi5-es8388-mclk.patch;
  }

  {
    # USB3-A (fcd00000 / combphy2): build the rockchip USB PHYs =y instead of =m. As modules
    # they load AFTER the dwc3 core probes, so devm_phy_get("usb3-phy") defers and SuperSpeed
    # never trains -> the disk drops to USB2. Built-in => the PHY is present at first dwc3 probe.
    name = "rk3588-usb3-phys-builtin";
    patch = null;
    structuredExtraConfig = with lib.kernel; {
      PHY_ROCKCHIP_NANENG_COMBO_PHY = yes;
      PHY_ROCKCHIP_USBDP = yes;
      PHY_ROCKCHIP_USB = yes;
      TYPEC = yes;
    };
  }

  {
    # USB-C (fc000000 / usbdp): fixes the Type-C orientation-switch bug on mainline. Adds the
    # load-bearing vbus-supply to u2phy0_otg + flips the connector try-power-role source->sink
    # + declares DP altmodes, so the OTG port negotiates and the SS lanes come up. Upstreamable
    # patch to rk3588s-orangepi-5.dtsi (validated: dtc clean, both disks 5000Mbps on hardware).
    name = "rk3588s-opi5-usbc-typec-fix";
    patch = ./opi5-usbc.patch;
  }
]
