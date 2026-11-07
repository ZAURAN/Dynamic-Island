# Codex CLI 0.160.0 reference sheet (hooks, trust, rollouts, `exec --json`)

I changed nothing under `~/.codex`. I did not run `codex exec`, because that would write a new rollout file there.

Sources:
- Hooks doc: https://learn.chatgpt.com/docs/hooks. The old URL developers.openai.com/codex/hooks redirects there. The doc calls itself the release-behavior reference.
- Generated schemas: `openai/codex` repo, `codex-rs/hooks/schema/generated/*.json`. `main` may include unreleased fields.
- Source files: `codex-rs/hooks/src/engine/discovery.rs`, `codex-rs/hooks/src/lib.rs`, `codex-rs/config/src/hook_config.rs`, `codex-rs/exec/src/exec_events.rs`.
- Local: `codex exec --help`, `codex exec resume --help`, and the most recent local rollouts.
- `docs/hooks.md` does not exist in the repo. Only `config.md`, `exec.md` and similar are there.

## 1. Hooks

**Where they are configured.** Codex reads them next to each active config layer, in any of these:
- `~/.codex/hooks.json` or an inline `[hooks]` table in `~/.codex/config.toml`
- `<repo>/.codex/hooks.json` or `<repo>/.codex/config.toml`. These load only if the project `.codex/` layer is trusted.
- Plugins (`hooks/hooks.json`) and managed `requirements.toml`.

Other facts:
- Hooks from all layers run and are merged, not overridden.
- If one layer has both `hooks.json` and `[hooks]`, Codex merges them and warns at startup.
- `[features] hooks = false` disables hooks. The default is enabled, and `codex_hooks` is the deprecated alias.
- Your `notify` entry is a separate mechanism. Hooks do not touch it.
- Your `config.toml` currently has no `[hooks]` section. A grep for "hooks" found only the `notify` line.

**Schema.** `hooks.json` is `{ "description"?: str, "hooks": { "<EventName>": [ {matcher groups} ] } }`.
- Matcher group: `{ "matcher"?: regex, "hooks": [handlers] }`. `""`, `"*"` or omitted matches everything.
- Command handler: `{ "type": "command", "command": str, "commandWindows"?: str, "timeout"?: sec, "statusMessage"?: str, "additionalContextLimit"?: n, "async"?: bool }`.
  - `commandWindows` is `command_windows` or `commandWindows` in TOML.
  - `timeout` defaults to 600. For `SessionEnd` and `Interrupt` it defaults to 1 and the maximum is 3.
- MCP handler: `{ "type": "mcp_tool", "server", "tool", "input"?: {...with ${field.path} templates} }`. `prompt` and `agent` handler types are parsed but skipped.
- Inline TOML form: `[[hooks.PreToolUse]]` with `matcher = "Bash"`, then `[[hooks.PreToolUse.hooks]]` with `type = "command"`, `command = "..."`.
- The command runs with the session `cwd`. Multiple matching hooks for one event start concurrently.
- `async: true` hooks cannot block, approve or rewrite. Their output arrives at the next safe point. Up to 8 run at once per session.

**Events (14).**
- `SessionStart` (matcher: `startup|resume|clear|compact|fork`)
- `SessionEnd`
- `PreToolUse`, `PermissionRequest`, `PostToolUse` (matcher is the tool name, e.g. `Bash`, `apply_patch` which also matches `Edit` and `Write`, or `mcp__server__tool`)
- `PreCompact`, `PostCompact` (matcher: `manual|auto`)
- `UserPromptSubmit`
- `SubagentStart`, `SubagentStop` (matcher is `agent_type`)
- `Stop`
- `PreModelRequest`, `PostModelRequest`
- `Interrupt`

`UserPromptSubmit`, `Stop`, `Interrupt` and the model-request events ignore the matcher.

