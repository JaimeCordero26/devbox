# Entorno de compilación reproducible para Devbox en NixOS / con Nix.
#   nix-shell            # entra al shell con la toolchain
#   cargo build --release
{ pkgs ? import <nixpkgs> { } }:
pkgs.mkShell {
  name = "devbox-dev";
  buildInputs = [
    pkgs.cargo
    pkgs.rustc
    pkgs.gcc
    pkgs.git
    # opcionales que Devbox detecta en runtime:
    pkgs.tmux
    pkgs.starship
  ];
  # git es la única dependencia dura en runtime; el resto degrada con gracia.
}
