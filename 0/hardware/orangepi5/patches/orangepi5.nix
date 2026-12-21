# Kernel patches and config for the Orange Pi 5 (rk3588s), split by concern.
{ lib }:
(import ./usb.nix { inherit lib; })
++ (import ./trim.nix { inherit lib; })
++ (import ./modules.nix { inherit lib; })
