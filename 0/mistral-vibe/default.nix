{
  _inputs,
  lib,
  pkgs,
  ...
}:
let
  # numtide ships vibe 3.2.1 with a vendored acp 0.10.1, but vibe imports the
  # >= 1.0.0 acp.schema surface (upstream pins ==1.0.0; the wheel numtide
  # builds from is unpinned, so the build missed the skew) and vibe-acp dies
  # at spawn: ImportError: cannot import name 'AcpMcpServer' from 'acp.schema'.
  # Their pending fix (numtide/llm-agents.nix#13071) pins 0.11.0, still too
  # old for 3.2.1 (ElicitationOtherPropertySchema next). Swap the vendored
  # acp for 1.0.0 by intercepting the callPackage their package.nix resolves
  # the vendored files with; drop this module once numtide ships acp >= 1.0.0.
  agent-client-protocol-1 =
    python3:
    python3.pkgs.buildPythonPackage rec {
      pname = "agent-client-protocol";
      version = "1.0.0";
      pyproject = true;

      src = pkgs.fetchPypi {
        pname = "agent_client_protocol";
        inherit version;
        hash = "sha256-JJFNmZaq7rCJMRkTgtDKECi4N0PieXzAXe05s7t1RCU=";
      };

      build-system = with python3.pkgs; [ pdm-backend ];
      dependencies = with python3.pkgs; [ pydantic ];
      pythonImportsCheck = [ "acp" ];
    };

  vibe =
    (_inputs.numtide-llm-agents.packages.${pkgs.stdenv.hostPlatform.system}.mistral-vibe).override
      {
        callPackage =
          path: args:
          if lib.hasSuffix "agent-client-protocol.nix" (toString path) then
            agent-client-protocol-1 args.python3
          else
            # numtide's harness now needs `formatelf`, a package from their
            # own scope rather than nixpkgs. Delegate to a callPackage whose
            # auto-args include numtide's packages, so their vendored files
            # resolve the same way they do upstream (plain `pkgs.callPackage`
            # can't find `formatelf`).
            lib.callPackageWith (
              _inputs.numtide-llm-agents.packages.${pkgs.stdenv.hostPlatform.system} // pkgs
            ) path args;
      };
in
{
  nixpkgs.overlays = [
    (final: prev: {
      mistral-vibe = vibe;
    })
  ];
}
