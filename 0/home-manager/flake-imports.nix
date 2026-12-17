# The upstream home-manager NixOS module, spliced by flake.nix where `inputs`
# is in lexical scope. Importing it from inside the module itself would
# recurse: `imports` cannot reference the `_inputs` module arg.
inputs: [ inputs.home-manager.nixosModules.home-manager ]
