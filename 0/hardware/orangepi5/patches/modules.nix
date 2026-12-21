# Module policy for the Orange Pi 5: drivers cregg actually loads are built
# in, and a few scheduler/memory options are tuned for a single-socket board.
{ lib }:

[
  {
    # Modules actually loaded on cregg, pinned in-kernel so there is no module
    # load at boot. cfg80211 is deliberately excluded: WiFi is dropped.
    name = "hardcode-loaded-modules";
    patch = null;
    structuredExtraConfig = with lib.kernel; {
      BLK_DEV_DM = lib.mkForce yes;
      BLK_DEV_NVME = lib.mkForce yes;
      BRIDGE = lib.mkForce yes;
      BTRFS_FS = lib.mkForce yes;
      DRM_ACCEL_ROCKET = lib.mkForce yes;
      DRM_PANTHOR = lib.mkForce yes;
      DRM_ROCKCHIP = lib.mkForce yes;
      DWMAC_ROCKCHIP = lib.mkForce yes;
      FUSE_FS = lib.mkForce yes;
      INPUT_RK805_PWRKEY = lib.mkForce yes;
      INPUT_UINPUT = lib.mkForce yes;
      IP6_NF_MATCH_RPFILTER = lib.mkForce lib.kernel.module;
      IP_NF_MATCH_RPFILTER = lib.mkForce lib.kernel.module;
      IP_NF_TARGET_REJECT = lib.mkForce lib.kernel.module;
      KEYBOARD_ADC = lib.mkForce yes;
      MEDIA_SUPPORT = lib.mkForce yes;
      NETFILTER_XT_MATCH_CONNTRACK = lib.mkForce lib.kernel.module;
      NETFILTER_XT_MATCH_PKTTYPE = lib.mkForce lib.kernel.module;
      NETFILTER_XT_TARGET_CHECKSUM = lib.mkForce lib.kernel.module;
      NET_SCH_FQ_CODEL = lib.mkForce yes;
      AC97_BUS = lib.mkForce yes;
      CEC_CORE = lib.mkForce yes;
      CRYPTO_LIB_BLAKE2B = lib.mkForce yes;
      CRYPTO_SM4 = lib.mkForce yes;
      DEVFREQ_EVENT_ROCKCHIP_DFI = lib.mkForce yes;
      DRM_ANALOGIX_DP = lib.mkForce yes;
      DRM_AUX_HPD_BRIDGE = lib.mkForce yes;
      DRM_DISPLAY_CONNECTOR = lib.mkForce yes;
      DRM_DISPLAY_DP_AUX_BUS = lib.mkForce yes;
      DRM_DISPLAY_HELPER = lib.mkForce yes;
      DRM_DW_DP = lib.mkForce yes;
      DRM_DW_HDMI = lib.mkForce yes;
      DRM_DW_HDMI_QP = lib.mkForce yes;
      DRM_DW_MIPI_DSI = lib.mkForce yes;
      DRM_DW_MIPI_DSI2 = lib.mkForce yes;
      DRM_EXEC = lib.mkForce yes;
      DRM_GEM_DMA_HELPER = lib.mkForce yes;
      DRM_GPUVM = lib.mkForce yes;
      DRM_INNO_HDMI = lib.mkForce yes;
      DRM_SCHED = lib.mkForce yes;
      LLC = lib.mkForce yes;
      MII = lib.mkForce yes;
      MOTORCOMM_PHY = lib.mkForce yes;
      NETFILTER_XTABLES = lib.mkForce lib.kernel.module;
      NETFILTER_XT_TARGET_MASQUERADE = lib.mkForce lib.kernel.module;
      NF_DEFRAG_IPV4 = lib.mkForce yes;
      NF_DEFRAG_IPV6 = lib.mkForce yes;
      NF_NAT = lib.mkForce yes;
      NF_REJECT_IPV4 = lib.mkForce yes;
      NVME_AUTH = lib.mkForce yes;
      NVME_CORE = lib.mkForce yes;
      NVME_KEYRING = lib.mkForce yes;
      PCS_XPCS = lib.mkForce yes;
      PHYLINK = lib.mkForce yes;
      RAID6_PQ = lib.mkForce yes;
      SND_COMPRESS_OFFLOAD = lib.mkForce yes;
      SND_DMAENGINE_PCM = lib.mkForce yes;
      SND_PCM = lib.mkForce yes;
      SND_SEQ_DEVICE = lib.mkForce yes;
      SND_SIMPLE_CARD = lib.mkForce yes;
      SND_SIMPLE_CARD_UTILS = lib.mkForce yes;
      SND_SOC_ES8328 = lib.mkForce yes;
      SND_SOC_ES8328_I2C = lib.mkForce yes;
      SND_SOC_ES8328_SPI = lib.mkForce yes;
      SND_SOC_HDMI_CODEC = lib.mkForce yes;
      SND_TIMER = lib.mkForce yes;
      STP = lib.mkForce yes;
      V4L2_H264 = lib.mkForce yes;
      V4L2_JPEG_HELPER = lib.mkForce yes;
      V4L2_MEM2MEM_DEV = lib.mkForce yes;
      V4L2_VP9 = lib.mkForce yes;
      VIDEOBUF2_CORE = lib.mkForce yes;
      VIDEOBUF2_DMA_CONTIG = lib.mkForce yes;
      VIDEOBUF2_DMA_SG = lib.mkForce yes;
      VIDEOBUF2_MEMOPS = lib.mkForce yes;
      VIDEOBUF2_V4L2 = lib.mkForce yes;
      XOR_BLOCKS = lib.mkForce yes;
      # Asked before NETFILTER_XTABLES is pinned in-kernel, so "y" is not a
      # valid answer on Kconfig's first pass; keep this one modular.
      NFT_COMPAT = lib.mkForce lib.kernel.module;
      NFT_NAT = lib.mkForce yes;
      NF_CONNTRACK = lib.mkForce yes;
      NF_TABLES = lib.mkForce yes;
      NLS_CODEPAGE_437 = lib.mkForce yes;
      NLS_ISO8859_1 = lib.mkForce yes;
      PCI_ENDPOINT_TEST = lib.mkForce yes;
      PHY_ROCKCHIP_SAMSUNG_HDPTX = lib.mkForce yes;
      RAS_CEC = lib.mkForce yes;
      RFKILL = lib.mkForce yes;
      ROCKCHIP_SARADC = lib.mkForce yes;
      ROCKCHIP_THERMAL = lib.mkForce yes;
      RTC_DRV_HYM8563 = lib.mkForce yes;
      SND = lib.mkForce yes;
      SND_HRTIMER = lib.mkForce yes;
      SND_SEQUENCER = lib.mkForce yes;
      SND_SEQ_DUMMY = lib.mkForce yes;
      SND_SOC = lib.mkForce yes;
      SND_SOC_ROCKCHIP_I2S_TDM = lib.mkForce yes;
      SOUND = lib.mkForce yes;
      SPI_ROCKCHIP_SFC = lib.mkForce yes;
      STMMAC_ETH = lib.mkForce yes;
      STMMAC_PLATFORM = lib.mkForce yes;
      TYPEC_FUSB302 = lib.mkForce yes;
      TYPEC_TCPM = lib.mkForce yes;
      UNIX_DIAG = lib.mkForce yes;
      USB_MON = lib.mkForce yes;
      USB_NET_SMSC75XX = lib.mkForce yes;
      USB_USBNET = lib.mkForce yes;
      VIDEO_DEV = lib.mkForce yes;
      VIDEO_HANTRO = lib.mkForce yes;
      VIDEO_ROCKCHIP_RGA = lib.mkForce yes;
      VIDEO_ROCKCHIP_VDEC = lib.mkForce yes;
      VSI_IOMMU = lib.mkForce yes;
    };
  }

  {
    # Single-socket rk3588S: no NUMA distances to account for. arm64 does not
    # offer PREEMPT_NONE (ARCH_NO_PREEMPT is unset), so PREEMPT_LAZY stays.

    name = "perf-tuning";
    patch = null;
    structuredExtraConfig = with lib.kernel; {
      NUMA = lib.mkForce no;
    };
  }
]
