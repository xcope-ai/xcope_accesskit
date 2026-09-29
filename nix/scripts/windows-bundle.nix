# `nix run .#windows-bundle -- <out-dir>`: the Windows test executables,
# cross-built here, stripped, hashed and put in one directory with the script
# that runs them on Windows.
#
# Upstream's Windows row ran `cargo test` for the common packages and for
# `accesskit_windows` on a Windows machine. This forge has one Windows runner
# and builds nothing on it: the same two commands run here with `--no-run`
# for `x86_64-pc-windows-gnu`, on the MSRV toolchain upstream's test job used
# and the flake's mingw linker (nix/shared.nix), and the executables cargo
# reports are what the Windows runner executes. A Windows machine compiling
# for itself would be a second compiler, and its verdict would be about a
# different binary from the one every Linux row checked.
#
# **One bundle for two consumers, which is why this is a flake app and not a
# workflow step.** CI's Windows job (.forgejo/workflows/windows.yml) uploads
# the directory this writes and runs it on the Windows runner; a person
# checking a change on a Windows machine by hand copies the same directory and
# runs the same script.
#
# # What the directory holds
#
# - One stripped `<crate>.exe` per test harness cargo reports: the unit tests
#   of `accesskit`, `accesskit_consumer`, `accesskit_winit` and
#   `accesskit_windows`. The last holds the adapter's UIA tests, which create
#   real windows and read them back through `IUIAutomation` - the tests Wine
#   cannot run (its UIA client returns `E_NOTIMPL`). Doctests are not here:
#   rustdoc compiles them at run time, which needs the compiler on Windows,
#   so they run on the Linux rows only.
# - `run.ps1` (nix/scripts/windows-bundle.ps1): verifies every file against
#   the manifest, runs each entry of `runs` in order with its timeout, and
#   stops at the first that fails, naming it. Windows PowerShell 5.1.
# - `manifest.json`: the commit and whether the tree had modified tracked
#   files, the target, the toolchain, every file's name, size and sha256, and
#   the `runs` list. The list lives here, not in the workflow, so that the job
#   and a person run the same invocations.
#
# Each run's timeout is 300 s: a ceiling on a wedged run, never a sample. The
# adapter's tests wait at most five seconds for each UIA event, and there are
# a handful of them.
{
  pkgs,
  msrvToolchain,
  windowsToolchain,
  windowsExports,
}:
pkgs.writeShellApplication {
  name = "windows-bundle";
  inheritPath = false;
  runtimeInputs = [
    msrvToolchain
    pkgs.stdenv.cc
    pkgs.coreutils
    pkgs.findutils
    pkgs.gnugrep
    pkgs.gnused
    pkgs.git
    pkgs.jq
  ]
  ++ windowsToolchain;
  text = ''
    if [ "$#" -ne 1 ]; then
      echo "windows-bundle <out-dir>: builds the Windows test executables into <out-dir>" >&2
      exit 2
    fi
    out="$(realpath -m "$1")"
    if [ -e "$out" ] && [ -n "$(ls -A "$out")" ]; then
      echo "windows-bundle: $out exists and is not empty; name a new directory" >&2
      exit 2
    fi

    cd "$(git rev-parse --show-toplevel)"
    ${windowsExports}

    target=x86_64-pc-windows-gnu
    json="$(mktemp)"
    trap 'rm -f "$json"' EXIT

    # Upstream's two invocations, kept apart as they were so each resolves its
    # features as it did there. `json-render-diagnostics` keeps a failing
    # build readable on stderr while the artifact lines go to the file.
    cargo test --locked --no-run --target "$target" \
      -p accesskit -p accesskit_consumer -p accesskit_winit \
      --message-format=json-render-diagnostics > "$json"
    cargo test --locked --no-run --target "$target" -p accesskit_windows \
      --message-format=json-render-diagnostics >> "$json"

    # Every test harness cargo reports, from its own report rather than a
    # guessed path. One per crate here (no crate has a `tests/` directory), so
    # the crate's name names the file; a second harness from one crate is
    # refused rather than silently overwriting the first.
    mkdir -p "$out"
    runs=()
    while IFS="$(printf '\t')" read -r name from; do
      if [ -e "$out/$name.exe" ]; then
        echo "windows-bundle: two test harnesses are named $name; name them apart" >&2
        exit 1
      fi
      x86_64-w64-mingw32-strip -o "$out/$name.exe" "$from"
      # The DLLs it imports, so that one needing a library a Windows machine
      # does not carry is read here rather than as a bare 0xC0000135 there.
      echo "windows-bundle: $name.exe imports $(x86_64-w64-mingw32-objdump -p "$out/$name.exe" \
        | grep 'DLL Name' | sed 's/.*DLL Name: //' | sort -u | tr '\n' ' ')"
      runs+=("$name.exe")
    done < <(jq -r '
      select(.reason == "compiler-artifact" and .profile.test and .executable != null)
      | [.target.name, .executable] | @tsv' "$json")
    if [ "''${#runs[@]}" -eq 0 ]; then
      echo "windows-bundle: cargo reported no test executable" >&2
      exit 1
    fi
    if [ ! -e "$out/accesskit_windows.exe" ]; then
      echo "windows-bundle: cargo reported no accesskit_windows test executable" >&2
      exit 1
    fi
    cp ${./windows-bundle.ps1} "$out/run.ps1"
    chmod 644 "$out/run.ps1"

    tree=clean
    if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
      tree=modified
    fi
    files="$(
      cd "$out"
      for name in *; do
        jq -n --arg name "$name" \
          --arg sha256 "$(sha256sum "$name" | cut -d' ' -f1)" \
          --argjson bytes "$(stat -c %s "$name")" \
          '{name: $name, bytes: $bytes, sha256: $sha256}'
      done | jq -s .
    )"
    jq -n \
      --arg commit "$(git rev-parse HEAD)" \
      --arg tree "$tree" \
      --arg target "$target" \
      --arg rustc "$(rustc --version)" \
      --arg built "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
      --argjson files "$files" \
      --argjson runs "$(printf '%s\n' "''${runs[@]}" \
        | jq -R '{exe: ., args: [], timeout: 300}' | jq -s .)" \
      '{
        commit: $commit,
        tree: $tree,
        target: $target,
        rustc: $rustc,
        profile: "debug",
        built: $built,
        files: $files,
        runs: $runs
      }' > "$out/manifest.json"

    cat "$out/manifest.json"
    echo "windows-bundle: $out"
  '';
}
