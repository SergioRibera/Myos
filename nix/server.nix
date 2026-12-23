# The sync server (`crates/server`) and its container image.
#
# Built from the same source set and lock file as the app (cargo loads
# every workspace manifest), but only the `myos-server` binary, with its
# default features: never `dev-auth`, so static development tokens cannot
# exist in a release.
{
  pkgs,
  lib,
  app,
}:
let
  manifest = lib.importTOML ../crates/server/Cargo.toml;
  pname = manifest.package.name;
  inherit (manifest.package) version;

  server = pkgs.rustPlatform.buildRustPackage {
    inherit pname version;
    inherit (app) src;
    cargoLock = {
      inherit (app) lockFile;
      allowBuiltinFetchGit = true;
    };
    cargoBuildFlags = [
      "--package"
      pname
      "--bin"
      pname
    ];
    # The server's tests need a PostgreSQL cluster and `dev-auth`; CI runs
    # them with cargo.
    doCheck = false;
    meta = {
      description = manifest.package.description;
      mainProgram = pname;
      license = with lib.licenses; [
        mit
        asl20
      ];
    };
  };

  # Fails the build if a development-token build slipped through.
  checked = pkgs.runCommand "${pname}-${version}-checked" { meta.mainProgram = pname; } ''
    if ${pkgs.binutils}/bin/strings ${server}/bin/${pname} | grep -q MYOS_DEV_TOKENS; then
      echo "myos-server was built with dev-auth" >&2
      exit 1
    fi
    ln -s ${server} $out
  '';

  # `nix build .#myos-server-image` writes a script that streams the image
  # tarball: `$(nix build --print-out-paths .#myos-server-image) | docker load`
  # (or `| skopeo copy docker-archive:/dev/stdin docker://…`).
  image = pkgs.dockerTools.streamLayeredImage {
    name = "myos-server";
    tag = version;
    # CA bundle for anything that reads the system roots (the server itself
    # carries the Mozilla roots for PostgreSQL, SMTP and push).
    contents = [ pkgs.cacert ];
    # Never root: `nobody`, as the Kubernetes securityContext expects.
    config = {
      # The checked build: the image cannot exist without the dev-auth
      # check passing.
      Entrypoint = [ "${checked}/bin/${pname}" ];
      User = "65534:65534";
      WorkingDir = "/";
      ExposedPorts = {
        "8080/tcp" = { };
      };
      Env = [
        # Inside a container the server listens on every interface; the
        # pod network and the ingress decide who reaches it.
        "MYOS_LISTEN=0.0.0.0:8080"
        "MYOS_LOG_FORMAT=json"
        "RUST_LOG=info"
        "SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt"
      ];
      Labels = {
        "org.opencontainers.image.title" = pname;
        "org.opencontainers.image.description" = manifest.package.description;
        "org.opencontainers.image.source" = "https://github.com/SergioRibera/myos";
        "org.opencontainers.image.version" = version;
        "org.opencontainers.image.licenses" = "MIT OR Apache-2.0";
      };
    };
  };
in
{
  inherit
    pname
    version
    server
    checked
    image
    ;
}
