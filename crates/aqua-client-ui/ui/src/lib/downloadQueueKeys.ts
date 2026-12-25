/** Stable, account-scoped identifiers for persisted background media work. */
export function pendingAccountKey(server: string | null | undefined, username: string | null | undefined): string {
  return username ? JSON.stringify(["aqua.pendingDownloads", server ?? "", username]) : "";
}

export function pendingEntryKey(account: string, chatId: string): string {
  return JSON.stringify([account, chatId]);
}
