/** Stable, account-scoped identifiers for persisted background media work. */
export function pendingAccountKey(server: string | null | undefined, username: string | null | undefined): string {
  return username ? JSON.stringify(["aqua.pendingDownloads", server ?? "", username]) : "";
}

export function pendingEntryKey(account: string, chatId: string): string {
  return JSON.stringify([account, chatId]);
}

/** Do not drop a persisted task when the foreground temporarily owns it. */
export function backgroundQueueDecision(account: string, current: string, id: string, activeId: string | null | undefined, enabled: boolean): "run" | "retain" {
  return account && account === current && enabled && id !== activeId ? "run" : "retain";
}
