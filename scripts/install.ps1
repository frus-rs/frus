# SPDX-License-Identifier: MIT OR Apache-2.0
# Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>
#
# Installs the `frus` tool, its hot-reload engine and the dependencies every application shares,
# on Windows:
#
#     irm https://raw.githubusercontent.com/frus-rs/frus/master/scripts/install.ps1 | iex
#
# In a function, so that stopping early leaves the terminal it is piped into open.
function Install-Frus {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        Write-Host "frus needs Rust: install it from https://rustup.rs, then run this again."
        return
    }
    cargo install frus-cli --locked
    if ($LASTEXITCODE -ne 0) {
        Write-Host "frus is not installed: see cargo's error above."
        return
    }
    # The engine, and the dependencies every application shares: several minutes, once.
    # Where cargo puts programs, which a new installation of Rust may not have on the PATH yet.
    $root = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME ".cargo" }
    & (Join-Path $root "bin\frus.exe") precache
    if ($LASTEXITCODE -ne 0) {
        Write-Host "Not everything is ready yet: the first ``frus run`` does the rest."
    }
    Write-Host "Ready: frus create my_app"
}
Install-Frus