**Hook stdin JSON.**
- **Common to all events:** `session_id`, `transcript_path` (string or null, format not stable), `cwd`, `hook_event_name`, `model`.
- **Turn-scoped events:** also carry `turn_id`.
- **`permission_mode`:** present on SessionStart, PreToolUse, PermissionRequest, PostToolUse, UserPromptSubmit, Subagent*, Stop and Interrupt. Values are `default|acceptEdits|plan|dontAsk|bypassPermissions`.
- **`SessionStart`:** `source` (`startup|resume|clear|compact|fork`).
- **`SessionEnd`:** `reason` (always `other` for now).
- **`UserPromptSubmit`:** `prompt`.
- **`PreToolUse`:** `tool_name`, `tool_use_id`, `tool_input`. For Bash and `apply_patch`, `tool_input.command` holds the command.
- **`PermissionRequest`:** `tool_name`, `tool_input` (includes `tool_input.description`, which may be null).
- **`PostToolUse`:** `tool_name`, `tool_use_id`, `tool_input`, `tool_response`.
- **`Stop`:** `stop_hook_active`, `last_assistant_message` (string or null). I confirmed this field list in the Stop input schema.
- **`SubagentStart`:** `agent_id`, `agent_type`.
- **`SubagentStop`:** `agent_id`, `agent_type`, `agent_transcript_path`, `stop_hook_active`, `last_assistant_message`.
- **`PreCompact` / `PostCompact`:** `trigger`.
- **`PostModelRequest`:** `status`, `error`, `token_usage`.
- **`Interrupt`:** `turn_id` of the interrupted turn.

I confirmed the SessionStart, UserPromptSubmit and Stop fields against the schema JSON files. The PreToolUse, PostToolUse and PermissionRequest schema files use `additionalProperties: true`, so I could not parse them with my quick script. Their fields come from the doc only.

**Hook outputs.**
- Exit 0 with no output means continue. Exit 2 blocks, with the reason on stderr. This works for PreToolUse, UserPromptSubmit, PostToolUse, SubagentStop and Stop.
- Common JSON keys: `continue`, `stopReason`, `systemMessage`.
- **`PreToolUse`:**
  - Deny: `{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"..."}}`. The legacy form is `{"decision":"block","reason":...}`.
  - Rewrite the call: `permissionDecision:"allow"` plus `updatedInput`.
  - Add context: `additionalContext`.
  - `ask`, `approve` and `continue:false` are unsupported and make the hook fail while the tool call proceeds.
- **`PermissionRequest`:** it fires only when approval would be needed. Output is `hookSpecificOutput.decision = {"behavior":"allow"}` or `{"behavior":"deny","message":...}`. Any deny wins, and allow skips the prompt. No decision means the normal prompt. `updatedInput`, `updatedPermissions` and `interrupt` fail closed.
- **`PostToolUse`:** `decision:"block"` replaces the tool result with feedback and does not undo the command.
- **`Stop`:** `decision:"block"` plus `reason` makes Codex continue, with the reason as a new prompt.

**For a read-only overlay:** register command hooks that write the stdin JSON somewhere and exit 0 with no stdout. That is the safest option. Plain stdout is added as developer context for SessionStart, UserPromptSubmit and SubagentStart, and is invalid for Stop, SubagentStop and Interrupt.

## 2. Hook trust

- **Rule:** non-managed hooks must be reviewed and trusted before they run.
- **Hash:** trust is recorded against the hook's current hash. A new or changed hook is marked "needs review" and **skipped until trusted**. This is from the doc and `discovery.rs`, which computes a trust status per hook and skips untrusted ones.
- **How to trust:** in the TUI, `/hooks` lists sources and lets you review, trust or disable hooks. A startup warning points you to `/hooks` when review is needed. The desktop app has "Review hooks" and Settings > Hooks.
- **Where it is persisted (from source, not seen on disk):** the user config, as `[hooks.state."<hook_key>"] trusted_hash = "<hash>"`, with optional `enabled` and `trusted_content_hash` for plugins. The key format is `{key_source}:{EventLabel}:{group_index}:{handler_index}`, where `key_source` is the path of the declaring file. A file-based edit uses the config key path `hooks.state."<key>".trusted_hash`. The exact event label spelling and hash algorithm are unconfirmed. An app-server config edit writes this key.
- **Consequence:** editing a hook's command or position changes its hash and key, so it must be re-trusted.
- **Untrusted hooks:** they are skipped, not run. I did not verify whether skipping is silent in `exec` mode. The doc only mentions the TUI startup warning.
- **Managed hooks** (`requirements.toml`) are trusted by policy.
- **Bypass:** `codex exec --dangerously-bypass-hook-trust` (also on `exec resume`) runs enabled hooks without persisted trust for that invocation only. The top-level `codex --help` I read was truncated, so I did not see whether the interactive command has the flag.
- **For your app:** you cannot silently pre-trust a hook without writing the hash into `~/.codex/config.toml`. Safest is to have the user run `/hooks` once. Alternatively, put the hooks in a file other than `config.toml` and let the user trust them.

