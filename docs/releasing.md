# Releasing Leview

For the maintainer. Everything runs on your computer (decision 0011), and nothing is published until you type the
version.

## Once: the key of the updates

Leview installs an update only if it is signed with your key (decision 0013). The key has two halves:

| Half | What it does | Where it goes |
| --- | --- | --- |
| Public | Checks signatures | In the source code, for everybody to see |
| Private | Signs | Only with you: never in the repository, in a message, or in a cloud folder without a password |

Create it before the first public version. Whoever installs a version without the public key never gets another one
by itself.

1. Install the tool: `cargo install rsign2 --version 0.7.0 --locked`.
2. From a folder outside the repository, run `rsign generate`. Type the password in it, twice. Use a long one that you
   use nowhere else, and keep it in your password manager.
3. It writes the private half in `%USERPROFILE%\.rsign\rsign2.key` and the public one in `rsign2.pub`, in the folder
   where you ran it.
4. Copy the second line of `rsign2.pub`, which begins with `U0`, into `crates/leview-core/src/update.rs`:

   ```rust
   pub const PUBLIC_KEY: Option<&str> = Some("U0…");
   ```

   Only that line: never anything from `rsign2.key`.
5. Run `cargo test -p leview -- update::` and commit the change.

Nobody else creates, opens or types the private half or its password, and no tool of this repository reads them: only
`rsign` does.

### Keep a copy

Copy `rsign2.key` to two places that are not this computer, such as two USB drives in different buildings. The file
is encrypted with the password, so keep the password somewhere else.

Check the copy once, away from the repository, with any small file:

```powershell
rsign sign -s E:\rsign2.key -x test.minisig test.txt
rsign verify -p rsign2.pub -x test.minisig test.txt
```

| If you lose | What happens |
| --- | --- |
| Only this computer | Restore the copy to `%USERPROFILE%\.rsign\rsign2.key` |
| The key and its copies, or the password | Nobody can be updated any more. Create another key, release a version with it, and ask everybody to install it by hand once |
| The secret: somebody else has both | The same, at once. Say on the page of the project which versions not to trust |

## Once for each build of libmpv: upload it

`libmpv-2.dll` is our own build of mpv, without two libraries whose licences do not go with that of Leview (decision
[0017](decisions/0017-own-libmpv-build.md)). `native/manifest.toml` has its address on GitHub and its SHA-256. Until the file
is there, `cargo xtask fetch-native` fails on any other computer, and whoever receives Leview cannot get it. So upload it
before the first version:

1. The file is `target/libmpv/libmpv-0.42.0-leview.1-x86_64.zip`. Check that `Get-FileHash` says the SHA-256 of the manifest.
2. On GitHub, in `CarboneSoftware/leview`, create a release with the new tag `libmpv-0.42.0-leview.1`, and add the file with
   its name unchanged.
3. Mark it as a **pre-release**, and never as the latest one. The updates ask GitHub for the latest release, which is never a
   pre-release. If it were the latest, nobody would be told of a new version of Leview.
4. Check it: delete `native/cache/mpv` and run `cargo xtask fetch-native`.

Do not replace nor delete that file later: the versions of Leview that use it need it.

For a new version of mpv, or another build of the same one, follow the end of decision 0017. Write the new address and SHA-256
in `native/manifest.toml`, run `cargo xtask fetch-native` and `cargo xtask licences`, commit the changes, and upload the file as
another pre-release.

## If a licence is not resolved

`cargo xtask licences` fails if a library has a licence that is not in its list of those that go with GPL-3.0. While it is not
known whether a library can be included, its entry in `native/libraries.toml` has `unresolved = "why"`. Then `cargo xtask release`
refuses to publish and names it, and a rehearsal says so and goes on. There are none now. One of these lifts it:

- A build without that library. Take it out of `native/libraries.toml` and `native/SOURCES.md`, with its texts.
- A written decision of the maintainer, in `docs/decisions/`. In `native/libraries.toml`, change `unresolved = "…"` to
  `decision = "docs/decisions/….md"`. Only taking the mark out is not enough: the check of the licences then fails.

Then run `cargo xtask licences` and commit the change.

## Each version

1. Change `version` in `Cargo.toml`, in `[workspace.package]`. It has to be higher than the last one: Leview never
   installs an older version. Use three numbers, such as `1.2.0`, and nothing after them.
2. Run `cargo check` so that `Cargo.lock` follows. Write the new version in the download button of `README.md` and its date in
   `CHANGELOG.md`. Commit all and push. Until the version is published, the button leads nowhere, so do not wait long.
3. Rehearse it: `cargo xtask release 1.2.0 --dry-run`. It says everything that would stop a real release, and signs and
   publishes nothing.
4. Release it: `cargo xtask release 1.2.0`. It opens windows and moves the pointer for some minutes. Then:
   - `rsign` asks for the password. Type it only there.
   - It checks the signature with the public key that is inside this version.
   - It shows what it is about to publish. Type the version to publish it, or anything else to stop.

It refuses to start if the public key is missing, if a licence is not resolved, if there are changes without a commit, if
the commit is not on GitHub, if the tag already exists, or if the version is not the one in `Cargo.toml`.

Those who have Leview are told of it the next time that it checks, once a day at most.

### What a release has to have

The updates look for these exact names, which the command writes by itself. If you ever publish one by hand:

- The tag is `v1.2.0`, and it is the release that GitHub marks as the latest one.
- It has `Leview-1.2.0-setup.exe` and `Leview-1.2.0-setup.exe.minisig`.
- The trusted comment of the signature is exactly `leview 1.2.0 x64`:

  ```powershell
  rsign sign -t "leview 1.2.0 x64" -x Leview-1.2.0-setup.exe.minisig Leview-1.2.0-setup.exe
  ```

### If a version is bad

Do not replace its files: publish a higher version with the fix. Meanwhile, delete the release on GitHub, or mark the one
before it as the latest, so that nobody else gets it.

## Testing an update without publishing

`cargo xtask update-trial` builds two versions of another program, *Leview update trial*, in `target/update-trial`. They
have the feature `e2e`: only these can be told where the updates are and which key to use. They share nothing with your
Leview: they have their own folder, data and name in Windows, and they do not register anything.

Never sign one of them: the Leview of a user would accept it. That is why their installers have another name, such as
`Leview-update-trial-1.0.1-setup.exe`, and `cargo xtask release` signs only the installer that it has just built.

### With nobody at the computer

```powershell
cargo test -p leview-e2e --test updates -- --ignored --test-threads=1
```

It installs, updates and uninstalls the trial by itself, with good updates and with bad ones. It opens windows for some
minutes, so leave the computer alone meanwhile. If a trial is already installed, it stops and says so.

### By hand

1. `cargo run --release -p leview-e2e --bin update-server` offers 1.0.1 from this computer, with a key that it makes when
   it starts and never writes. It prints three lines to copy.
2. In another PowerShell, paste those lines. The first one gives the trial a data folder that you can delete afterwards.
   Without it, the trial uses `%LOCALAPPDATA%\Leview update trial`.
3. From there, install `target\update-trial\Leview-update-trial-1.0.0-setup.exe` and start
   `& "$env:LOCALAPPDATA\Programs\Leview update trial\leview.exe"`.
4. It finds the update after some seconds. Press *Update* in the title bar.

Other offers, to see how Leview refuses them: `update-server -- changed-byte`, `another-version`, `older-version`,
`another-key`, `cut`, `too-large`, `redirect`, `limit`, `nothing-new` and `slow`.

At the end, uninstall *Leview update trial* in Windows Settings and delete the data folder of the first line.
