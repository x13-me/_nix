{ lib, pkgs, ... }:
{
  imports = [ ../llm-agents ];

  environment.systemPackages = [ pkgs.mistral-vibe ];

  nixpkgs.overlays = lib.mkAfter [
    (
      _final: prev:
      let
        python = prev.python3;
        vibePackage = prev.llm-agents.mistral-vibe;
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
        mistral-vibe = vibe;
      }
    )
  ];
}
