# The devshell: the stable toolchain with every foreign target CI checks, the
# mingw linker that makes `cargo build --target x86_64-pc-windows-gnu` an
# ordinary invocation, and the Android SDK and JDK that
# `adapters/android/build-dex.sh` needs (ANDROID_HOME is set). The MSRV
# toolchain is not in the shell: `nix run .#ci` carries it for the test rows,
# and one `cargo` on PATH is what keeps a shell unambiguous.
{
  pkgs,
  stableToolchain,
  windowsToolchain,
  windowsEnv,
  android,
}:
pkgs.mkShell (
  {
    packages = [
      stableToolchain
      pkgs.stdenv.cc
      pkgs.cargo-deny
      pkgs.google-java-format
      pkgs.nixfmt
      android.androidJdk
    ];
    ANDROID_HOME = android.androidHome;
    JAVA_HOME = "${android.androidJdk}";
    # The mingw tools rustc finds by name when it links for Windows - the
    # import-library tool above all, which no variable names - on PATH
    # rather than in `packages`: a compiler in `packages` also runs its
    # wrapper's setup hook against this shell, and PATH is the only part of
    # it rustc needs.
    shellHook = ''
      export PATH="${pkgs.lib.makeBinPath windowsToolchain}''${PATH:+:$PATH}"
    '';
  }
  // windowsEnv
)
