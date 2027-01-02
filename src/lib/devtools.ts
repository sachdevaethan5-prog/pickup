// Settings › Developer tools: copy for each switch, the copy-paste setup for each AI tool, and
// small time helpers. Pure, so it's all unit-tested.

import type { DevToolsConfirmFile, DevToolsPermissionKey } from "../types/protocol";
import { formatSize } from "../tugboat-page/chunks";

/** What each switch lets AI tools (and the `tug` command) do, in plain words. */
export const PERMISSION_HELP: Record<DevToolsPermissionKey, string> = {
  codes: "Read the newest verification code (from the last 10 minutes).",
  search: "Read your conversations, and search your texts and notifications.",
  dev_notifications: "Read recent notifications from GitHub, Slack, Linear, Jira, Sentry, PagerDuty, Vercel and Netlify.",
  tugboat_files: "See files you sent from your phone with Wi-Fi Drop, and look at small images.",
  phone_status: "See whether your phone is connected, its battery, and what's playing.",
  media: "Play, pause and skip music on your phone.",
  send_text: "Ask to text someone. You always see the message first, and it's sent only if you click Send.",
  tugboat_send:
    "Ask to send files from this PC to your iPhone with Wi-Fi Drop (pickup drop). You always see which files first, and they're sent only if you click Send.",
  authenticator_codes:
    "Get an authenticator code for a site, only while your iPhone is near. Pickup shows you which tool used which code.",
  phone_screen: "See what's on your iPhone's screen, and which apps it has. Asking for a conversation opens it on the phone and scrolls through it, so it's marked as read. Nothing else can be touched with this alone. Needs Phone screen below.",
  phone_use:
    "Open apps, scroll and go home by itself, except in places like Settings, Wallet, Mail, Messages and your bank. For anything else you see a picture of what it will press, or a list of the steps, and it happens only if you click Do it. It can never answer a sign-in request.",
  phone_no_ask:
    "Skips that card for taps, typing, scrolling and opening apps. You still get it for anything that sends, pays, buys, deletes, confirms or changes something, for password fields and for sideways swipes. It can still never answer a sign-in request. Does nothing while Use your phone is off.",
};

export interface SetupSnippet {
  id: "claude" | "codex" | "cursor" | "vscode";
  name: string;
  /** Where it goes, in a few words. */
  where: string;
  code: string;
}

/** JSON string contents: backslashes and quotes escaped. */
const jsonPath = (p: string) => JSON.stringify(p);

/**
 * A TOML string for a path: a literal string ('…') keeps Windows backslashes as they are, but
 * can't hold a `'` (C:\Users\O'Brien), so then a basic string with JSON-style escapes, which
 * TOML reads the same way.
 */
export function tomlString(p: string): string {
  return p.includes("'") || /[\u0000-\u001f]/.test(p) ? JSON.stringify(p) : `'${p}'`;
}

/** Copy-paste setup for each AI tool, pointing at this PC's tug command. */
export function setupSnippets(cliPath: string): SetupSnippet[] {
  return [
    {
      id: "claude",
      name: "Claude Code",
      where: "Run in a terminal",
      code: `claude mcp add --scope user pickup -- "${cliPath}" mcp`,
    },
    {
      id: "codex",
      name: "Codex",
      where: "Add to ~/.codex/config.toml",
      code: `[mcp_servers.pickup]\ncommand = ${tomlString(cliPath)}\nargs = ["mcp"]`,
    },
    {
      id: "cursor",
      name: "Cursor",
      where: "Add to ~/.cursor/mcp.json",
      code: `{\n  "mcpServers": {\n    "pickup": { "command": ${jsonPath(cliPath)}, "args": ["mcp"] }\n  }\n}`,
    },
    {
      id: "vscode",
      name: "VS Code",
      where: "Add to mcp.json (MCP: Open User Configuration)",
      code: `{\n  "servers": {\n    "pickup": { "type": "stdio", "command": ${jsonPath(cliPath)}, "args": ["mcp"] }\n  }\n}`,
    },
  ];
}

/** "just now", "5 min ago", "3 h ago", "yesterday", or the date. */
export function lastUsedLabel(at: number, now: number): string {
  const s = Math.max(0, (now - at) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86_400) return `${Math.floor(s / 3600)} h ago`;
  if (s < 2 * 86_400) return "yesterday";
  return new Date(at).toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

/** Whole seconds left on the confirmation card (never negative). */
export function secondsLeft(expiresAt: number, now: number): number {
  return Math.max(0, Math.ceil((expiresAt - now) / 1000));
}

/** "1:05" for the card's countdown. */
export function countdown(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** How long Send stays disabled after the card appears, so a click or key already on its way can't send. */
export const SEND_ARM_MS = 1500;

/** Send is clickable only once the card has been up a moment and tug's window has focus. */
export function sendArmed(shownAt: number, now: number, windowFocused: boolean): boolean {
  return windowFocused && now - shownAt >= SEND_ARM_MS;
}

/**
 * Who's asking, for the card's sentence. tug has already tamed it and, for an AI tool, said so
 * ("Claude Code (an AI tool)": the name is the tool's own claim); "" → "An AI tool".
 */
export function askerName(tool: string): string {
  const t = tool.trim();
  return t.length ? t : "An AI tool";
}

/** The file card's question: "Send report.pdf (2.1 MB) to your iPhone?" or "Send 3 files (4.2 MB) to your iPhone?" */
export function filesQuestion(files: DevToolsConfirmFile[]): string {
  const total = files.reduce((sum, f) => sum + f.size, 0);
  const what = files.length === 1 ? files[0].name : `${files.length} files`;
  return `Send ${what} (${formatSize(total)}) to your iPhone?`;
}

/** Where a file on the card comes from: its folder, or what was piped into the command. */
export function fileFrom(file: DevToolsConfirmFile): string {
  return file.folder ?? "Piped into the Pickup command";
}
