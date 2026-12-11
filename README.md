# Novelist

An **AI-assisted collaborative novel-writing SPA** built with Rust + Yew 0.21 and compiled to
WebAssembly with [Trunk](https://trunkrs.dev). Create a story (title, author, genre, premise,
characters, tone), write it paragraph by paragraph, and receive several diverse
continuations after each paragraph. Suggestions consider the last paragraph, the story
bible, recent/full story text, and a rolling whole-story summary.

Novelist is client-only. Stories, drafts, settings, and theme preference live in this
browser's localStorage; no backend or account is required. The app works with **no API key**
using its offline template engine, or with an OpenAI-compatible provider when you add your
own key in Settings.

## Features

- **Story library:** responsive story grid; title, genre, premise, word count, last-edited
  time, two-click deletion, empty state, and one-click creation. Stories are sorted by
  recent edit.
- **Guided setup:** title, author name, eight genre chips, premise, character names
  (including Enter-to-add), and tone.
- **Writer:** serif reading column, paragraph composer, per-story in-progress draft,
  word counts, story context, a rolling-summary failure notice, and accept / copy /
  regenerate suggestions. **Ctrl+Enter** (or **Cmd+Enter**) adds a paragraph. Any
  existing paragraph can be loaded for in-place editing; submitting replaces it and
  restores whatever was already in progress, and an edit in progress survives a
  reload. An ambient background, live waiting phrases with an
  elapsed clock, and an in-page **Options** panel keep the writing session comfortable.
  Paragraphs (and the composer) auto-detect **LTR / RTL** from their first strong
  character, so Persian, Arabic, Hebrew and Urdu books render correctly.
- **Drafts:** **Draft** saves current composer text for later and clears it; **Drafts**
  lists saved snippets. Choosing one inserts it, asking before replacing existing
  input. In-progress text is saved automatically, but is separate from explicitly saved
  drafts. Saved drafts are persisted per story.
- **Responsive suggestion rail:** side-by-side reading + suggestions on desktop, stacked
  on mobile; skeletons, staggered entrance, clear offline/AI badge, inline errors and retry.
- **Suggestion engine:** offline keyword-relevance templates are always available. AI mode
  requests exactly N diverse continuations as JSON; malformed AI output has an offline
  fallback, while provider/parse failures are reported rather than hidden.
- **Live AI feedback:** OpenAI-compatible **streaming** fills each suggestion card as it is
  written (with a caret), and model **reasoning/thinking** deltas are shown in a collapsible
  terminal-style panel below the story paragraphs. Providers that ignore streaming are
  handled transparently. When nothing streams, rotating waiting phrases, an elapsed timer,
  and an indeterminate progress bar make slow requests visibly alive.
- **Whole-story continuity:** story bible + truncated opening/recent text + last paragraph;
  lazy rolling summary after `CONTEXT_CHAR_LIMIT`, refreshed every fourth accepted
  paragraph. Failed refreshes keep the previous summary and pace retries; they do not erase
  already learned context.
- **Persistence:** namespaced localStorage keys, stories written on every change
  (never per keystroke), **Saved / Save failed** indicator, draft recovery, and
  orphaned-draft cleanup. A saved library that no longer decodes whole is preserved
  under a backup key while the readable stories still load, and a second open tab
  adopts saves made in the first instead of overwriting them.
