/**
 * Local contact book — extra per-peer metadata the backend doesn't
 * know about: full name (ФИО) and phone number. Keyed by username
 * (the peer_id the backend uses for routing).
 *
 * Lives in localStorage for now, which is per-vault-directory in
 * practice because each instance has its own webview profile. When
 * registration-by-email lands we'll move this into the encrypted
 * vault alongside the sessions table.
 */
import { writable, get } from "svelte/store";
import { localContactMatches } from "./contactSearch";

export interface Contact {
  full_name?: string;
  phone?: string;
}

const KEY = "aqua-contacts";

function load(): Record<string, Contact> {
  try {
    const raw=JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return raw && typeof raw === "object" && !Array.isArray(raw) ? raw : {};
  } catch {
    return {};
  }
}

export const contacts = writable<Record<string, Contact>>(load());

contacts.subscribe((v) => {
  try {
    localStorage.setItem(KEY, JSON.stringify(v));
  } catch {
    /* private mode / blocked storage — fine, we just lose metadata */
  }
});

/** Explicitly save a contact, even if only the username is known. */
export function saveContact(username: string, info: Contact) {
  const u = username.trim().replace(/^@+/, "").toLowerCase();
  if (!/^[a-z0-9_.]{3,32}$/.test(u)) return;
  const clean: Contact = {};
  if (info.full_name?.trim()) clean.full_name = info.full_name.trim();
  if (info.phone?.trim())     clean.phone     = info.phone.trim();
  // An explicitly saved username is a real contact even without metadata.
  contacts.update((all) => ({ ...all, [u]: clean }));
}

export function removeContact(username: string) {
  const u=username.trim().replace(/^@+/,"").toLowerCase();
  contacts.update(all => { const { [u]: _, ...rest } = all; return rest; });
}

export function getContact(username: string): Contact | undefined {
  const book=get(contacts), key=username.trim().replace(/^@+/, "").toLowerCase();
  return Object.hasOwn(book,key)?book[key]:undefined;
}

/**
 * Return the best display name for a chat / peer. Falls back to the
 * backend-supplied name (usually the username) if we have no stored
 * contact.
 */
export function displayName(username: string, fallback: string): string {
  const c = get(contacts)[username.trim().replace(/^@+/, "").toLowerCase()];
  return c?.full_name && c.full_name.length > 0 ? c.full_name : fallback;
}

/**
 * Case-insensitive substring match against any of a contact's
 * fields (full_name, phone, username). Powers the global search bar.
 */
export function contactMatches(username: string, query: string): boolean {
  const c=getContact(username);
  return localContactMatches(username,c?.full_name??"",c?.phone??"",query,!!c);
}
