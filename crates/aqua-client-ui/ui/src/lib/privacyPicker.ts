/** Local-only exception-picker helpers; no user lookup or external transmission. */
export const validManualUsername = (raw: string): string | null => {
  const value = raw.trim().replace(/^@/, "").toLowerCase();
  return /^[a-z0-9_.]{3,32}$/.test(value) ? value : null;
};
export function applyPrivacySelection<T extends { allow: string[]; deny: string[] }>(
  rule: T, kind: "allow" | "deny", initial: ReadonlySet<string>, selected: ReadonlySet<string>,
): T {
  const other = kind === "allow" ? "deny" : "allow";
  const remove = [...initial].filter(u => !selected.has(u));
  const add = [...selected].filter(u => !initial.has(u));
  return {
    ...rule,
    [kind]: [...new Set([...rule[kind].filter(u => !remove.includes(u)), ...add])],
    [other]: rule[other].filter(u => !add.includes(u)),
  };
}
