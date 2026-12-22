{ _inputs, pkgs, ... }:
let
  vibe = _inputs.numtide-llm-agents.packages.${pkgs.stdenv.hostPlatform.system}.mistral-vibe;
in
{
  nixpkgs.overlays = [
    (final: prev: {
      mistral-vibe = vibe;
    })
  ];
}
