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
            # Upstream calls its nested package files from an in-repo scope
            # that supplies helpers such as `formatelf`. Plain
            # pkgs.callPackage can't resolve those, so carry the scope's
            # formatelf to the files that ask for it (e.g. the new
            # mistralai-vibe-harness.nix). Only pass it where declared:
            # nixpkgs lambdas reject undeclared arguments.
            pkgs.callPackage path (
              args
              // lib.optionalAttrs (builtins.hasAttr "formatelf" (builtins.functionArgs (import path))) {
                formatelf =
                  _inputs.numtide-llm-agents.packages.${pkgs.stdenv.hostPlatform.system}.formatelf or null;
              }
            );
      };
in
{
  nixpkgs.overlays = [
    (final: prev: {
      mistral-vibe = vibe;
    })
  ];
}
