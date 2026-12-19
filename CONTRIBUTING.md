# Contributing to Starling

Thanks for helping. Starling is the Android port of [Horizon](https://github.com/ludovic111/horizon), Minecraft: Java Edition 26.3 rewritten in Rust. This page is the short version of how we work.

## Where a change goes

- **The game itself** (gameplay, world generation, rendering shared with the desktop, menus) belongs upstream, in Horizon, where it is checked against vanilla. Follow [Horizon's contributing guide](https://github.com/ludovic111/horizon/blob/main/CONTRIBUTING.md): vanilla is the specification, and gameplay changes come with a parity harness.
- **The Android app** belongs here: the packaging (`packaging/android/`), the app's entry (`crates/horizon-client/src/android_lib.rs`), touch controls (`touch.rs`, `game/touch.rs`), the Starling folder and imports (`import.rs`, `game/imports.rs`, `game/files_offer.rs`) and anything that only matters on a phone.

**Mod-related pull requests go to [arismoko/horizon](https://github.com/arismoko/horizon)**, the fork that carries the
mod API and reviews and merges that work. That covers the mod API, native hooks and events for mods, native mods,
content mods (`.hmod`), mixins, wasm mods, `cargo horizon-mod`, `horizon-mods`, mod builds and the registry, and
their docs ([mods](docs/mods.md), [native mods](docs/native-mods.md)). Open the pull request there from your usual
branch. Mod-related pull requests opened here are closed with a pointer to it. Engine extension points that Horizon's
own crates register (the [layer split](docs/layers.md)), resource and shader pack formats, and gameplay fixes stay
here.

## Build it

You need Rust (stable) with the `aarch64-linux-android` target, [cargo-ndk](https://github.com/bbqsrc/cargo-ndk), the Android SDK (build-tools 35.0.0, platform 36, NDK r28c), a JDK 25 and Python 3.10+.

```sh
python packaging/android/build_apk.py            # build the library, then the APK
python packaging/android/build_apk.py --install  # and install it over adb
```

The APK carries no game files. On its first start the app signs in, downloads them from Mojang for an account that owns the game and prepares them on the phone; to skip that while testing, prepare the resources from your own copy of Minecraft 26.3 as described in [Build from source](README.md#build-from-source), zip them as a `.starling` file and open it with the app. The setup's hand-drawn skin comes from `python packaging/lowbudget/make.py` (Pillow): run it after changing `hand.py`, `make.py` or `strings.json`, and commit `pack/` with them.

## Test on a phone

Say what you checked on a real device, and on which one. A `horizon-args.txt` in the app's own files adds command-line arguments and environment variables at launch (one per line, `NAME=value` for the environment); with `--control-socket` and `HORIZON_CONTROL_PORT`, `horizon-ctl` drives the game over `adb forward`. Empty the file afterwards so the app starts normally.

## Only original code, or code whose license allows it

Starling, including this VR fork (VRustCraft), is published under the [PolyForm Shield License 1.0.0
with the Starling Additional Terms 1.0](LICENSE). Code that was already in the repository at commit
`97dd36553a67cbd7af3038603464f7725b9efaa0`, Horizon's included, stays under the MIT license it had
there ([LICENSES/MIT-Horizon.txt](LICENSES/MIT-Horizon.txt)); third-party parts stay under their own
licences ([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)). Horizon's code is written from Minecraft
26.3 itself and from public documentation. Another project's source may also be read and used,
**only when that project's license allows it** and the terms below are met:

- **Permissive licences:** MIT, MIT-0, BSD-2-Clause, BSD-3-Clause, 0BSD, ISC, zlib, Apache-2.0,
  Unlicense, and the CC0-1.0 public-domain dedication. That code may be read, copied or adapted.
  Copied or adapted code keeps its copyright line and licence notice at the top of the file, gets an
  entry in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) (Apache-2.0 code also keeps its NOTICE
  text and says what was changed), and, when taken after commit `97dd36553a67cbd7af3038603464f7725b9efaa0`,
  is registered in [LICENSES/IMPORTS](LICENSES/IMPORTS) with path, source repository, commit and
  licence, as the Starling Additional Terms section 1b requires.
- **Java's own library is GPL too.** OpenJDK's source (`java.lang.Math`, `StrictMath`, `FdLibm`,
  `HashMap`, the sorts, `Double.toString`, HotSpot's intrinsics...) is GPL-2.0 (with the Classpath
  Exception), so it is off limits like the rest. Reproduce Java's behaviour from its API
  documentation (the Javadoc) and from what a JVM returns, or from a permissive original such as
  Sun's fdlibm C sources (see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)); see #6741.
- **LGPL and other copyleft code needs isolation and compliance.** This fork's licence (PolyForm
  Shield 1.0.0 + Starling Additional Terms 1.0) is not a GPL-compatible licence, so LGPL code is an
  exception, not a normal import. LGPL-3.0-or-later code may only be taken in as a separate,
  clearly identified crate or module under **LGPL-3.0-or-later** — as `crates/vr-vivecraft-options`
  already is: an isolated Rust derivative/port of Vivecraft 1.17's VR settings (not a clean-room
  rewrite), with SPDX headers, copyright and attribution (Pete Tabram, Mark Browning, StellaArtois
  and contributors), the complete LGPLv3 and GPLv3 texts in the crate (`LICENSE`/`COPYING`), its
  source available and relinking allowed, a notice in
  [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and an entry in
  [LICENSES/IMPORTS](LICENSES/IMPORTS). Adding another LGPL component needs the same isolation and
  compliance and legal review first. GPL, AGPL, other LGPL components (such as Iris), MPL, EPL,
  PolyForm-licensed code (such as Sodium), custom or "source available" licences (such as
  LightThinWrapper), the Creative Commons licences (CC BY, CC BY-SA, CC BY-NC and the others; CC0 is
  a public-domain dedication, not one of them), all rights reserved (OptiFine), and any project with
  no licence or an unclear one are off limits, even to read: don't read, copy, translate or
  paraphrase their source, and don't send code an AI tool wrote from it. Being able to download a
  mod or a pack does not give you the right to read its files.
- **QuestCraft and its components are not reused.** `QuestCraftPlusPlus/QuestCraft` has no `LICENSE`
  file; Pojlib is LGPL-3.0 mixed with LightThinWrapper (PolyForm Shield), OpenJDK and LWJGLX
  without a clear licence; and `QCXR-XR-Wrapper`'s `LICENSE` (LGPL-3.0) contradicts its README
  (GPLv3). The Unity wrapper is not compatible either. No code, assets, jars or APKs from
  QuestCraft, Pojlib, QCXR-XR-Wrapper or Unity are reused until the licence is resolved; only
  documented behaviour and public documentation are followed (see
  [docs/vr/PORTING-PLAN.md](docs/vr/PORTING-PLAN.md) and
  [docs/vr/QUESTCRAFT-REFERENCE.md](docs/vr/QUESTCRAFT-REFERENCE.md)).
- **Check the license yourself.** Read the LICENSE file at the commit you use and the header of each
  file you take: some repositories mix licenses, and a file under another license is off limits. A
  license that changed: the one at your commit counts. In doubt, don't: ask in an issue first.
- **Say it in the pull request:** the project, a link to the commit, its license, and what you read
  or copied.

User documentation and file formats are fine to read, and packs and mods are fine to run and observe,
whatever their license.

## Before a pull request

```sh
git config core.hooksPath .githooks
python3 tools/pr_ready.py
```

It runs rustfmt, clippy with warnings denied, the tests of the crates you touched, the Python tests and the public-tree check. Keep pull requests small, and write commit messages in English.

For the game workspace, Clippy checks all targets of the touched crates and their transitive workspace dependents, including examples. The dependency scope includes optional, platform, build and development dependencies. Tests run library, binary, integration and doc tests without building unrelated example executables. Shared Cargo configuration and toolchain changes select the whole workspace; CI also keeps its workspace-wide checks.

Never commit game files, decompiled source or prepared resources (`.local/`): `tools/check_public_tree.py` rejects them (`git config core.hooksPath .githooks` runs it before every commit). The pre-push hook checks the full history reachable from the branches and tags being pushed; `python3 tools/check_public_tree.py --history` audits the history of all local refs.
