{ _inputs, pkgs, ... }:
let
  python =
    _inputs.numtide-llm-agents.inputs.nixpkgs.legacyPackages.${pkgs.stdenv.hostPlatform.system}.python3;
  vibePackage = _inputs.numtide-llm-agents.packages.${pkgs.stdenv.hostPlatform.system}.mistral-vibe;
  # The wrapper embeds this path in the parent script, but vibe-acp starts
  # child Python processes for background tools. Export it to those children too.
  vibe = vibePackage.overrideAttrs (old: {
    makeWrapperArgs = (old.makeWrapperArgs or [ ]) ++ [
      "--prefix"
      "PYTHONPATH"
      ":"
      "${placeholder "out"}/${python.sitePackages}:${python.pkgs.makePythonPath vibePackage.dependencies}"
    ];
  });
in
{
  nixpkgs.overlays = [
    (final: prev: {
      mistral-vibe = vibe;
    })
  ];
}
