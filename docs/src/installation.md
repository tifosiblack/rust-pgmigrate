# Installation

## Avec un binaire

Chaque [version publiée](https://github.com/tifosiblack/rust-pgmigrate/releases)
contient des binaires pour Linux (x86-64), macOS (Apple Silicon) et Windows
(x86-64). Sous Linux :

```bash
curl -sSfL https://github.com/tifosiblack/rust-pgmigrate/releases/latest/download/pgmigrate-x86_64-unknown-linux-musl.tar.gz \
  | sudo tar -xz -C /usr/local/bin ./pgmigrate
```

Le binaire macOS n'est pas signé. S'il a été téléchargé avec un navigateur, il
faut le débloquer avant de le lancer :

```bash
xattr -d com.apple.quarantine pgmigrate
```

## Depuis les sources

Il faut [Rust](https://rustup.rs) 1.95 ou plus récent et, sous Linux, les
en-têtes d'OpenSSL (`libssl-dev` et `pkg-config` sous Debian et Ubuntu).

```bash
cargo install --git https://github.com/tifosiblack/rust-pgmigrate
```

## Autocomplétion

```bash
pgmigrate completion bash > ~/.local/share/bash-completion/completions/pgmigrate
```

`zsh`, `fish`, `powershell` et `elvish` sont aussi acceptés.
