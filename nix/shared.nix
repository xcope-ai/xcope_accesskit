{ pkgs }:
let
  inherit (pkgs) lib;

  # The foreign targets CI checks from Linux, one entry per row of the matrix
  # upstream's GitHub Actions ran on a machine of that platform:
  #
  # - x86_64-pc-windows-gnu, for the Windows adapter: linted, documented and
  #   its tests compiled here, then run on the forge's Windows runner
  #   (.forgejo/workflows/windows.yml). The GNU flavor rather than MSVC
  #   because its linker is a mingw gcc nixpkgs builds for a Linux host
  #   (`windowsEnv` below), where MSVC needs Microsoft's SDK and linker.
  # - aarch64-apple-darwin and aarch64-apple-ios-sim, for the macOS and iOS
  #   adapters: linted and documented only. The objc2 family binds AppKit
  #   and UIKit through `extern` declarations, so a check and a rustdoc need
  #   no Apple SDK; nothing links for either, and nothing is run on either,
  #   because no machine here is a Mac.
  foreignTargets = [
    "x86_64-pc-windows-gnu"
    "aarch64-apple-darwin"
    "aarch64-apple-ios-sim"
  ];

  # Stable, as upstream's clippy, doc and fmt jobs use. Upstream's is
  # whatever stable was on the day a job ran; this one is the newest stable
  # in the locked rust-overlay snapshot, so it moves only with
  # `nix flake update rust-overlay` and a new lint cannot redden an
  # unchanged tree overnight.
  stableToolchain = pkgs.rust-bin.stable.latest.default.override {
    extensions = [
      "clippy"
      "rustfmt"
      "rust-src"
    ];
    targets = foreignTargets;
  };

  # The MSRV, read from the workspace's `rust-version` the way upstream's
  # `find-msrv` job read it, so a bump there moves this toolchain in the same
  # change. Upstream ran every `cargo test` row on it, which makes the test
  # rows the MSRV check; so do these, and the Windows test binaries are
  # compiled with it too. rust-overlay names releases with three components
  # and `rust-version` is usually written with two.
  msrv = (lib.importTOML ../Cargo.toml).workspace.package.rust-version;
  msrvFull = if lib.length (lib.splitString "." msrv) == 2 then "${msrv}.0" else msrv;
  msrvToolchain = pkgs.rust-bin.stable.${msrvFull}.default.override {
    targets = [ "x86_64-pc-windows-gnu" ];
  };

  # The Windows cross environment. rustc links a Windows executable by
  # shelling out to a mingw-w64 gcc, and the `windows` crates declare their
  # imports `raw-dylib`, for which rustc runs `x86_64-w64-mingw32-dlltool`
  # found by that name on PATH - so the wrapper's bin directory goes on PATH
  # (`windowsToolchain`) as well as into the linker variable. Every name in
  # it carries the target prefix, so nothing on it shadows a host tool.
  #
  # The wrapper is the stock mingw gcc with one search path added: Rust's
  # standard library for this target links `-l:libpthread.a`, the static
  # winpthreads archive, which the stock wrapper's search path does not hold.
  # Static, so a test executable carries no winpthreads DLL to ship with it.
  mingwCc = pkgs.pkgsCross.mingwW64.stdenv.cc.override (old: {
    extraBuildCommands = (old.extraBuildCommands or "") + ''
      echo "-L${pkgs.pkgsCross.mingwW64.windows.pthreads}/lib" >> $out/nix-support/cc-ldflags
    '';
  });
  mingwPrefix = "${mingwCc}/bin/${mingwCc.targetPrefix}";
  windowsToolchain = [ mingwCc ];
  windowsEnv = {
    CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "${mingwPrefix}gcc";
    CC_x86_64_pc_windows_gnu = "${mingwPrefix}gcc";
    AR_x86_64_pc_windows_gnu = "${mingwPrefix}ar";
  };

  # `export` lines for a script, from `windowsEnv`.
  windowsExports = lib.concatStringsSep "\n" (
    lib.mapAttrsToList (name: value: "export ${name}=${lib.escapeShellArg value}") windowsEnv
  );
in
{
  inherit
    stableToolchain
    msrv
    msrvToolchain
    windowsToolchain
    windowsEnv
    windowsExports
    ;
}
