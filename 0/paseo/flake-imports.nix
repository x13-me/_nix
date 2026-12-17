# Modules from the paseo flake, spliced by flake.nix where `inputs` is in
# lexical scope. Importing them from inside the module itself would recurse:
# `imports` cannot reference the `_inputs` module arg.
inputs: [ inputs.paseo.nixosModules.paseo ]
