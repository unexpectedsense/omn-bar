{
  description = "omn-shell, a desktop shell for niri built with Rune";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, rust-overlay }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
      };
      rustToolchain = pkgs.rust-bin.stable."1.99.1".default;
      rustPlatform = pkgs.makeRustPlatform {
        cargo = rustToolchain;
        rustc = rustToolchain;
      };
      source = pkgs.lib.cleanSourceWith {
        src = ./.;
        filter = path: type:
          pkgs.lib.cleanSourceFilter path type
          && baseNameOf path != "target"
          && baseNameOf path != "result";
      };
      runtimeLibraries = with pkgs; [
        wayland
        libxkbcommon
        libglvnd
        vulkan-loader
        libx11
        libxcursor
        libxi
        libxrandr
        fontconfig
        freetype
      ];
      # Every git package comes from the same repository and rev, so they share one hash.
      gitPackages = [
        "accesskit_atspi_common-0.21.1"
        "accesskit_macos-0.27.2"
        "accesskit_windows-0.35.2"
        "naga-30.0.1"
        "parley_engine-0.12.0"
        "rune-0.0.1"
        "rune-core-0.0.1"
        "rune-edit-0.0.1"
        "rune-gpu-0.0.1"
        "rune-image-0.0.1"
        "rune-media-0.0.1"
        "rune-motion-0.1.0"
        "rune-spell-0.0.1"
        "rune-staging-0.0.1"
        "rune-taffy-0.0.1"
        "rune-text-0.0.1"
        "rune-tiny-skia-path-0.11.4"
        "sctk-adwaita-0.10.1"
        "wgpu-hal-30.0.1"
        "winit-0.30.13"
      ];
      omn-bar = rustPlatform.buildRustPackage {
        pname = "omn-bar";
        version = "0.0.1";
        src = source;
        buildAndTestSubdir = "crates/omn-bar";
        cargoLock = {
          lockFile = ./Cargo.lock;
          outputHashes = pkgs.lib.genAttrs gitPackages (_: "sha256-F86bnJwt58kJ3zkZCeUklQ+HViWcRTekFuFjdOF+pN4=");
        };
        nativeBuildInputs = with pkgs; [ pkg-config makeWrapper ];
        buildInputs = runtimeLibraries;
        doCheck = true;
        # Cargo vendors a git workspace member as `<name>-<version>/`, but `rune-text`
        # includes `../../../rune/assets/*.ttf`; alias whichever `rune-<version>` the
        # lock resolved back to `rune`.
        preBuild = ''
          for dir in "$NIX_BUILD_TOP"/cargo-vendor-dir/rune-[0-9]*; do
            if [ -d "$dir" ]; then
              ln -sfn "$dir" "$NIX_BUILD_TOP/cargo-vendor-dir/rune"
            fi
          done
        '';
        postFixup = ''
          wrapProgram $out/bin/omn-bar \
            --prefix LD_LIBRARY_PATH : "${pkgs.lib.makeLibraryPath runtimeLibraries}"
        '';
        meta = {
          description = "Frosted Wayland bar built with Rune";
          platforms = [ system ];
          mainProgram = "omn-bar";
        };
      };
    in
    {
      packages.${system} = {
        default = omn-bar;
        omn-bar = omn-bar;
      };
      apps.${system} = {
        default = {
          type = "app";
          program = "${omn-bar}/bin/omn-bar";
        };
        omn-bar = self.apps.${system}.default;
      };
      devShells.${system}.default = pkgs.mkShell {
        packages = [ rustToolchain pkgs.pkg-config ];
        buildInputs = runtimeLibraries;
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtimeLibraries;
      };
    };
}
