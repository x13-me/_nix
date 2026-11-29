# AdNauseam unpacked extension, migrated from x13-me/AdNauseam-nix-store.
# Requires the shipped-packages overlay (nixosModules.overlay), which the
# other modules import automatically.
{ pkgs, ... }:
{
  systemd.tmpfiles.rules = [
    "L+ /run/adnauseam.chromium - - - - ${pkgs.adnauseam}"
  ];
}
