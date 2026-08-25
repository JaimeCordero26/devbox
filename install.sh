#!/usr/bin/env sh
# Instalador de Devbox: compila el binario y lo copia a un directorio en PATH.
# Sin Nix flake a propósito (§2): git clone + toolchain de Rust + copiar binario.
set -eu

PREFIX="${PREFIX:-$HOME/.local}"
BINDIR="$PREFIX/bin"

echo "==> Compilando devbox (release)…"
if command -v cargo >/dev/null 2>&1; then
    cargo build --release
elif command -v nix-shell >/dev/null 2>&1; then
    echo "    cargo no está en PATH; usando nix-shell."
    nix-shell -p cargo rustc gcc --run 'cargo build --release'
else
    echo "error: se necesita cargo (o nix-shell). Instalá Rust: https://rustup.rs" >&2
    exit 1
fi

echo "==> Instalando en $BINDIR"
mkdir -p "$BINDIR"
install -m 0755 target/release/devbox "$BINDIR/devbox"

echo "==> Listo. Verificá que $BINDIR esté en tu PATH:"
echo "    devbox --version"
echo
echo "Primeros pasos (modo OS / v2):"
echo "    devbox init --local"
echo "    devbox doctor"
echo "    devbox clone <url>"
