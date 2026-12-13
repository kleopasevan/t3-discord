<p>
  <img src="art/writing.webp" width="160" alt="">
  <img src="art/swarm.webp" width="160" alt="">
  <img src="art/shipped.webp" width="160" alt="">
</p>

# T3 Code on Discord

Shows what your [T3 Code](https://t3.codes) agents are doing as a Discord game
activity, with artwork that changes with the work. One small Windows program,
written in Rust. No extra account, no server.

## Install

Open PowerShell and paste:

```powershell
irm https://raw.githubusercontent.com/kleopasevan/t3-discord/main/install.ps1 | iex
```

Or download
[t3-discord.exe](https://github.com/kleopasevan/t3-discord/releases/latest/download/t3-discord.exe)
and double-click it. The file is not signed with a Windows certificate, so
Windows may warn about it: choose **More info**, then **Run anyway**.

That is all. Open T3 Code and the Discord desktop app, and the card is on your
profile. It starts with Windows and updates itself.

**No card?** Run `t3-discord.exe` again: it repairs the installation and says
what it found. In Discord, *Settings > Activity Privacy* has to allow sharing
your activity. Discord also hides your own buttons from you, others do see them.

**Uninstall** it in Windows *Settings > Apps*, like any other app.

## What people see

| Scene | When |
| - | - |
| `thinking` | The agent is reasoning |
| `writing` | It is editing files. The card names the language |
| `running` | Tests, builds, other commands |
| `searching` | Reading the code or the web |
| `swarm` | Subagents are running |
| `waiting` | It has a question for you |
| `shipped` | A push, or a run that just finished |
| `idle` | T3 Code is open, nothing is running |

The second line plays a mood (`Vibing.` `Vibing..` `Vibing...`), one frame every
five seconds because Discord limits updates. Then it shows a fact: the current
to-do step, agents running, context window, and today's tokens, runs, changed
lines and streak. The badge shows the provider, with model and effort on hover.

## Privacy

The card never contains thread titles, prompts, file names, commands or costs.
Project names are hidden too, unless you list them. Apart from talking to
Discord on your computer, the program only contacts GitHub, for updates.

## Settings

Press Win+R, enter `notepad %APPDATA%\t3-discord\config.toml`, change what you
like and save. It applies right away.

```toml
idle_minutes = 30            # clear the card after this long, 0 keeps it
animate = true               # false shows only the facts
auto_update = true           # false: run "t3-discord.exe update" yourself

[button]                     # optional second button
label = "My GitHub"
url = "https://github.com/me"

[projects."my-app"]          # its title in T3 Code
name = "My App"              # optional, shown instead of the title
url = "https://github.com/me/my-app"   # optional, takes over your button
```

`application_id` and `artwork_url` use your own Discord application and pictures.
`t3-discord.log` in the same folder says what went wrong, if anything did.

## Limits

- It reads T3 Code's data on the same computer, also when T3 Code is set to run
  in WSL. Threads that run on a linked environment, such as a VPS, are stored
  there and do not show up.
- T3 Code's database is not a public interface. If an update changes it, the
  card disappears and running `t3-discord.exe` again says why.

## Develop

```
cargo run -- doctor                       # settings, T3 Code and Discord
cargo run -- run                          # show the card, Ctrl+C to stop
cargo test --workspace
cargo run -rp t3-discord-art -- art       # re-render the artwork
```

`crates/presence` is the program. `crates/art` is the path tracer that draws the
loops. Discord only animates pictures it loads from a URL, so each version uses
the `art/` folder of its own release tag, through jsDelivr.

A server in WSL keeps its data where Windows cannot read it live. So the release
contains this program's Linux build too, which `wsl.rs` runs in that distro while
T3 Code is open. To include it in a build of your own, set
`T3_DISCORD_WSL_READER` to the path of an `x86_64-unknown-linux-musl` build.

### Release

1. Raise `version` in `Cargo.toml` and run `cargo check`, which updates
   `Cargo.lock`.
2. Push to `main`.

The release workflow tests, builds, signs and publishes it. Installed copies
look for a new version every six hours, check its signature and restart into it.

The signing key is the repository secret `SIGNING_KEY`. Its public half is in
`crates/presence/src/update.rs`. Keep a backup: without the key, installed
copies cannot accept another update.
