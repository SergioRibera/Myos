# Prebuilt Skia for one target, as the `SKIA_BINARIES_URL` value its build
# script reads. `freya-skia-bindings` downloads the archive itself, which
# the Nix sandbox forbids; without it the script builds Skia from source and
# fails offline.
#
# The key is what the build script computes: Skia revision, target, enabled
# features. A mismatch falls back to the source build; `cargo build -vv`
# prints the wanted one ("TRYING TO DOWNLOAD AND INSTALL SKIA BINARIES").
# Bump tag, revision (first 20 characters of `git.sha1` in the crate's
# `.cargo_vcs_info.json`) and hashes with `freya-skia-bindings` in Cargo.lock.
{ pkgs, target }:
let
  tag = "0.105.0-beta.5";
  revision = "6a7e5d76555788b351d5";
  linux = "egl-ganesh-gl-jpegd-jpege-svg-textlayout-vulkan-wayland-webpd-webpe-x11";
  archives = {
    x86_64-unknown-linux-gnu = {
      features = linux;
      hash = "sha256-xjHgsLCRicol7ywiXUHg1A5hjvfoQ75xg8e6+HJgwFw=";
    };
    aarch64-unknown-linux-gnu = {
      features = linux;
      hash = "sha256-WmvkJb5ianDLRTzbmNtbp1ugetBq8cqfp7G/cLne2VM=";
    };
    aarch64-apple-darwin = {
      features = "ganesh-jpegd-jpege-metal-svg-textlayout-webpd-webpe";
      hash = "sha256-2e5GVKr4xSzdcYIuXXYlclkKtYgHDJlzVzEqx+GiVMY=";
    };
    # `-static`: built against the static CRT, like the exe.
    x86_64-pc-windows-msvc = {
      features = "ganesh-gl-jpegd-jpege-svg-textlayout-vulkan-webpd-webpe-static";
      hash = "sha256-Zo4D+b8QoIxvHia0GJiWKBNK6SY6K1m8rtmTDudQWgU=";
    };
  };
  archive = archives.${target} or (throw "nix/skia.nix: no prebuilt Skia pinned for ${target}");
  file = "skia-binaries-${revision}-${target}-${archive.features}.tar.gz";
  directory = pkgs.linkFarm "skia-binaries-${tag}-${target}" {
    ${file} = pkgs.fetchurl {
      url = "https://github.com/marc2332/rust-skia/releases/download/${tag}/${file}";
      inherit (archive) hash;
    };
  };
in
# `{key}` is filled in by the build script, so a stale pin is a missing file.
"file://${directory}/skia-binaries-{key}.tar.gz"