- **Theme & reading preferences:** **Auto / Light / Dark**, plus text size, serif/sans
  typeface, line spacing, and page width. All are applied instantly and remembered
  locally; the reading preferences are also editable from the writer's Options panel
  (theme itself lives in Settings and the library's theme toggle). Warm parchment +
  ink light theme and warm dark theme share semantic tokens.
- **Motion & accessibility:** view transitions, card/suggestion entrance, hover/press
  feedback, shimmer, autosave pulse; keyboard access; visible focus; responsive layout;
  `prefers-reduced-motion` disables animation and transitions. No remote fonts or assets.
- **Settings:** provider preset (OpenRouter default, Groq, HuggingFace router, custom),
  base URL, API key, a proper model picker backed by the provider list (filterable, with a
  manual id fallback and a **local cache** so lists are not refetched every visit), a model
  status indicator (available / key rejected / rate limited / unreachable / not checked),
  suggestions per paragraph (1–8), suggestion length range, suggestion voice/style,
  connection test, invalidation of stale results, and typed provider errors, timeout,
  rate limits, and request-id protection. Numeric counts are clamped.
- **Export:** every library card can download the story as **Markdown** or open a
  print-ready page for **PDF** (the browser's print dialog → *Save as PDF*, which keeps
  RTL text and fonts correct). Book printing declares the story's language, starts
  with a separate title page — title plus `By {author}` — then lists genre, tone and
  characters and uses conventional paragraph indentation, orphan/widow control,
  justification/hyphenation, and page-aware spacing on the story page.

The current theme and story text are kept in localStorage. **An API key, when supplied,
also stays in localStorage** and is sent only to the provider base URL you configure; it is
never needed for offline mode. Nothing else leaves the machine.

## Quick start

Prerequisites: Rust pinned in `app/rust-toolchain.toml`, `trunk`, and the
`wasm32-unknown-unknown` target. From the project root:

```sh
./run.sh
```

Open `http://127.0.0.1:8080`. `./run.sh` serves the app at `http://127.0.0.1:8080`.
Production output is built with `cd app && trunk build --release`.

## Usage

1. **Library → New story**; fill in title, author, genre, premise, characters, and tone,
   then **Start writing**.
2. Write the next paragraph and choose **Add paragraph**, **Ctrl+Enter**, or **Cmd+Enter**.
   Choose **Draft** to save text without adding it, or **Drafts** to insert a saved snippet.
   Hover or focus a paragraph and choose **Edit** to revise it in place.
3. Review suggestions: **Use this** accepts a continuation, **Copy** copies it, and
   **Regenerate** asks for another set. You can always write your own paragraph instead;
   edits to existing paragraphs are explicitly yours, not AI rewrite suggestions.
4. **Settings** chooses a provider, key, model, number/size/voice of suggestions, theme,
   and reading preferences. With no key, offline suggestions remain available.
5. **Export .md** downloads a Markdown copy of a story; **Print / PDF** opens a printable
   page (choose *Save as PDF* in the dialog).

## Provider presets

Settings are stored in localStorage (`novelist:settings`). The provider key holds an
API key only when you choose to enter one.

| preset | base URL | key needed | notes |
|--------|----------|------------|-------|
| openrouter (default) | `https://openrouter.ai/api/v1` | free account key | `openrouter/free`; 12 `:free` models listed; keyless `/v1/models` |
| groq | `https://api.groq.com/openai/v1` | free account key | fast; free-tier rate limits |
| huggingface | `https://router.huggingface.co/v1` | HF token | **needs PRO/credits**; not a free tier |
| custom | user-entered | user-entered | any OpenAI-compatible endpoint |

The model picker accepts either a listed model or any manually typed id; **Refresh list**
fetches the provider's catalogue and caches it locally. A test connection sends a tiny
`ping`, not story content, and its result feeds the status indicator.

## Honest limitations

- **A real key is needed for AI-generated suggestions.** Offline mode is complete but
  template-based, not full novelistic AI. The optional provider smoke test (real success,
  401, rate-limit, and provider responses) requires your own key entered by you in Settings;
  no key is shared with the assistant.
- **Free tiers are rate-limited.** OpenRouter's $0 plan allows ~50 free-model requests/day;
  Groq's free tier has separate RPM/RPD limits. A 429 uses offline suggestions for that
  round and surfaces a provider error; no request-storm retries are performed.
- **HF router is not free.** Verified 2026-12-10: `api-inference.huggingface.co` no longer
  resolves in DNS; `router.huggingface.co` is pay-as-you-go (free accounts get $0 credits).
- Browser localStorage is device-local, not encrypted backup or multi-device sync. A saved
  provider key should not be used on a shared browser.
- AI output cannot guarantee perfect continuity; the rolling summary improves long-story
  context but provider quality, rate limits, and model mistakes still matter.
- Print-to-PDF depends on the browser's print dialog; a blocked pop-up is reported and can
  be allowed. Markdown export always works.
- **Open one tab per library.** A second tab adopts the first tab's saves, so the
  last change wins; writing the same story in two tabs at once can still lose the
  earlier tab's in-flight edit.
- Superseded AI streams are ignored when they finish, not aborted mid-flight, so a
  quick Regenerate can spend a little extra provider quota on the abandoned reply.
- The model picker's options are Tab-reachable buttons (Escape closes it); arrow-key
  navigation inside the list is not implemented yet. The writer Options number fields
  clamp while typing — for precise multi-digit entry, use Settings.
- Not implemented: rich text, paragraph reordering, duplicate/rename,
  accounts, cloud sync, backend key custody, or CI on a remote.

## Layout

```text
app/src/
  domain.rs             story/settings types, ids, word counts, suggestion bounds
  store.rs              localStorage stories/settings/drafts/theme + serialization
  ai.rs                 provider presets, chat/models/streaming, typed errors, timeout
  prompt.rs             story-bible prompts, truncation, JSON + streaming extraction
  summary.rs            rolling-summary scheduling + request construction
  export.rs             Markdown document + printable HTML for PDF export
  suggestion_engine.rs  offline template engine + keyword relevance
  views/
    controls.rs         shared segmented control
    library.rs          responsive story cards + theme + creation/deletion/exports
    setup.rs            story setup form
    writer.rs           reading/composer + streaming rail + drafts + options panel
    settings.rs         provider/key/model config + status + writing/reading options
app/style.css         semantic tokens, light/dark, motion, responsive layout
```

## Verification

Run from `app/`.

- `cargo fmt --all -- --check`
- `cargo check --all-targets`
- `cargo check --target wasm32-unknown-unknown`
- `cargo clippy --all-targets -- -D warnings`
- `cargo clippy --target wasm32-unknown-unknown -- -D warnings`
- no `.unwrap()` outside tests
- `cargo test`
- `trunk build` and `trunk build --release`
- real Chromium checks: create → write → suggest → accept → reload → persist; Ctrl+Enter;
  offline suggestions; autosave; theme; reduced motion; light/dark; desktop/mobile;
  horizontal-overflow checks; console-error checks; RTL paragraphs and composer; the
  writer Options panel and persisted appearance; the model picker, cached lists, and
  status indicator; Markdown download; print/PDF window; SSE streaming plus reasoning
  display against a mock OpenAI-compatible provider; paragraph edit surviving a reload;
  premise/reading-page alignment; and corruption salvage of the stored library
