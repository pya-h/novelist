# Novelist

An **AI-assisted collaborative novel-writing SPA** built with Rust + Yew 0.21 (compiled to
wasm32 via [Trunk](https://trunkrs.dev)). Create a book (title, genre, premise, characters,
tone), write it paragraph by paragraph, and after each paragraph the app proposes the next
paragraph(s) — consistent with **both** the last paragraph and the **whole story** (via a
rolling story summary). MVP is client-only: all state persists in the browser's localStorage.

The app works with **no API key** (offline template engine) and can use free AI providers
when you add a key in Settings.

## Features

- Story library with cards (title, genre, word count, last-edited time)
- Setup form: title, genre chips, premise, character list, tone
- Writer: reading pane, paragraph composer, suggestions panel (accept / copy / regenerate)
- Offline suggestion engine (template + keyword-relevance ranked) — always available, badged
  "offline" when no AI provider is configured
- AI layer (OpenAI-compatible): presets for OpenRouter (default), Groq, HuggingFace router,
  and a custom endpoint; typed errors, request timeout, stale-response guard
- Prompt pipeline: story bible + rolling story summary + truncated story text + last
  paragraph → "exactly N diverse continuations as JSON"
- Rolling story summary: lazy first (when story text crosses 16 000 chars), then refreshed
  every 4th accepted paragraph; failed refresh keeps the previous summary
- localStorage persistence (namespaced keys), debounced autosave (~800 ms), drafts saved
  per story

## Quick start

Prerequisites: Rust pinned in `app/rust-toolchain.toml`, `trunk`, and the
`wasm32-unknown-unknown` target. From the project root:

```sh
./run.sh
```

Open `http://127.0.0.1:8080`. `./run.sh` serves the app at `http://127.0.0.1:8080`.

## Usage

1. **Library** → **New story** → fill in title, genre (chips), premise, characters (add
   names), tone → **Start writing**.
2. Write the next paragraph in the composer and click **Add paragraph**.
3. The suggestions panel refreshes (debounced ~600 ms). Use **Use this** to accept a
   suggestion as your next paragraph, or click **Regenerate**.
4. **Settings** configures the AI provider (preset, base URL, API key, model, number of
   suggestions per paragraph) and offers a "Test connection" button.

**Offline mode**: with no API key configured, the app uses the offline engine and shows an
"offline" badge on suggestions. This is the default; the app still works fully.

## Configuration

Settings are stored in localStorage (`novelist:settings`). The table below lists the
provider presets:

| preset         | base url                          | key needed          | notes                                        |
|----------------|-----------------------------------|---------------------|----------------------------------------------|
| openrouter (default) | `https://openrouter.ai/api/v1`  | free account key    | 12 `:free` models; `/v1/models` works keyless |
| groq           | `https://api.groq.com/openai/v1` | free account key    | fast, generous free limits                   |
| huggingface    | `https://router.huggingface.co/v1`| hf token            | **needs PRO/credits** — not free              |
| custom         | user-entered                      | user-entered        | any OpenAI-compatible endpoint               |

The model field can be a model id; "Fetch models" fills the datalist when the provider
supports it.

## Honest limitations

- **HF router is not free.** Verified 2026-12-10: `api-inference.huggingface.co` no longer
  resolves in DNS; `router.huggingface.co` is pay-as-you-go (free accounts get $0 credits).
- **Free tiers are rate-limited.** OpenRouter's $0 plan allows ~50 free-model requests/day;
  Groq's free tier has lower RPM limits. Exceeding them yields a typed 429 error and the
  offline fallback covers that round.
- **A real key is needed for the AI path.** The Phase 2 smoke (success / 401 / rate-limit
  paths) is blocked on the owner's free key, which must be entered into Settings by the
  owner (never pasted into chat).
- **Ctrl+Enter submit** is planned but disabled pending web-sys API compatibility.
- Planned (not implemented): richer writer layout (reading pane + suggestion rail side by
  side on desktop), story export, duplicate/rename, CI workflow.

## Layout

```
src/
  domain.rs          Story/StoryInfo/Settings types, serde roundtrips
  store.rs          localStorage persistence (stories, settings, drafts)
  ai.rs             provider presets, typed AI errors, chat/models calls, timeout
  prompt.rs         prompt building, story-text truncation, JSON extraction
  summary.rs        rolling summary scheduling + request building
  suggestion_engine.rs  offline template engine
  views/
    library.rs      story cards, delete (two-click confirm), new story
    setup.rs        story creation form
    writer.rs       writer shell, suggestions panel, composer, draft handling
    settings.rs     provider/key/model config, test connection
```

## Verification

Run from `app/`.

- `cargo fmt --all -- --check` clean
- `cargo check --all-targets` clean; `cargo check --target wasm32-unknown-unknown` clean
- `cargo clippy --all-targets -- -D warnings` clean (host; wasm target without tests)
- no `.unwrap()` outside tests (grep)
- `cargo test` green (58 tests)
- `trunk build` (dev and release) green