## 3. Rollout files

I inspected the newest file plus the last 60 files for structure only. File: `~/.codex/sessions/2026/11/06/rollout-2026-11-06T19-32-08-<uuid>.jsonl`, 617 lines.

**Line envelope:** `{timestamp, ordinal, type, payload[, metadata]}`. `ordinal` is new compared with your notes.

**Top-level `type` values seen:**
- `session_meta`
- `turn_context`
- `world_state`
- `event_msg`
- `response_item`
- `token_usage_record`

**`session_meta.payload` keys:** `id`, `session_id`, `timestamp`, `cwd`, `runtime_workspace_roots`, `originator`, `cli_version`, `source`, `thread_source`, `model_provider`, `base_instructions`, `history_mode`, `context_window`, `creator_user_id`, `creator_account_id`.
- `originator` is `codex_exec` or `Codex Desktop`. For CLI TUI sessions it is probably `codex_cli_rs` or similar, but that is unconfirmed because none exist locally.
- `source` is `exec`, `vscode`, or an object `{"subagent":{"thread_spawn":{"parent_thread_id","depth","agent_path","agent_nickname","agent_role"}}}`. Filter on subagents so they do not show up as separate sessions.
- The session id equals the UUID in the filename.

**Where each thing lives:**
- **cwd:** `session_meta.payload.cwd`, and again in `turn_context.payload.cwd` per turn. `turn_context` also has `turn_id`, `model`, `approval_policy`, `sandbox_policy`, `effort`, `current_date` and `timezone`.
- **Turn start:** `event_msg` with `payload.type == "task_started"`. Keys: `turn_id`, `started_at`, `model_context_window`, `collaboration_mode_kind`.
- **Turn end:** `event_msg` with `payload.type == "task_complete"`. Keys: `turn_id`, **`last_agent_message`** (the final answer text), `started_at`, `completed_at`, `duration_ms`, `time_to_first_token_ms`.
- **Turn interrupted:** `event_msg` `turn_aborted` with `{turn_id, reason:"interrupted"}`. It appeared 15 times in the last 60 files, which matches `task_started` (241) minus `task_complete` (227).
- **Final text alternatives:** `response_item` `message` with `role:"assistant"` and `phase:"final_answer"` (`phase:"commentary"` is interim narration). Or `event_msg/item_completed` with `item.type=="AgentMessage"`, keys `content` and `phase`.
- **Shell commands:** the shell tool-call `response_item` values are not `function_call`. In these Desktop and exec sessions, the model's commands are `response_item/custom_tool_call` with `name:"exec"` and `input` as a string (JS or code text). The clean source is `event_msg/item_completed` with `item.type=="CommandExecution"`. Its keys are `command`, `cwd`, `parsed_cmd` (list of `{type, cmd, name, path}`), `source`, `status`, `exit_code`, `duration{secs,nanos}`, `aggregated_output`, `process_id`.
  - `command` was just `"list"` in my sample, not the real command line. Use `parsed_cmd[].cmd`, or `cwd`, for display.
  - `cwd` there is a `file:///C:/...` URL with percent-encoding.
