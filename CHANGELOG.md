# Changelog

All notable changes to Delta X Software Pro. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
[Semantic Versioning](https://semver.org). The release workflow copies the section of a
version into its GitHub release; see [docs/release.md](docs/release.md).

## [Unreleased]

First version of the rewrite of Delta X Software (C++/Qt) on Tauri 2, Rust and React. It is
tested against the built-in device simulators. On real hardware only connecting has been
tried (a Delta X 2 over USB); **homing, jogging and programs have not been run on a real
robot yet**.

### Added

- Start screen: devices plugged into the computer, connect in two clicks, a simulator to
  practise on, robots over the network, recent projects.
- Control panel built from each device's profile: home, jog (step or hold), go to a
  position, tool, I/O. Delta X 2, Delta X 3, X Conveyor, X Encoder and X Slider.
- GScript / G-code editor with checking as you type, autocomplete, a Problems list, Run and
  Stop, live output and a variables table; several programs at once, one per robot.
- Safety rules in the core: one command in flight per device, quarantine and a cell fault
  after a lost reply, a STOP that only Home clears, no manual control while a program runs,
  and lines that rewrite stored settings or network setup kept for the operator.
- Projects are folders of plain text files that save as you work; settings from Delta X
  Software 2 can be imported.
- Optional MCP server for AI assistants, read-only until *Allow AI control* is on.
- Device simulators (`dxsim`) speaking the real protocol, for trying the app and for tests.
- In-app updates from GitHub releases, never installed while a device is connected or a
  program runs.
- English and Vietnamese.
- Delta X S V5 robots, sizes D400, D600 and D800: profiles and simulators. Not yet tried
  on a real robot; the values the maker's pages leave open (model string, working-volume
  heights, vacuum on output 0, several replies) are assumed and listed in
  `profiles/README.md`.
