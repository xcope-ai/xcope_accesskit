# Everything flake.nix exposes, assembled from the toolchains in shared.nix.
{ pkgs }:
let
  shared = import ./shared.nix { inherit pkgs; };
  android = import ./android.nix { inherit pkgs; };
  inherit (shared)
    stableToolchain
    msrvToolchain
    windowsToolchain
    windowsEnv
    windowsExports
    ;
in
{
  packages = {
    # `nix run .#ci`: upstream's CI, stage by stage, from Linux.
    ci = import ./scripts/ci.nix {
      inherit
        pkgs
        stableToolchain
        msrvToolchain
        windowsToolchain
        windowsExports
        android
        ;
    };
    # `nix run .#windows-bundle -- <dir>`: the Windows test executables and the
    # script that runs them, for .forgejo/workflows/windows.yml or a hand run.
    windows-bundle = import ./scripts/windows-bundle.nix {
      inherit
        pkgs
        msrvToolchain
        windowsToolchain
        windowsExports
        ;
    };
  };

  devShell = import ./devshell.nix {
    inherit
      pkgs
      stableToolchain
      windowsToolchain
      windowsEnv
      android
      ;
  };
}