- **`function_call` payload:** `name`, `namespace`, `arguments` (a JSON string), `call_id`. Names seen were collaboration and tool-ish things (`wait_agent`, `spawn_agent`, `request_user_input_async`, `js`, `sleep`), not shell. An older or other-mode session may still use `name:"shell"` or `"shell_command"`, which is unconfirmed here. Pair each call with its `function_call_output` or `custom_tool_call_output` by `call_id`.
- **Other `item_completed` item types seen:** `Reasoning`, `AgentMessage`, `UserMessage`, `FileChange`, `McpToolCall`, `ImageView`, `SubAgentActivity`, `CollabAgentToolCall`, `Extension`, `ContextCompaction`. `item_completed` also has `started_at_ms` and `completed_at_ms`.
- **Other `event_msg` types seen:** `token_count`, `thread_settings_applied`.

**Waiting for approval:** I could not confirm any rollout signal for this.
- No approval event types exist in the last 200 files.
- Every local `approval_policy` is `"never"`, so none of the sessions could have asked.
- Approvals are most likely not recorded in the rollout at all. The reliable way is a `PermissionRequest` hook, which fires only when approval is needed.
- The `request_user_input_async` function_call is a model asking the user a question. It is not the same thing as an approval.

**Minimal robust parsing recipe:**
1. Tail the file and read it as UTF-8 JSONL. Tolerate a partial last line and unknown types.
2. On `session_meta`, record `id`, `cwd` and `originator`. Skip the session if `source` is an object with `subagent`.
3. On `event_msg`: `task_started` sets status Working and saves `turn_id`. `task_complete` sets Done and takes `last_agent_message`. `turn_aborted` sets Interrupted.
4. On `event_msg/item_completed`: for `CommandExecution`, show `parsed_cmd[].cmd` plus `status` and `exit_code`. For `AgentMessage`, show the latest `content`. For `FileChange`, show `changes`.
5. For a live "running" signal, use the last `response_item` of `function_call` or `custom_tool_call` that has no matching `*_output` for its `call_id`.
6. A session is idle if the last turn event is `task_complete` or `turn_aborted`. Treat the file as stale if its mtime is old.
7. Use only `type` and `payload.type` as discriminators, because the schema is evolving (`ordinal`, `world_state` and the new item types are examples).

## 4. `codex exec --json`

From `codex-rs/exec/src/exec_events.rs`. `--json` is documented as "Print events to stdout as JSONL".

**Event types** (`type` field): `thread.started` `{thread_id}`, `turn.started`, `turn.completed` `{usage}`, `turn.failed` `{error}`, `item.started`, `item.updated`, `item.completed`, `error`.
- `turn.failed` and `item.updated` are additions beyond the list you gave.
- Each item event carries `{item: {id, type, ...}}`.

**Item types** (`snake_case` tag):
- `agent_message`: **`item.text`** holds the agent text. It is a JSON string if structured output was requested.
- `reasoning`: `{text}`.
- `command_execution`: `{command, aggregated_output, exit_code, status}`. Status is `in_progress|completed|failed|declined`.
- `file_change`: emitted only as completed.
- `mcp_tool_call`, `collab_tool_call`, `web_search`, `todo_list`, `error`.

**Stdin prompt:** from `codex exec --help`, if the prompt is omitted or is `-`, instructions are read from stdin. If stdin is piped and a prompt is also given, stdin is appended as a `<stdin>` block.

**Resume:** `codex exec resume [SESSION_ID] [PROMPT]`.
- `SESSION_ID` is a UUID or a thread name. `--last` picks the most recent session. `--all` disables cwd filtering.
- The prompt can be `-` to read from stdin.
- `--json` is accepted on resume (confirmed in its help). So are `-o/--output-last-message`, `--ephemeral`, `--skip-git-repo-check`, `-m`, `-i` and `--dangerously-bypass-hook-trust`.
- The `thread_id` from `thread.started` is the same UUID as the rollout's `session_meta.payload.id`. This is likely but I did not verify it by running anything.
- Whether a resumed run re-emits `thread.started` with the same id is unconfirmed.
- Also available: `codex exec fork`, and `codex queue` ("Queue a message for an existing session"), which I did not investigate.

## Unconfirmed

- Exact hook event label spellings in `hooks.state` keys, and the hash algorithm.
- Whether untrusted hooks warn in `exec` mode.
- Any rollout-level approval signal.
- The `originator` value for plain CLI TUI sessions.
- Actual `codex exec --json` output, since I did not run it.