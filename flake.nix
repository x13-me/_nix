{
  description = "x13.me Nix modules flake";

  # Public binary cache for this flake, appended when commands run with
  # --accept-flake-config. `extra-*` is load-bearing: plain substituters/
  # trusted-public-keys would REPLACE the CI-configured caches and keys and
  # force a source bootstrap. CI pushes build outputs here (see
  # .github/workflows/nix-build.yml); consumers pull them automatically.
  nixConfig = {
    extra-substituters = [ "https://x13.cachix.org" ];
    extra-trusted-public-keys = [
      "x13.cachix.org-1:+6Eqv1V8J356Krr1jHrho52ecbP2JzqCClUQPdf6aHU="
    ];
  };

  inputs = {
    "nixpkgs-26_11" = {
      url = "github:NixOS/nixpkgs/nixos-26.11";
    };
    # Back-compat alias: the CI module-build harness still reads
    # `flake.inputs."nixpkgs-26_05"` to get `lib` for instantiating modules.
    # Keep that name resolving to the pinned 26.11 nixpkgs so `builtins.getFlake`
    # consumers don't break on the input rename. `follows` needs no lock entry.
    "nixpkgs-26_05" = {
      follows = "nixpkgs-26_11";
    };
    "nixpkgs-unstable" = {
      url = "github:NixOS/nixpkgs/nixos-unstable";
    };
    arbel-ssh-askpass = {
      inputs.nixpkgs.follows = "nixpkgs-unstable";
      url = "git+https://forgejo.spacetime.technology/arbel/ssh-askpass";
    };
    armbian-kernel = {
      inputs.nixpkgs.follows = "nixpkgs-26_11";
      url = "github:x13-me/armbian-kernel";
    };
    atuin = {
      inputs.nixpkgs.follows = "nixpkgs-unstable";
      url = "github:atuinsh/atuin";
    };
    determinate = {
      url = "https://flakehub.com/f/DeterminateSystems/determinate/*";
    };
    home-manager = {
      inputs.nixpkgs.follows = "nixpkgs-26_11";
      url = "github:nix-community/home-manager";
    };
    nh = {
      url = "github:nix-community/nh?ref=v4.5.0";
    };
    nix-post-build-hook-queue = {
      url = "github:newam/nix-post-build-hook-queue";
    };
    nixocaine = {
      inputs.nixpkgs.follows = "nixpkgs-26_11";
      url = "https://git.madhouse-project.org/iocaine/nixocaine/archive/stable.tar.gz";
    };
    nixos-hardware = {
      url = "github:NixOS/nixos-hardware/master";
    };
    numtide-llm-agents = {
      url = "github:numtide/llm-agents.nix";
    };
    paseo = {
      inputs.nixpkgs.follows = "nixpkgs-unstable";
      url = "github:getpaseo/paseo";
    };
    picoforge = {
      url = "github:librekeys/picoforge";
    };
    vscode-server = {
      url = "github:nix-community/nixos-vscode-server";
    };
    zeditor = {
      url = "github:zed-industries/zed";
    };
  };

  outputs =
    {
      self,
      nixpkgs-unstable,
      ...
    }@inputs:
    let
      nixpkgs = inputs."nixpkgs-26_11";

      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;

      # Modules live in ./0 as <name>/default.nix; nested dirs give nested
      # names (e.g. "some/deep/module"). Any directory containing a default.nix
      # is a module. Path components starting with "_" are skipped (parked
      # modules). Cross-module dependencies are plain
      # imports inside the module files (0/helium imports ../x and
      # ../adnauseam) — no per-name special cases here.
      discover =
        base: prefix:
        let
          entries = builtins.readDir base;
          names = builtins.filter (n: !(nixpkgs.lib.hasPrefix "_" n)) (builtins.attrNames entries);
        in
        nixpkgs.lib.concatMap (
          name:
          let
            path = base + "/${name}";
          in
          if entries.${name} == "directory" then
            if builtins.pathExists (path + "/default.nix") then
              [ (prefix + name) ]
            else
              discover path (prefix + name + "/")
          else
            [ ]
        ) names;

      modNames = discover ./0 "";

      # Some local modules are thin customisations of a flake input that
      # provides the real NixOS module (e.g. 0/paseo sets `services.paseo.*`
      # options that the upstream paseo module declares). Import those here,
      # where `inputs` is available directly. Doing it inside the module would
      # make the module system resolve `_module.args` (and thus `config`)
      # while computing `imports`, which loops.
      upstreamModuleFor = modName:
        nixpkgs.lib.optional (
          builtins.hasAttr modName inputs && inputs.${modName} ? nixosModules.default
        ) inputs.${modName}.nixosModules.default;

      mkMod = modName: {
        imports = [ overlayModule ] ++ [ ./0/${modName} ] ++ upstreamModuleFor modName;
        _module.args = {
          _inputs = inputs;
        };
      };

      modules = nixpkgs.lib.genAttrs modNames mkMod;

      # Packages shipped by this flake live in ./pkgs, one file per project,
      # each a function { pkgs, system, lib } returning an attrset of
      # derivations. Drop a file in to ship another project.
      pkgsFiles = map (f: ./pkgs + "/${f}") (
        nixpkgs.lib.filter (
          f: nixpkgs.lib.hasSuffix ".nix" f && !(nixpkgs.lib.hasSuffix "-versions.nix" f)
        ) (builtins.attrNames (builtins.readDir ./pkgs))
      );

      mkPackages =
        pkgs: system:
        nixpkgs.lib.foldl' (
          acc: file:
          acc
          // (import file {
            inherit pkgs system;
            lib = pkgs.lib;
          })
        ) { } pkgsFiles;

      # Overlay adding the shipped packages to nixpkgs.
      overlay = final: prev: mkPackages prev prev.stdenv.hostPlatform.system;

      # Module that only adds the shipped packages to nixpkgs, for consumers
      # who don't want the mega-module (nixosModules.default).
      overlayModule = { ... }: {
        nixpkgs.overlays = [ overlay ];
      };
    in
    {
      nixosModules = modules // {
        overlay = overlayModule;
        default = {
          imports = [ overlayModule ] ++ map (modName: ./0/${modName}) modNames
            ++ nixpkgs.lib.concatMap upstreamModuleFor modNames;
          _module.args = {
            _inputs = inputs;
          };
        };
      };

      packages = forAllSystems (system: mkPackages nixpkgs.legacyPackages.${system} system);

      overlays.default = overlay;

      formatter = forAllSystems (system: nixpkgs.legacyPackages.${system}.nixfmt-tree);
    };
}
