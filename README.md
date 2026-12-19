# diu — command-line SDK for DIU OS genes

**Independent verification of computational and AI-generated scientific claims.**

A *gene* is a scientific model written as a passport, `gene.json`: the equation, its
source DOI, typed ports with physical units, the epistemic ceiling, known limitations
and one verification test. `diu` checks that passport with the same Gate 1 code the
DIU OS server runs (`diu-kernel`), so a local pass and a server pass cannot drift.

**License:** Apache-2.0. **Kernel:** [`diu-kernel`](https://github.com/diu-os/diu-kernel).
**Re-check an export** without Rust: [`recheck`](https://github.com/diu-os/recheck).

## Install

```bash
cargo install diu-cli
diu --version
```

## Use

```bash
diu new my_gene                 # scaffold my_gene/gene.json + README.md
diu test my_gene/gene.json      # kernel Gate 1, locally; exit code 0 = pass
diu import my_gene/gene.json    # candidate: Gate 1 + identity / revision / content_hash
DIU_TOKEN=... diu publish my_gene/gene.json --project <uuid> --engine my_gene/engine.py
diu mcp                         # MCP server on stdio for AI agents (see below)
```

- `diu test` and `diu import` run offline. No token, no network.
- `DIU_TOKEN` is the session token of your account. It lives 8 hours and stops working when you sign out everywhere or change your password; `diu publish` then says `token expired or revoked, sign in again`.
- `content_hash` is RFC 8785 (JCS) → SHA-256 of the passport: key order does not matter.
  **Breaking in 0.6.0 (kernel 0.5.0):** for passports where one field name continues another
  with a space or `!`, or has characters that JSON escapes or that lie outside the Unicode
  basic plane, the hash differs from the one `diu` 0.5.0 and earlier printed.
- A local pass is necessary, not sufficient. On publish the DIU OS server re-runs every
  gate and adds what a local tool cannot know: the DOI retraction list, a server run of
  the engine code and project ownership. A DOI the resolver does not know is a warning
  (`doi_unverified`), not a refusal.
- `diu publish` (0.5.0) needs the engine code as a separate file (`--engine engine.py`;
  `gene.json` is the passport, not the code). It walks the Module Builder path: draft →
  engine code (byte-for-byte) → a server sandbox run of that exact code (inputs from
  `--inputs in.json`, else the ports' `default` values) → publish. Without `--engine` it
  refuses before touching the network. Needs a Laboratory account; the run counts
  against the daily sandbox quota.
- Gate 1 (kernel 0.4.0) checks content, not only presence: no `REPLACE` marker left,
  a declared ORCID has a valid ISO 7064 check digit, port `data_type` is one of
  `scalar | series | matrix | string`.

## Use from an AI agent (MCP)

▶ **2-minute video:** [the same check run by Claude through `diu mcp`](https://youtu.be/NskhtT3z-Bg): install, Gate 1 on a model passport, a bar declared before the fit, and why a run's PASS is not a claim's SUPPORTED.

`diu mcp` is an [MCP](https://modelcontextprotocol.io) server on stdio. It is offline and
read-only: no network, no files, no token, no publish.

```bash
claude mcp add diu -- diu mcp                      # Claude Code
```

Claude Desktop, `claude_desktop_config.json`:

```json
{ "mcpServers": { "diu": { "command": "diu", "args": ["mcp"] } } }
```

| Tool | Gives back |
|---|---|
| `validate_gene` | Gate 1 PASS/FAIL with each issue, and identity / revision / content_hash. Same result as `diu import` |
| `digest` | RFC 8785 (JCS) → SHA-256 of any JSON |
| `evaluate_criterion` | One SVVRE outcome (`PASS` `PARTIAL` `FAIL` `INCONCLUSIVE` `NOT_APPLICABLE`) for a bar against a run's measurements, plus the bar's digest. Declare the bar before the run. For a fit's diagnostics pass `fit: true` (0.4.0): a fit without a measurement is `INCONCLUSIVE` before the bar is read — kernel `evaluate_fit`, the rule a DIU OS export's R1 uses. Since 0.6.0 (kernel 0.5.0) `no_measurement` can also be `no_gradient` (D-143) |
| `status_axis` | Which status vocabulary a word belongs to: declared ceiling, execution outcome or claim state. No conversion between them |

Every answer carries the K-4 line below.

## What a pass means

Gate 1 checks that the passport is **complete**, not that the model is right
(kernel invariant K-4: verification ≠ validation). `import_refused` is an operational
refusal, not a scientific verdict.

## Boundary

This tool and the kernel are open. The DIU OS platform (API, engines, frontend) is
the commercial service at [diu-os.com](https://diu-os.com) and is not in this tree.
