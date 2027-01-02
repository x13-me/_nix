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
    "nixpkgs-unstable" = {
      url = "github:NixOS/nixpkgs/nixos-unstable";
    };
    # Pinned master commit (PR #607168 merge): carries the platformio
    # marshmallow override fix not yet in nixos-unstable.
    nixpkgs-versioned = {
      url = "github:NixOS/nixpkgs/68491f2a04fb7a8bd48dd1ce1dca95b262d56685";
    };
    arbel-ssh-askpass = {
      inputs.nixpkgs.follows = "nixpkgs-unstable";
      url = "git+https://forgejo.spacetime.technology/arbel/ssh-askpass";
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
      url = "github:nix-community/home-manager/release-26.11";
    };
    nh = {
      url = "github:nix-community/nh";
    };
    nix-post-build-hook-queue = {
      url = "github:newam/nix-post-build-hook-queue";
    };
    nixocaine = {
      inputs.nixpkgs.follows = "nixpkgs-26_11";
      url = "https://git.madhouse-project.org/iocaine/nixocaine/archive/stable.tar.gz";
    };
    nib = {
      url = "github:manic-systems/nib";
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
    plasma-manager = {
      url = "github:nix-community/plasma-manager/trunk";
    };
    solidcraft = {
      inputs.nixpkgs.follows = "nixpkgs-unstable";
      url = "github:tangency-labs/solidcraft?ref=release";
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

      # Modules that wrap modules from other flakes declare them in a
      # flake-imports.nix next to their default.nix, spliced here where
      # `inputs` is lexically in scope.
      flakeImports =
        modName:
        if builtins.pathExists ./0/${modName}/flake-imports.nix then
          import ./0/${modName}/flake-imports.nix inputs
        else
          [ ];

      mkMod = modName: {
        imports = [ overlayModule ] ++ [ ./0/${modName} ] ++ flakeImports modName;
        _module.args = {
          _inputs = inputs;
        };
      };

      modules = nixpkgs.lib.genAttrs modNames mkMod;

      # Packages shipped by this flake live in ./pkgs, one directory per
      # project with a default.nix, each a function { pkgs, system, lib }
      # returning an attrset of derivations. Drop a directory in to ship
      # another project.
      pkgsFiles = nixpkgs.lib.concatMap (
        name:
        let
          type = (builtins.readDir ./pkgs).${name};
          path = ./pkgs + "/${name}";
        in
        nixpkgs.lib.optional (type == "directory" && builtins.pathExists (path + "/default.nix")) (
          path + "/default.nix"
        )
      ) (builtins.attrNames (builtins.readDir ./pkgs));

      mkPackages =
        pkgs: system:
        nixpkgs.lib.foldl' (
          acc: file:
          acc
          // (import file {
            inherit pkgs system;
            inherit (pkgs) lib;
          })
        ) { } pkgsFiles;

      # Overlay adding the shipped packages to nixpkgs.
      overlay = _final: prev: mkPackages prev prev.stdenv.hostPlatform.system;

      # Module that only adds the shipped packages to nixpkgs, for consumers
      # who don't want the mega-module (nixosModules.default).
      overlayModule = _: {
        nixpkgs.overlays = [ overlay ];
      };

      allNixosModules = modules // {
        overlay = overlayModule;
        default = {
          imports = [
            overlayModule
          ]
          ++ map (modName: ./0/${modName}) modNames
          ++ nixpkgs.lib.concatMap flakeImports modNames;
          _module.args = {
            _inputs = inputs;
          };
        };
      };
    in
    {
      nixosModules = allNixosModules;

      packages = forAllSystems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          all = mkPackages pkgs system;
        in
        all
        // {
          default = pkgs.linkFarm "${system}" (
            nixpkgs.lib.mapAttrsToList (name: path: { inherit name path; }) all
          );
        }
      );

      overlays.default = overlay;

      legacyPackages = forAllSystems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          mkUpdater =
            name:
            pkgs.writeShellApplication {
              inherit name;
              runtimeInputs = with pkgs; [
                bash
                coreutils
                curl
                findutils
                git
                gnugrep
                gnused
                jq
                nix
              ];
              text = ''
                set +o nounset
                set +o pipefail
                ${builtins.readFile (./updaters + "/${name}.sh")}
              '';
              checkPhase = "true";
            };
        in
        {
          updaters = {
            update-backplane = mkUpdater "update-backplane";
            update-helium = mkUpdater "update-helium";
          };
        }
      );

      formatter = forAllSystems (system: nixpkgs.legacyPackages.${system}.nixfmt-tree);
    };
}
