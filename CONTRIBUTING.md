# Working on Pickup

For anything bigger than a fix, open an issue first, so we can agree on it before you spend time.
A security problem goes through [SECURITY.md](SECURITY.md), never an issue.

## Set up

You need Windows 11, and:

1. [Node.js](https://nodejs.org) 22 or later.
2. [Rust](https://rustup.rs) with `clippy` and `rustfmt`.
3. Visual Studio Build Tools with **Desktop development with C++** and a **Windows SDK**.

```bash
npm install
npm run dev          # the window in a browser with sample data, no phone needed
npm run tauri dev    # the real app
npm run check        # types, tests and lints, everything a change has to pass
```

`npm run tauri dev` runs beside an installed Pickup only if you give it an identifier of its own. How to do that is
under **Developing** in [docs/DEVELOPERS.md](docs/DEVELOPERS.md#developing).

The call helper in `call-line/` is a Rust project of its own. `cargo test --manifest-path call-line/Cargo.toml`
tests it. [docs/RELEASING.md](docs/RELEASING.md) explains how the installer is made.

## Where things are

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how the parts fit together, and the sample data for each screen.
- [docs/DEVELOPERS.md](docs/DEVELOPERS.md): the MCP server and the `pickup` command.
- [docs/SECURITY-MODEL.md](docs/SECURITY-MODEL.md) and [docs/PRIVACY.md](docs/PRIVACY.md): what must stay true.
- [docs/CRM.md](docs/CRM.md): what a CRM has to answer.
- [DESIGN.md](DESIGN.md): how it looks and why. Colours come from `src/style.css`, never from a component.

## What a change needs

- **A test for the decision in it.** Bluetooth can't be tested without a phone, so the deciding part goes in a plain
  function with a test beside it, and the part that talks to Windows stays thin.
- **Both sides of a type.** `src/types/protocol.ts` repeats the Rust types by hand. Change both together.
- **A new migration** in `store.rs` for a change to the database. Never edit an old one.
- **A time limit** on every Windows call that can hang.
- **Honest words.** Pickup never says something it doesn't know. No "Sent" before the phone said so.
- **No new way around a click.** Sending, calling, recording, approving a sign-in and pressing something on the
  phone each have a rule in the security model. An AI tool never gets to skip one.
- **What you really tried.** If you didn't run it with an iPhone, say so in the pull request.

## No personal data

Use made-up people, **555-01xx** phone numbers and **example.com** addresses in code, tests, pictures and logs.
Don't commit your phone's name, real texts, or a path with your Windows user name in it. Nothing Pickup logs may
have a text, a name, a number or a code in it.

## License

Pickup has the [MIT license](LICENSE). What you contribute has it too.
