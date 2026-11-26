{ pkgs ? import <nixpkgs> {} }:
pkgs.mkShell {
  packages = with pkgs; [
    cargo rustc rustfmt clippy
    gnumake gcc pkg-config bison flex perl
    curl cacert gnutar bzip2 diffutils
    readline zlib openssl icu
    python3
  ];
}
