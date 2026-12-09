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
    "nixpkgs-26_05" = {
      url = "github:NixOS/nixpkgs/nixos-26.05";
    };
    # "nixpkgs-26.11" = {
    #   url = "github:NixOS/nixpkgs/nixos-26.11";
    # };
    "nixpkgs-unstable" = {
      url = "github:NixOS/nixpkgs/nixos-unstable";
    };
    arbel-ssh-askpass = {
      inputs.nixpkgs.follows = "nixpkgs-unstable";
      url = "git+https://forgejo.spacetime.technology/arbel/ssh-askpass";
    };
    armbian-kernel = {
      inputs.nixpkgs.follows = "nixpkgs-26_05";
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
      inputs.nixpkgs.follows = "nixpkgs-26_05";
      url = "github:nix-community/home-manager";
    };
    nh = {
      url = "github:nix-community/nh?ref=v4.5.0";
    };
    nix-post-build-hook-queue = {
      url = "github:newam/nix-post-build-hook-queue";
    };
    nixocaine = {
      inputs.nixpkgs.follows = "nixpkgs-26_05";
      url = "https://git.madhouse-project.org/iocaine/nixocaine/archive/stable.tar.gz";
    };
    nixos-hardware = {
      url = "github:NixOS/nixos-hardware/master";
    };
    nixos-wsl = {
      url = "github:x13-me/NixOS-WSL/main";
    };
    numtide-llm-agents = {
      url = "github:numtide/llm-agents.nix";
    };
    panafan = {
      inputs.nixpkgs.follows = "nixpkgs-unstable";
      url = "github:x13-me/panafan?ref=main";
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
      nixpkgs = inputs."nixpkgs-26_05";

      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;

      # Modules live in ./0 as <name>/default.nix; nested dirs give nested
      # names (e.g. "nixpkgs/26/05"). Any directory containing a default.nix
      # is a module. Path components starting with "_" are skipped (parked
      # modules, e.g. 0/nixpkgs/26/_11). Cross-module dependencies are plain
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

      # Upstream NixOS modules that local modules in ./0 layer overrides on
      # top of. These have to be imported here, at flake-output level: putting
      # them in a local module's `imports` via `_inputs` would recurse through
      # `_module.args` while resolving imports.
      upstreamImports = {
        # 0/paseo/{default,service,proxy}.nix read and set services.paseo.*
        # (enable, package, user, group, settings, port, ...), all of which
        # are declared by the upstream paseo module. Without it, configuring
        # any of them fails with "option `services.paseo.enable' does not
        # exist".
        paseo = [ inputs.paseo.nixosModules.default ];
      };

      mkMod = modName: {
        imports = [ overlayModule ] ++ (upstreamImports.${modName} or [ ]) ++ [ ./0/${modName} ];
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
          imports = [ overlayModule ]
            ++ builtins.concatLists (builtins.attrValues upstreamImports)
            ++ map (modName: ./0/${modName}) modNames;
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
