{ _inputs, pkgs, ... }:
{
  environment.systemPackages = [
    _inputs.nib.packages.${pkgs.stdenv.hostPlatform.system}.default
    pkgs.mcp-language-server
  ];
}
