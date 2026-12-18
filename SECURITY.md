# Security

## Reporting a problem

Please do not report security problems in public issues. Use GitHub's private reporting instead: on the
[Security tab](https://github.com/Home-Route1/Kaleidoskop-Source/security) of this repository, choose
**Report a vulnerability**. Describe the problem, how to reproduce it and which version you used.

Kaleidoskop is a hobby project maintained in spare time. There is no guaranteed response time, but reports are
taken seriously and fixed in the next release where possible.

## What to know

- The apps have not been independently security-audited. They were created with substantial help from an AI
  assistant (see "How this was made" in the [README](README.md)).
- The apps do not use the network. On Android the microphone is used only while the app is open, to react to
  music; nothing is recorded or sent. On Linux, the music reaction reads the sound through `parec`.
- Official Android releases are signed with the maintainer's release key and published only in
  [Kaleidoskop-Releases](https://github.com/Home-Route1/Kaleidoskop-Releases).
