# The Android SDK the dex check needs, composed from nixpkgs' androidenv so its
# pin lives in flake.lock like every other.
#
# `adapters/android/classes.dex` is a committed build product: the adapter
# embeds it with `include_bytes!` so that no consumer's cargo build needs Java
# or the SDK. `adapters/android/build-dex.sh` is the one way it is made, and it
# names its inputs exactly - platform 30's `android.jar` and build-tools
# 33.0.2's `d8` - so this composes exactly those, and nothing else: no NDK, no
# emulator, no platform-tools. Upstream's check installed the same two with
# `sdkmanager` on a JDK 17; `androidJdk` is nixpkgs' JDK 17 for the same
# reason.
{ pkgs }:
let
  licensed = pkgs.androidenv.override { licenseAccepted = true; };
  composition = licensed.composeAndroidPackages {
    platformVersions = [ "30" ];
    buildToolsVersions = [ "33.0.2" ];
    includeEmulator = false;
    includeSystemImages = false;
    includeNDK = false;
  };
in
{
  androidSdk = composition.androidsdk;
  androidHome = "${composition.androidsdk}/libexec/android-sdk";
  androidJdk = pkgs.jdk17;
}
