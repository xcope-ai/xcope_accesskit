# `nix run .#ci`: what upstream's GitHub Actions (`ci.yml`, as it stood at the
# fork point) checked, stage by stage, from one Linux machine and one script.
# CI runs it on this forge's `nix` runner (.forgejo/workflows/ci.yml); a person
# runs the same thing before pushing, and the two cannot disagree because they
# are one build.
#
# # What upstream ran, and where each piece went
#
# Upstream's workflow was a matrix of machines: Windows, macOS, Linux, Android
# (on Linux) and the iOS simulator (on macOS), each running clippy, rustdoc and
# the tests for its own adapter; plus rustfmt and google-java-format, cargo-deny
# for eight targets, and a rebuild of the Android adapter's committed dex. This
# forge has Linux runners on Nix and one Windows runner, and no Mac. So:
#
# - **fmt, fmt-java, deny**: as upstream, here, and `fmt-nix` beside them for
#   the flake this fork added. cargo-deny's `check` includes
#   `advisories`, which fetches the RustSec database on every run and can turn
#   red on an unchanged tree the day an advisory is published; upstream
#   accepted that, and so does this.
# - **clippy and doc, every row**: here, cross-checked for the foreign ones
#   (`--target x86_64-pc-windows-gnu`, `aarch64-apple-darwin`,
#   `aarch64-apple-ios-sim`). A check and a rustdoc link nothing, so the Apple
#   rows need no Apple SDK. Upstream's Windows row was MSVC and this is GNU;
#   the adapter's code has no `target_env` arm, so the two lint the same text.
# - **test**: on the MSRV, as upstream's test job was. The Linux and Android
#   rows run here, as they did on upstream's Linux machine (upstream's Android
#   row runs `accesskit_android`'s host build, and so does this). The Windows
#   row's tests are compiled here (`--no-run`) and run on Windows by
#   .forgejo/workflows/windows.yml, from a bundle `nix run .#windows-bundle`
#   makes out of the same command. **The macOS and iOS rows' tests run
#   nowhere**: there is no Mac on this forge. Their test code is still
#   type-checked and linted, because the clippy rows pass `--all-targets`.
# - **android-dex**: `adapters/android/build-dex.sh`, unchanged, against the
#   SDK nix/android.nix composes, run in a copy of the adapter so the tree is
#   never written, and its output compared with the committed `classes.dex`.
#
# # The toolchains
#
# Two, both from the flake's locked rust-overlay (nix/shared.nix): the newest
# stable in that snapshot for fmt, clippy and doc, and the workspace's
# `rust-version` for the test rows. The stamp line names both, because a
# verdict is about the compilers that reached it.
#
# # How it reports
#
# The first line is the stamp: this build's store path, the number of stages
# it knows (a static count of the `stage` calls in its text, so a stale build
# and a fresh one differ on line one), and the two rustc versions. Each stage
# prints its wall time as it closes, a failing stage is recorded and the run
# continues so one run names every failure, and the last lines are the stages
# sorted by cost and then the verdict, which is the script's last line on
# purpose: it is where a person reading a log looks.
{
  pkgs,
  stableToolchain,
  msrvToolchain,
  windowsToolchain,
  windowsExports,
  android,
}:
pkgs.writeShellApplication {
  name = "ci";
  # Nothing borrowed from the caller's PATH: a tool missing from
  # `runtimeInputs` fails here on every machine, rather than resolving against
  # whatever the machine running it happens to carry.
  inheritPath = false;
  runtimeInputs = [
    stableToolchain
    # The host linker: rustc drives `cc` for every host artifact - a test
    # harness, a build script, a proc macro - and the toolchain carries none.
    pkgs.stdenv.cc
    pkgs.cargo-deny
    pkgs.google-java-format
    pkgs.nixfmt
    pkgs.git
    pkgs.bash
    pkgs.coreutils
    pkgs.findutils
    pkgs.gnugrep
    pkgs.gnused
    pkgs.diffutils
    # `javac`, for build-dex.sh.
    android.androidJdk
  ]
  # The mingw tools rustc finds by name for the Windows target.
  ++ windowsToolchain;
  text = ''
    msrv_rustc="$(PATH="${msrvToolchain}/bin:$PATH" rustc --version)"
    echo "ci: build $0, $(grep -cE '^[[:space:]]*stage "' "$0") stages known," \
      "stable $(rustc --version | cut -d' ' -f2), msrv $(echo "$msrv_rustc" | cut -d' ' -f2)" >&2

    cd "$(git rev-parse --show-toplevel)"
    ${windowsExports}

    # The test rows run on the MSRV toolchain: its bin directory first on
    # PATH, so cargo, rustc and rustdoc are all that release's.
    msrv() {
      PATH="${msrvToolchain}/bin:$PATH" "$@"
    }

    failed=()
    began=$(date +%s%3N)
    stage_names=()
    stage_costs=()
    open_stage=""
    open_since=0
    spent() {
      printf '%d.%03d' "$(( $1 / 1000 ))" "$(( $1 % 1000 ))"
    }
    # A stage is closed by the next one starting, which is also what times a
    # failed one: `fail` records and returns, and the clock is read when the
    # following stage is announced. The last is closed by hand.
    closed() {
      [ -n "$open_stage" ] || return 0
      local took
      took=$(( $(date +%s%3N) - open_since ))
      echo "<== $(spent "$took")s  $open_stage" >&2
      stage_names+=("$open_stage")
      stage_costs+=("$took")
      open_stage=""
    }
    stage() {
      closed
      echo >&2
      echo "==> $1" >&2
      open_stage="$1"
      open_since=$(date +%s%3N)
    }
    fail() {
      failed+=("$1")
      echo "ci: stage '$1' FAILED" >&2
    }

    common=(-p accesskit -p accesskit_consumer -p accesskit_winit)
    windows=(--target x86_64-pc-windows-gnu)
    macos=(--target aarch64-apple-darwin)
    ios=(--target aarch64-apple-ios-sim)

    # ---- formatting ----------------------------------------------------

    stage "fmt: rustfmt --check"
    cargo fmt --all -- --check || fail "fmt"

    stage "fmt-java: google-java-format --aosp (tracked *.java)"
    # Every tracked Java file, as upstream's action formatted every one it
    # found: the adapter's class and the example app's two.
    git ls-files -z '*.java' \
      | xargs -0 -r google-java-format --aosp --dry-run --set-exit-if-changed \
      || fail "fmt-java"

    stage "fmt-nix: nixfmt --check (tracked *.nix)"
    # Not upstream's, which had no Nix: the fork's own flake, held to the
    # formatter its devshell carries.
    git ls-files -z '*.nix' | xargs -0 -r nixfmt --check || fail "fmt-nix"

    # ---- cargo-deny, per target, as upstream's matrix ------------------

    stage "deny: cargo-deny check, eight targets"
    for target in aarch64-apple-darwin aarch64-apple-ios aarch64-linux-android \
      i686-pc-windows-gnu i686-pc-windows-msvc x86_64-pc-windows-gnu \
      x86_64-pc-windows-msvc x86_64-unknown-linux-gnu; do
      echo "cargo deny: $target" >&2
      cargo deny --log-level error --target "$target" check || fail "deny ($target)"
    done

    # ---- clippy, one row per platform ----------------------------------

    stage "clippy (Linux and Android, host): common packages"
    # Upstream's Linux and Android rows both ran this line on a Linux machine;
    # one run of it is both.
    cargo clippy --locked "''${common[@]}" -p example_common --all-targets -- -D warnings \
      || fail "clippy-host"

    stage "clippy (Linux): accesskit_unix, accesskit_atspi_common --all-features"
    cargo clippy --locked -p accesskit_unix --all-targets -- -D warnings || fail "clippy-linux"
    cargo clippy --locked -p accesskit_atspi_common --all-features --all-targets -- -D warnings \
      || fail "clippy-linux"

    stage "clippy (Android, host): accesskit_android"
    cargo clippy --locked -p accesskit_android --all-targets -- -D warnings || fail "clippy-android"

    stage "clippy (Windows, x86_64-pc-windows-gnu): common packages and accesskit_windows"
    cargo clippy --locked "''${common[@]}" -p example_common "''${windows[@]}" --all-targets \
      -- -D warnings || fail "clippy-windows"
    cargo clippy --locked -p accesskit_windows "''${windows[@]}" --all-targets -- -D warnings \
      || fail "clippy-windows"

    stage "clippy (macOS, aarch64-apple-darwin): common packages and accesskit_macos"
    cargo clippy --locked "''${common[@]}" -p example_common "''${macos[@]}" --all-targets \
      -- -D warnings || fail "clippy-macos"
    cargo clippy --locked -p accesskit_macos "''${macos[@]}" --all-targets -- -D warnings \
      || fail "clippy-macos"

    stage "clippy (iOS simulator, aarch64-apple-ios-sim): common packages and accesskit_ios"
    cargo clippy --locked "''${common[@]}" -p example_common "''${ios[@]}" --all-targets \
      -- -D warnings || fail "clippy-ios"
    cargo clippy --locked -p accesskit_ios "''${ios[@]}" --all-targets -- -D warnings \
      || fail "clippy-ios"

    # ---- rustdoc, one row per platform ---------------------------------

    export RUSTDOCFLAGS="-D warnings"
    # `--no-deps`: the rows document this repository's crates and nothing they
    # depend on. Upstream's CI documented every dependency too, which was about
    # nine minutes of an eighteen-minute `ci` run on the forge and checked
    # nothing of ours: `-D warnings` can only fail on this repository's own
    # docs, and a broken intra-doc link into a dependency still fails with it
    # off.

    stage "doc (Linux and Android, host): common packages"
    cargo doc --locked --no-deps "''${common[@]}" --features winit/wayland-dlopen || fail "doc-host"

    stage "doc (Linux): accesskit_unix, accesskit_atspi_common --all-features"
    cargo doc --locked --no-deps -p accesskit_unix || fail "doc-linux"
    cargo doc --locked --no-deps -p accesskit_atspi_common --all-features || fail "doc-linux"

    stage "doc (Android, host): accesskit_android"
    cargo doc --locked --no-deps -p accesskit_android || fail "doc-android"

    stage "doc (Windows, x86_64-pc-windows-gnu): common packages and accesskit_windows"
    cargo doc --locked --no-deps "''${common[@]}" --features winit/wayland-dlopen "''${windows[@]}" \
      || fail "doc-windows"
    cargo doc --locked --no-deps -p accesskit_windows "''${windows[@]}" || fail "doc-windows"

    stage "doc (macOS, aarch64-apple-darwin): common packages and accesskit_macos"
    cargo doc --locked --no-deps "''${common[@]}" --features winit/wayland-dlopen "''${macos[@]}" \
      || fail "doc-macos"
    cargo doc --locked --no-deps -p accesskit_macos "''${macos[@]}" || fail "doc-macos"

    stage "doc (iOS simulator, aarch64-apple-ios-sim): common packages and accesskit_ios"
    cargo doc --locked --no-deps "''${common[@]}" --features winit/wayland-dlopen "''${ios[@]}" \
      || fail "doc-ios"
    cargo doc --locked --no-deps -p accesskit_ios "''${ios[@]}" || fail "doc-ios"

    unset RUSTDOCFLAGS

    # ---- tests, on the MSRV --------------------------------------------

    stage "test (Linux and Android, host, MSRV): common packages"
    msrv cargo test --locked "''${common[@]}" || fail "test-host"

    stage "test (Linux, MSRV): accesskit_atspi_common, accesskit_unix"
    msrv cargo test --locked -p accesskit_atspi_common -p accesskit_unix || fail "test-linux"

    stage "test (Android, host, MSRV): accesskit_android"
    msrv cargo test --locked -p accesskit_android || fail "test-android"

    stage "test (Windows, x86_64-pc-windows-gnu, MSRV): compiled, run by the windows workflow"
    # The commands `nix run .#windows-bundle` builds its executables with, so
    # a branch learns here that the Windows tests stopped compiling; whether
    # they pass is only a Windows machine's to say.
    msrv cargo test --locked --no-run "''${common[@]}" "''${windows[@]}" || fail "test-windows"
    msrv cargo test --locked --no-run -p accesskit_windows "''${windows[@]}" || fail "test-windows"

    # ---- the committed dex ---------------------------------------------

    stage "android-dex: build-dex.sh reproduces the committed classes.dex"
    # In a copy, because the script writes `classes.dex` and `.class` files
    # beside its sources, and a check must not write the tree it checks.
    dex_work="$(mktemp -d)"
    cp -r adapters/android/build-dex.sh adapters/android/java "$dex_work/"
    find "$dex_work/java" -name '*.class' -delete
    if ANDROID_HOME="${android.androidHome}" JAVA_HOME="${android.androidJdk}" \
      bash "$dex_work/build-dex.sh"; then
      if cmp adapters/android/classes.dex "$dex_work/classes.dex"; then
        echo "android-dex: classes.dex is java/ as the pinned javac and d8 build it" >&2
      else
        echo "android-dex: classes.dex is not what java/ builds to; run" >&2
        echo "  ANDROID_HOME=<sdk> adapters/android/build-dex.sh in the devshell and commit it" >&2
        fail "android-dex"
      fi
    else
      fail "android-dex"
    fi
    rm -rf "$dex_work"

    closed

    total=0
    for cost in "''${stage_costs[@]}"; do
      total=$(( total + cost ))
    done
    echo >&2
    echo "ci: where the time went" >&2
    for at in "''${!stage_names[@]}"; do
      printf '%012d\t%s\t%s\n' \
        "''${stage_costs[$at]}" "$(spent "''${stage_costs[$at]}")" "''${stage_names[$at]}"
    done | sort -rn | while IFS="$(printf '\t')" read -r _ took name; do
      printf '  %9ss  %s\n' "$took" "$name" >&2
    done
    echo "  $(spent "$total")s  ''${#stage_names[@]} stages closed" >&2
    echo "  $(spent "$(( $(date +%s%3N) - began ))")s  the whole run" >&2

    echo >&2
    if [ "''${#failed[@]}" -gt 0 ]; then
      echo "ci: FAILED stages: ''${failed[*]}" >&2
      exit 1
    fi
    echo "ci: all stages green" >&2
  '';
}
