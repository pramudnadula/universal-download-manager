# Universal Download Manager (working name)

An independent, open-source download manager. It is a new codebase, not a fork.

| Folder | Purpose |
| --- | --- |
| `crates/core` | Shared types, download policy, safe file names |
| `crates/engine` | HTTP download engine |
| `docs` | Schema reference and status notes |

The app refuses DRM-protected, encrypted and live streams. It contains no
decryption code.
