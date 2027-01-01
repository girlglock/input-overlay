# building from source

> released binaries are already built via GitHub Actions, you only need this if you want to build from source yourself

## 1. install prerequisites

- [Rust stable toolchain](https://rustup.rs)
- [CMake](https://cmake.org) and a C++20 compiler

<details>
<summary><b>linux additional dependencies</b></summary>

```bash
sudo apt install build-essential cmake pkg-config libudev-dev
```

</details>

## 2. get the source

```bash
git clone --recursive https://github.com/girlglock/input-overlay.git
```

## 3. build (run from the repo root)

<details>
<summary><b>both standalone and plugin</b></summary>

```bash
cargo build --release
```

outputs:
- `target/release/input-overlay-ws` (or `.exe` on bimbows) standalone app
- `target/release/input_overlay_obs_plugin.dll/.so` obs plugin

</details>

<details>
<summary><b>standalone app only</b></summary>

```bash
cargo build --release --package input-overlay-standalone
```

output: `target/release/input-overlay-ws` (or with `.exe` on bimbows)

</details>

<details>
<summary><b>obs plugin only</b></summary>

```bash
cargo build --release --package input-overlay-obs-plugin
```

output: `target/release/input_overlay_obs_plugin.dll/.so`

place the output file in your obs-studio plugins folder: `obs-studio/obs-plugins/64bit/`, and copy `obs-plugin/fonts/` next to it

</details>
