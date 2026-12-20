{
  description = "Bank Bobbery: a top-down heist on foot, and a headless server to play it together";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  # Builds the dependencies as a derivation of their own. Bevy and lightyear
  # are most of the build, and they only change when Cargo.lock does -- so a
  # pin bump that only touched the game's own code reuses them from the store.
  inputs.crane.url = "github:ipetkov/crane";

  outputs =
    {
      self,
      nixpkgs,
      crane,
    }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      eachSystem = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});

      src = nixpkgs.lib.cleanSourceWith {
        src = ./.;
        filter = path: type: !(type == "directory" && builtins.elem (baseNameOf path) [ "target" "result" ]);
      };

      packagesFor =
        pkgs:
        let
          craneLib = crane.mkLib pkgs;

          # The whole tree, not craneLib.cleanCargoSource: the client
          # include_bytes! the clips under sounds/ and the shader.
          common = {
            pname = "bankbobbery";
            version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).package.version;
            inherit src;
            strictDeps = true;
            meta.mainProgram = "bankbobbery";
          };

          # Each build pairs with its own dependency derivation: the features
          # differ, so the compiled crates do too.
          build =
            args:
            craneLib.buildPackage (
              args // { cargoArtifacts = craneLib.buildDepsOnly (builtins.removeAttrs args [ "meta" ]); }
            );

          # Headless: no `client` feature, so no wgpu, winit, Wayland, X11,
          # audio or sounds are compiled or linked (see Cargo.toml). This is
          # what runs at bank.buggly.de.
          bankbobbery-server = build (
            common
            // {
              cargoExtraArgs = "--locked --no-default-features";
            }
          );

          # The game. ALSA is linked; the GPU loader and the window system are
          # opened at run time, so the wrapper below names them.
          bankbobbery-client = build (
            common
            // {
              nativeBuildInputs = [ pkgs.pkg-config ];
              buildInputs = [ pkgs.alsa-lib ];
            }
          );

          runtimeLibs = with pkgs; [
            vulkan-loader
            libxkbcommon
            wayland
            libx11
            libxcursor
            libxi
            libxrandr
          ];

          bankbobbery = pkgs.symlinkJoin {
            name = "bankbobbery";
            paths = [ bankbobbery-client ];
            nativeBuildInputs = [ pkgs.makeWrapper ];
            postBuild = ''
              wrapProgram "$out/bin/bankbobbery" \
                --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath runtimeLibs}
            '';
            meta.mainProgram = "bankbobbery";
          };
        in
        {
          inherit bankbobbery bankbobbery-server;
          default = bankbobbery;
        };
    in
    {
      packages = eachSystem packagesFor;
    };
}
