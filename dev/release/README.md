# Release: getting terrain2image to people (2026-12-12)

Research and progress from 2026-12-12, to pick up the next morning. The goal: anyone on Linux,
macOS or Windows can install the command-line tool in one command, without our paying for
Apple's Developer Program or a Windows code-signing certificate. First channels: crates.io and
a Homebrew tap. Measured on juno (8 cores, rustc 1.92). We have no Mac: anything macOS is
tried on GitHub's macOS runners.

## Done

- `Cargo.toml`: an `include` list, so the crates.io package is `src/`, `examples/`, `ramps/`,
  `README.md` and `LICENSE` (Cargo.toml and Cargo.lock always go): 39 files, 64 KB compressed.
  Before, it took the whole repository, 130 files including `dev/`, `web/`, `deploy.sh` and
  `scenes/littleearth/`. Only `ramps/land.txt` and `ramps/sea.txt` are needed to build
  (`include_str!` in `src/lib.rs`), and no test reads a file. `homepage` is the playground.
  README images are left out: crates.io points relative links at the GitHub repository.
- `Cargo.lock`: serde, serde_core and serde_derive 1.0.229 → 1.0.230. 1.0.229 was yanked,
  so `cargo publish` and every `cargo install --locked` warned about it. The three must move
  together: `cargo update -p serde -p serde_core -p serde_derive`. `-p serde` alone resolves
  to 1.0.102, the last serde before serde_core. `cargo test --release`: 33 passed.
- `README.md`: "Build" is now "Install" and starts with `cargo install terrain2image`; building
  from a clone follows. Nothing linked to `#build`.
- `homebrew/terrain2image.rb`: the formula for the tap, drafted. It builds from the source
  tarball of the `v0.1.0` tag with `cargo install`, so it needs no prebuilt binaries. `sha256`
  is still `REPLACE_ME`. It has not been through `brew`: juno has neither Homebrew nor Ruby.

Checks:

- The name `terrain2image` is free on crates.io (`/api/v1/crates/terrain2image` gave 404).
- `cargo publish --dry-run`: no warnings once serde moved.
- The packaged `.crate`, unpacked and installed with `cargo install --locked --root … --path .`
  into an empty target directory: that is what both `cargo install terrain2image` and the
  formula run. 42 s wall (2 min 26 s CPU), a 2.3 MB binary, `terrain2image 0.1.0`.

## Next, in order

1. crates.io: sign in with GitHub, verify the email address, create an API token, then
   `cargo login` and `cargo publish`. Permanent: 0.1.0 can be yanked but never replaced.
2. Tag the published commit: `git tag v0.1.0 && git push origin v0.1.0`.
3. Homebrew on Linux, to work with: juno has `podman` but no Homebrew, so either Homebrew's
   container (`podman run -it ghcr.io/homebrew/brew`) or Homebrew installed under
   `/home/linuxbrew`.
4. Make the tap with `brew tap-new popkinj/tap`: it lays out `Formula/` and adds GitHub
   Actions that run `brew test-bot` on macOS and Linux for every pull request, which is how
   the formula gets tried on a Mac. Push it as the public repository `popkinj/homebrew-tap`
   (the `homebrew-` prefix is what lets users say `popkinj/tap`).
5. Add `homebrew/terrain2image.rb` as `Formula/terrain2image.rb`, with `sha256` from
   `curl -sL https://github.com/popkinj/terrain2image/archive/refs/tags/v0.1.0.tar.gz | sha256sum`.
   On Linux first: `brew install --build-from-source popkinj/tap/terrain2image`,
   `brew test terrain2image`, `brew audit --strict popkinj/tap/terrain2image`. Then send it to
   the tap as a pull request, so CI builds and tests it on macOS.
6. README: add `brew install popkinj/tap/terrain2image` to Install once that works.

Later:

- Bottles (Homebrew's prebuilt binaries). As drafted, a user without Rust gets Homebrew's
  `rust` installed first, a large download, then waits about a minute for the build. The
  workflows `brew tap-new` adds (step 4) also publish bottles built on GitHub's Macs, when a
  pull request is labelled `pr-pull`: free, and no Apple certificate.
- A release workflow for prebuilt binaries (below), then Scoop and winget for Windows.

## Research

### Binaries for macOS and Windows

There are no C dependencies and nothing platform-specific in `src/`, so other platforms need a
build matrix, not porting. Plan: a GitHub Actions workflow on a version tag (free for public
repositories), building on real machines, running `cargo test --release` on each, and
attaching archives to a GitHub Release:

| runner               | target                                         | for                     |
|----------------------|------------------------------------------------|-------------------------|
| Ubuntu               | `x86_64-unknown-linux-musl`                    | Linux, Intel/AMD        |
| Ubuntu on ARM        | `aarch64-unknown-linux-musl`                   | Raspberry Pi, ARM servers |
| macOS, Apple Silicon | `aarch64-apple-darwin`, `x86_64-apple-darwin`  | newer and Intel Macs    |
| Windows              | `x86_64-pc-windows-msvc`                       | Windows                 |

- The Linux binary we have now: a plain `cargo build --release` on Arch depends on Arch's new
  glibc and fails on older distributions (`GLIBC_2.xx not found`). The `-musl` targets give one
  static binary for any Linux. musl's allocator is slower when many threads allocate, so time a
  render against the glibc build (`dev/ga/bench.sh`) before switching.
- Cross-compiling from juno also works (`zig` is installed, and `cargo-zigbuild` uses it as the
  linker for macOS and Windows), but CI runs the tests on the real systems, the only macOS
  and Windows we have. Apple Silicon
  refuses binaries without at least an ad-hoc signature, which Apple's linker adds on a Mac.
- `dist` (formerly cargo-dist) generates the workflow, installers and a formula. For one binary,
  a hand-written workflow of about 60 lines is easier to own.

### Distributing without paying for signing

Apple's Developer Program ($99 a year, for signing and notarization) and Windows certificates
quiet the warnings shown for files marked as downloaded: macOS's quarantine flag, Windows'
Mark of the Web. Browsers set the mark; curl, Homebrew, Scoop and cargo don't. So offer ways
to install that don't go through a browser.

- Everywhere: crates.io. `cargo install` builds on the user's machine, so nothing warns. Release
  archives with the usual names would also make `cargo binstall terrain2image` work.
- macOS: the Homebrew tap; a `curl … | sh` installer would also avoid the quarantine flag. For
  anyone who downloads an archive in a browser, the README should say
  `xattr -d com.apple.quarantine terrain2image`, or System Settings → Privacy & Security → Open
  Anyway. Right-click → Open no longer gets past Gatekeeper since macOS 15.
- Windows: a Scoop bucket (a repository of manifests, like a tap) and winget (a manifest sent
  to `microsoft/winget-pkgs`; free, unsigned accepted after Microsoft's malware scan).
  SmartScreen mostly stops a downloaded `.exe` double-clicked in Explorer, not one run from a
  terminal. Smart App Control (Windows 11, on only for clean installs) blocks unsigned code.
  The SignPath Foundation signs open-source projects built in public CI for free. Apple has no
  free equivalent.

### Would Zig have been better?

No. Zig's cross-compiling advantage is linking C, and there is none here; `cargo-zigbuild`
borrows its linker if that ever changes. The language makes no difference to Gatekeeper or
SmartScreen. Rust gave us mature crates for TIFF, PNG, TOML, the command line and threads
(rayon), and the wasm-bindgen build behind the playground. Zig is still before 1.0, with a
standard library that changes between releases.
