# Tool guide for agents

How agents find their way around this repository and call their tools. The rules that
hold everywhere come first; then what differs between the harnesses agents run in. Project
rules (stability, layers, testing, the definition of done) are in `AGENTS.md`; this file is
only about tools.

## 1. Rules for every harness

1. **CodeGraph before grep and reading files.** The repository is indexed (`.codegraph/` at
   the root). To understand or locate code (how something works, where a symbol is, what
   calls it, what an edit would affect), ask CodeGraph first: `codegraph_explore` with
   symbol or file names, or a question in plain words. It returns the symbols' current
   source with line numbers, the call paths between them and what depends on them.
   Treat that source as read; do not grep or re-read it to check. Fall back to grep and
   reading files for what CodeGraph does not index (configs, docs) or did not cover.
2. **Never guess an external crate's API.** For a dependency's types and functions:
   1. the source first: rust-analyzer's go-to-definition, or the crate's source in the
      local cargo registry (`~/.cargo/registry/src/`); the source is the truth;
   2. then its documentation on docs.rs for the exact version in `Cargo.lock`;
   3. not from memory or training data. If neither source nor docs answer, the task is
      blocked until they do.
3. **Change files with the harness's edit and write tools,** not with ad-hoc scripts, unless
   the change is mechanical across many files (a rename of a path in every reference); then
   review the diff afterwards.
4. **Cargo through the xtask alias.** `cargo xtask ci` is the definition of done and runs the
   tests the way CI does (`AGENTS.md` section 6); `cargo test -p <crate>`,
   `cargo clippy --workspace` and `cargo xtask layers` for the steps in between.
5. **Git:** read freely; commit only on a branch, never on `main`, and check the branch right
   before each commit (`AGENTS.md` section 3). Agents never push, open pull requests or
   merge into `main`; the maintainer does.

### Order of work

1. **Find and understand:** CodeGraph (`codegraph_explore`).
2. **Read what CodeGraph did not cover:** the harness's read tool, or grep for configs and
   docs.
3. **Research dependencies:** source, then docs.rs (rule 2).
4. **Change:** the edit and write tools.
5. **Check:** cargo (rule 4), and for UI changes a headless snapshot you have looked at.

## 2. Claude Code

- CodeGraph is an MCP tool called directly: `codegraph_explore` with a `query` (it may be
  listed as deferred: load it by name through the tool search first). Without the MCP
  server, the shell has the same: `codegraph explore "<symbols or question>"`.
- Files: Read, Edit and Write; Bash for cargo, git and short shell commands.
- rust-analyzer, where configured, is the LSP tool; otherwise read the crate's source in
  the cargo registry.

## 3. OpenCode with local models

OpenCode splits tools in two kinds. Mixing them up causes execution errors.

**Top-level tools** are called directly, never inside an `execute` block:

| Category | Tools |
| :--- | :--- |
| Filesystem | `read`, `write`, `edit`, `glob`, `grep` |
| Web | `websearch`, `webfetch` |
| System and control | `shell` (restricted), `question`, `subagent`, `skill` |

**Code-mode tools** are MCP servers inside a JavaScript runtime and are called only through
the `tools` object inside an `execute` block:

| Category | Call inside `execute` |
| :--- | :--- |
| CodeGraph | `await tools.codegraph.codegraph_explore(...)` |
| Rust analysis | `await tools["rust-analyzer"]...` |
| Go analysis | `await tools.gopls...` |
| Harness and session | `await tools.opencode...` |
| Browser | `await tools.playwright...` |
| Tool discovery | `await tools.search(...)` |

- Wrong: `websearch` or `read` inside `execute { ... }`. Right: a direct call.
- Wrong: `codegraph_explore` as a top-level call. Right:
  `execute { await tools.codegraph.codegraph_explore(...) }`.
- The `execute` runtime has **no** Node.js modules (`fs`, `path`, `os`) and no `require` or
  `import` for files: every file change goes through the top-level `write` and `edit`.
- `shell` is for cargo and the allowed git commands; most other commands need the user's
  approval or are refused.

## 4. Other harnesses

Map the rules in section 1 onto the harness's own tools: whatever calls CodeGraph (an MCP
tool or the `codegraph` command), whatever reads and edits files, whatever runs cargo. Add
a section here when a harness has rules of its own, as OpenCode does.
