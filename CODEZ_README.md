# Codez — a Codex CLI fork with first-class `--oss --url` support

Codez is a fork of OpenAI's Codex CLI, renamed and modified so it can be
installed **side-by-side** with the real Codex CLI, and so `--oss` works
against *any* OpenAI-compatible server (llama.cpp's `llama-server`, LM
Studio, Ollama, vLLM, etc.) without the upstream port-probing/picker screen
or the automatic `gpt-oss` model download.

## What changed vs. upstream Codex

### 1\. New flags for `--oss`

```
codez --oss                                          # -> localhost:1234/v1, model "Local Model"
codez --oss --model qwen2.5-coder:32b                 # -> pick a model name explicitly
codez --oss --url http://localhost:8080/v1            # -> point at llama.cpp / any other server
codez --oss --url http://localhost:8080/v1 --api-key sk-xxx
```

* `--url <URL>` — base URL of the OpenAI-compatible server. Defaults to
`http://localhost:1234/v1` (LM Studio's default port) when omitted.
* `--api-key <KEY>` — optional bearer token, sent to that server if it
requires auth. Stored for the run via the `CODEZ\_OSS\_API\_KEY` env var and
referenced from the generated provider config; never written to disk.
* Model name is still the existing `-m/--model` flag; if you don't pass one
with `--oss`, Codez uses the literal label `"Local Model"` instead of
picking (and trying to download) a specific upstream model. Your server
decides what actually answers the request.

Both flags only apply when `--oss` is set (`requires = "oss"` in clap), and
both work identically in the interactive TUI and in `codez exec`.

### 2\. Provider selection is bypassed entirely

Upstream Codex's `--oss` probes `localhost:1234` (LM Studio) and two Ollama
ports, and if it can't auto-select one, shows an interactive picker limited
to those three options. Codez never does this: `--oss` always resolves
straight to one fixed provider (id `codez-local`), built from `--url` /
`--api-key` via the same `-c key=value` override mechanism Codex already
uses for other config, injected before config.toml is loaded. There is no
network probing and no picker UI on the `--oss` path.

If you explicitly pass `--local-provider ollama` or `--local-provider lmstudio`, that legacy id is still respected (for anyone who wants the old
built-in provider definitions) — it just never triggers the interactive
picker either.

The relevant code: `codex-rs/utils/oss/src/lib.rs`
(`register\_local\_oss\_provider\_overrides`), called from
`codex-rs/tui/src/startup\_orchestration.rs` and `codex-rs/exec/src/lib.rs`.

### 3\. Automatic model download removed

Upstream Codex, after you pick a provider, tries to pull `gpt-oss:20b`
(Ollama) or expects `openai/gpt-oss-20b` (LM Studio) if it's not already
present. That call (`ensure\_oss\_provider\_ready`) has been deleted from both
entry points. Codez never downloads or pulls anything on your behalf —
whatever model is already loaded/served at `--url` is what gets used.

### 4\. Renamed for coexistence with real Codex

||Upstream Codex|Codez|
|-|-|-|
|Binary name|`codex`|`codez`|
|Config/state env var|`CODEX\_HOME`|`CODEZ\_HOME`|
|Default config dir|`\~/.codex`|`\~/.codez`|
|npm package / wrapper|`codex-cli` (`@openai/codex`)|`codez-cli` (`codez`)|

Because the config directory and its env var are fully separate, Codez and
the real Codex CLI can be installed and run side by side without either one
touching the other's `config.toml`, auth, sessions, or history.

**What was *not* renamed**, to keep the change scoped and the diff
reviewable: internal Rust crate names (still `codex-core`, `codex-tui`,
etc.), most doc comments/log message text, and a couple of deep
tool-execution-sandbox test fixtures that reference `CODEX\_HOME` as a
shell-visible variable inside spawned subprocess environments
(`app-server/tests/suite/v2/command\_exec.rs`,
`app-server/tests/suite/v2/executor\_mcp.rs`) — these are test-only and
don't affect real usage, but weren't touched because changing what env var
name gets exposed *inside* the exec sandbox is a separate, riskier behavior
change than "coexist on disk," and I couldn't verify it without a full
build. None of this affects the functional changes above.

## Building it

This source tree is provided **unbuilt**. The workspace pins
`codex-rs/rust-toolchain.toml` to Rust **1.95**, which isn't available via
`apt` (Ubuntu ships 1.75) and rustup's download domain wasn't reachable from
the sandbox this fork was written in — so I could not produce a compiled
binary or run the full `cargo test` suite here. You mentioned you'll build
it on your machine, so:

```sh
# from the repo root, with a matching Rust toolchain installed (rustup will
# pick up codex-rs/rust-toolchain.toml automatically)
cd codex-rs
cargo build --release -p codex-cli
# binary will be at codex-rs/target/release/codez
Place the codez.exe in desired folder, place there the `install.bat` from the repo folder, and run it as administrator to add codez to PATH. Or do it manually, this is optional.
```

If you use the npm-wrapper distribution path instead, `codez-cli/` mirrors
the original `codex-cli/` packaging scripts (`build\_npm\_package.py`) with
names updated — you'll want to point its vendored-binary step at your
freshly built `codez` binary.

### Some sandbox limitations of agent

* All edited `.rs`/`.toml` files pass a brace-balance sanity check.
* Every call site and struct destructure that touches the new `oss\_url` /
`oss\_api\_key` fields was updated (both places `SharedCliOptions` gets
exhaustively destructured), and now-unused imports
(`resolve\_oss\_provider`, `ensure\_oss\_provider\_ready`,
`get\_default\_model\_for\_oss\_provider`, `tracing::error`) were removed from
the two files where their only call sites were deleted, so the crate
shouldn't trip `-D warnings` on unused imports.
* I extracted the actual new logic (override-string construction, the
`--oss` → provider-id resolution, the `--oss` → default-model-label
resolution, and the home-dir/env-var naming) into a standalone crate with
no dependency on the real workspace, and ran it for real under Rust 1.75:

```
  running 14 tests
  test tests::api\_key\_sets\_env\_var\_and\_env\_key\_override ... ok
  test tests::base\_url\_double\_quotes\_are\_escaped ... ok
  test tests::codez\_uses\_its\_own\_env\_var\_name ... ok
  test tests::codez\_uses\_its\_own\_home\_dir\_name ... ok
  test tests::custom\_url\_is\_used\_verbatim ... ok
  test tests::default\_url\_no\_api\_key\_produces\_exactly\_three\_overrides ... ok
  test tests::explicit\_model\_always\_wins ... ok
  test tests::no\_api\_key\_never\_touches\_env\_key\_override ... ok
  test tests::no\_oss\_no\_model\_means\_no\_override ... ok
  test tests::oss\_default\_is\_never\_the\_old\_gpt\_oss\_models ... ok
  test tests::oss\_false\_never\_resolves\_a\_provider ... ok
  test tests::oss\_true\_defaults\_to\_codez\_local\_with\_no\_explicit\_provider ... ok
  test tests::oss\_true\_respects\_explicit\_local\_provider\_for\_back\_compat ... ok
  test tests::oss\_without\_model\_defaults\_to\_local\_model\_label ... ok

  test result: ok. 14 passed; 0 failed; 0 ignored
  ```

  This proves the *logic* is correct; it is not a substitute for building
and running the actual `codez` binary, which you'll want to do as a final
check (e.g. `codez --oss --url http://localhost:8080/v1 -m your-model`
against a running `llama-server`).

* I also added equivalent `#\[test]`s directly into
`codex-rs/utils/oss/src/lib.rs` (same assertions, in-place) so they run
as part of `cargo test` once you have the real toolchain.
* The npm wrapper `codez-cli/bin/codez.js` was syntax-checked with
`node --check` (passed) and has zero remaining references to `codex`,
`Codex`, or `@openai` after the rename.

## License

Unchanged — this is a fork of Apache-2.0-licensed OpenAI Codex CLI; see
`LICENSE` and `NOTICE`.

