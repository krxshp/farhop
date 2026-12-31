# Farhop project rules

Farhop is Krish Patel's open-source desktop app for finding and opening remote machines. The full desktop app for macOS and Windows comes first. Linux is a nice-to-have. Extensions such as Raycast, Alfred, PowerToys and Stream Deck come later.

- The reference implementation is [krxshp/raycast-remote-devices](https://github.com/krxshp/raycast-remote-devices). Reuse its launching behavior where it fits.
- Follow [PLAN.md](PLAN.md) once it exists. Do not start building the app until Krish approves the plan.
- The `main` T3 thread plans and orchestrates. Implementation work goes to Grok Build subagents using the `auto` model (`cursor` provider, `default` model). Give each subagent the relevant issue, the plan and these project rules.
- Keep Farhop lightweight, local-first and keyboard-first. Never store passwords in Farhop. Optional API credentials belong in the OS credential store.
- This repository is public, and its issues and pull requests are public. Never publish personal device names, IP addresses, hostnames, SSH configs, imported connection files or credentials. Use made-up data in tests and screenshots.
- Long-lived branches are `main`, `beta`, and `dev`. Keep tests off `main`. Keep the test suite on `dev` and `beta`.
- Run tests headless on `dev`. Run GUI tests on KRISH-NODE or KRISH-PC.
- Krish owns this repository, so agents may open issues and pull requests here and merge their own pull requests once checks pass.
- Track Farhop work on Krish's Open Source board: `t3-board add "<short title>" --issue <issue url>`, then `t3-board move "In progress"` or `t3-board move "Ready for PR"`. On Windows the command is also at `%USERPROFILE%\.local\bin\t3-board.cmd`; otherwise use `~/.local/bin/t3-board`. If the board update is skipped, continue working. Once a pull request exists, `/watch` keeps its card updated.
- Publish releases and marketing posts only after Krish approves them.
