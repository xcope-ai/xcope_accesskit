{
  description = "xcope_accesskit - the AccessKit fork carried for an interface toolkit: toolchains and CI";

  # Thin on purpose: everything substantive lives under `nix/`. The flake
  # exists for CI (.forgejo/workflows/), which runs on this forge's `nix`
  # runners, and for a devshell that builds every target that CI checks.
  inputs = {
    nixpkgs.url = "nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    { nixpkgs, rust-overlay, ... }:
    let
      # x86_64-linux alone: it is the one system the forge's runners and the
      # maintainers' machines are, and the two cross halves CI needs - the
      # mingw gcc for the Windows target and the Android SDK for the dex
      # check - are exercised from nowhere else. A second system is a line
      # here once somebody runs it.
      system = "x86_64-linux";
      pkgs = import nixpkgs {
        inherit system;
        overlays = [ (import rust-overlay) ];
        # The Android SDK is unfree and gated behind Google's license, which
        # androidenv refuses to compose until it is accepted in config as
        # well as at the override site in nix/android.nix. Nothing else this
        # flake builds is unfree.
        config = {
          allowUnfree = true;
          android_sdk.accept_license = true;
        };
      };
      perSystem = import ./nix/per-system.nix { inherit pkgs; };
    in
    {
      packages.${system} = perSystem.packages;
      devShells.${system}.default = perSystem.devShell;
    };
}
