{
  pkgs,
  ...
}:
{
  nix-lsp = pkgs.runCommand "nix-lsp-0.0.0" { } ''
    mkdir -p $out
    cp ${./paseo-plugin.json} $out/paseo-plugin.json
    cp ${./package.json} $out/package.json
    cp ${./tsconfig.json} $out/tsconfig.json
    cp ${./index.server.ts} $out/index.server.ts
  '';
}
