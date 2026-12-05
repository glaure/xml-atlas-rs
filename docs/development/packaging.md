# Packaging and releases

What the packages must do is in [`docs/spec/install.md`](../spec/install.md) (PKG rules).
This chapter says how they are made. Every package command is in `xtask` and writes to
`target/dist/`.

## Linux: `.deb` and `.rpm`

```sh
cargo install cargo-zigbuild    # also needs zig on the PATH, and dpkg-deb
cargo xtask package             # target/dist/*.deb and *.rpm
packaging/linux/install-test.sh # installs them in fresh containers (needs Docker)
```

- Both programs are built once with `cargo zigbuild` against glibc 2.34, so one pair of
  executables runs on RHEL 9, Ubuntu 22.04, Debian 12 and later (D22). The command refuses
  an executable that needs a newer glibc.
- The `.deb` is written with `dpkg-deb`; the `.rpm` with the `rpm` crate, so no RPM tools
  are needed.
- The desktop entry, icon and AppStream metainfo come from `packaging/linux/`.
- `--skip-build` packs the executables already in
  `target/x86_64-unknown-linux-gnu/release`.

## Windows: MSI and zip

On Windows, with Rust (MSVC), the .NET SDK and WiX 5.0.2:

```sh
dotnet tool install --global wix --version 5.0.2
wix extension add --global WixToolset.UI.wixext/5.0.2
cargo xtask package-windows     # target/dist/*.msi and *-windows-x64.zip
```

- WiX is pinned to 5.0.2: WiX 7 needs its maintenance-fee licence accepted first.
- The installer source is `packaging/windows/xml-atlas.wxs`, the icon
  `packaging/windows/xml-atlas.ico`.
- `--skip-build` uses `target/x86_64-pc-windows-msvc/release`; `--bin-dir` packs the
  executables of another folder, such as signed ones (PKG-14); `--zip-only` skips WiX.
- The files are not signed yet (PKG-13, PKG-14).

## macOS: universal disk image

On macOS:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo xtask package-macos       # target/dist/*-macos-universal.dmg
```

It builds both programs for both targets, joins each pair with `lipo`, makes
`XML Atlas.app` with the icon (`packaging/macos/xml-atlas.icns`), signs it ad hoc with
`codesign`, and writes the disk image with `hdiutil`. Developer ID signing and
notarization (PKG-21) are a later, manual step. `--skip-build` uses the executables
already built.

## Making a release

1. In a pull request: raise `version` in `[workspace.package]` in the root `Cargo.toml`
   (and so `Cargo.lock`), add a `<release>` entry to
   `packaging/linux/io.github.glaure.XmlAtlas.metainfo.xml`, and bring the version and
   what is new up to date in `README.md` and the guides (`apps/xml-atlas/assets/help*.md`).
   The 1.5.0 pull request (#225) is an example.
2. After it is merged, tag `main` with the version and push the tag:

   ```sh
   git tag v1.6.0
   git push origin v1.6.0
   ```
3. `.github/workflows/release.yml` runs:
   - `version` refuses a tag that is not `v` plus the version in `Cargo.toml`;
   - `linux`, `windows` and `macos` build the packages with the tools pinned in the
     workflow (`ZIG_VERSION`, `CARGO_ZIGBUILD_VERSION`, `WIX_VERSION`);
   - `release` sums them into `SHA256SUMS` and puts everything into a **draft** release.
4. A maintainer checks the draft (installs a package or two, reads the notes) and
   publishes it. The window's update check (D30) sees a release only once it is published.

On a pull request that touches `xtask/`, `packaging/` or the workflow, the same jobs build
the packages as workflow artifacts and `checksums` checks that all five download and sum;
no release is made. The workflow can also be started by hand.
