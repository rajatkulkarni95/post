<div align="center">

# post

**A keyboard-first, multi-account desktop email client!**

![post in dark mode: keyboard triage, Needs you, per-account themes, search, reply pocket, and light mode](docs/demo.gif)

</div>

> [!IMPORTANT]
> **This is a fork.** The original project is [Tetraslam/post](https://github.com/Tetraslam/post) by **Shresht Bhowmick** — all credit for the app goes to the original author. This fork is maintained by [Rajat Kulkarni](https://github.com/rajatkulkarni95) and currently exists to make `post` work properly on macOS. See [FORK.md](FORK.md) for exactly what differs from upstream. Licensed MIT, same as the original — see [LICENSE](LICENSE).

Native GPU UI built in Rust on [Rune](https://github.com/anomalyco/rune), HTML emails rendered in pure Rust with [Blitz](https://github.com/DioxusLabs/blitz), and everything synced locally into SQLite FTS5 by `postd` — no Electron, no WebView! Linux only for now (macOS works in this fork, see [FORK.md](FORK.md)).

## Try it

Grab a build from [Releases](https://github.com/Tetraslam/post/releases) or compile from source:

```sh
./build.sh
postd serve --demo &
post
```

Connect your own accounts directly over OAuth2 (no proxy, no IT tickets — or add them in **Settings → Accounts**, `,`):

```sh
postd auth-m365-graph --label Work
postd auth-m365-imap  --label University
postd auth-gmail      --label Personal
```

Full setup (Google OAuth client, systemd service, optional `Needs you` scoring): [`docs/setup.md`](docs/setup.md).

## Keys

Press `?` anywhere for the full sheet, or `,` to remap!

| key | |
| --- | --- |
| `j` / `k` | move cursor (live peek) or step messages |
| `Enter` / `h` | open thread / back to list |
| `e` / `u` | archive / undo |
| `s` / `m` / `*` | snooze / read / star |
| `r` / `a` / `w` / `c` | reply / reply all / forward / compose |
| `⌘+Enter` (Ctrl on Linux/Windows) | send (5s undo; `+Shift` to schedule) |
| `/` / `⌘+K` (Ctrl+K off macOS) | live search / command bar |
| `g` then `i n w s d t a r p x` | jump mailbox (`g n` for Needs you) |
| `0` / `1`–`8` | all inboxes / one account |
| `p` / `q` / `y` / `t` | HTML or plain / files / copy OTP / theme |

## CLI

`postd query` and `postd show` read the local SQLite store directly without touching a mail server or marking anything read — great for scripts and coding agents!

```sh
postd query                        # inbox
postd query from:atlantic has:file # search all mail
postd query --in needs --json      # Needs you as JSON
postd show <thread-id>             # plain-text thread with links
```

---

MIT — see [`LICENSE`](LICENSE).
