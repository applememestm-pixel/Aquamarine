# GLib security backport

Exact source archive from crates.io package glib 0.18.5:
https://crates.io/crates/glib/0.18.5
Archive SHA-256: 233daaf6e83ae6a12a52055f568f9d7cf4671dabb78ff9560ab6da230ce00ee5 (equal to the prior lockfile checksum). The original source and license/copyright are preserved under glib-0.18.5. The only source change is the two-line mutability fix in variant_iter.rs from merged upstream https://github.com/gtk-rs/gtk-rs-core/pull/1343/files (commit b5a4071), addressing https://rustsec.org/advisories/RUSTSEC-2024-0429.html.

The existing GTK3 ecosystem requires glib 0.18; glib 0.20+ is not a drop-in change. Both application manifests pin this source via Cargo's local patch mechanism for reproducibility. This is a backport, not a new upstream release or version spoof. The third-party generated bindings and their tests comprise the large majority of the added lines, not new Aquamarine code. Remove this vendor patch upon a verified supported GTK migration. Do not ignore other advisories.
