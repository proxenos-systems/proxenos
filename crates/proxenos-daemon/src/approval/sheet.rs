// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The sheet's text (gortyn/phase-6, P6-24; decision 8, O3, Q05): what the
//! Touch ID sheet says an ask is for, built from the daemon's OWN records.
//!
//! macOS shows it as "proxenos-approval is trying to `<this text>`." — the one
//! line the operator reads at the moment of decision. It is CONTEXT, never a
//! diff (decision 8), and names:
//! - what is being signed: a login to a destination as a user (`userauth`),
//!   or a signature under a namespace (`sshsig`);
//! - the sandbox that asked: its label, and its recipe;
//! - the key, by a short fingerprint;
//! - the allowance the ask spends.
//!
//! **Where each name comes from** ([`SheetSources::facts`]) — never from a
//! byte the guest sent, except the user and the namespace the verdict itself
//! judged:
//! - the label and the recipe's STORED content hash: the sandbox's row;
//! - the recipe's name: the recipe store, looked up by that hash, and shown
//!   beside that hash's prefix. A recipe since removed or replaced shows the
//!   stored hash's prefix alone, never the name of whatever the store holds
//!   now (Q05); a raw-created sandbox shows "no recipe";
//! - the destination: the PROVED host key's seat in the pin store, else a
//!   plain name the operator's own `known_hosts` gives that key, else the
//!   host key itself. The trust stores every backend derives a guest's
//!   `known_hosts` from are read whole and as one store before anything is
//!   named: an `@revoked` line in any of them names nothing, a pinned seat
//!   included;
//! - the allowance: the one the spend chose (Q04), known only after the
//!   spend — so a [`SheetDraft`] is FINISHED then, synchronously.
//!
//! **One rendering rule for every string** (O3, RULED (b);
//! [`SheetDraft::from_facts`] is its one application): a name is shown only if
//! it is 1 to `cap` characters from `[A-Za-z0-9._:@+/=_-]` — no space, quote,
//! bracket, control or non-ASCII character, so no name can imitate the
//! sheet's own wording, and no non-ASCII look-alike glyph reaches it. A name that
//! fails is replaced by its record's short unforgeable id (the sandbox id's
//! prefix, the recipe's content-hash prefix, the host key), or — a user, a
//! namespace — by a fixed placeholder. A user the spent allowance does not pin
//! (`any_user`) is the guest's choice, and the sheet says so.
//!
//! The rule cannot stop an ASCII look-alike (`cIaude-code` for `claude-code`),
//! a case variant, or a name reused by another recipe, and a recipe name is
//! what an agent that can register recipes chooses. So a SHOWN recipe name
//! always carries its stored content-hash prefix beside it (`recipe
//! claude-code #3f9a1c2d4e5f…`; the security review's S3): a look-alike or a
//! reused name differs from the trusted text in a part no agent chooses, and a
//! recipe named `unknown` never reads as the `recipe unknown` fallback (S14).
//!
//! **The length** (Q2): macOS shows at most 512 characters of the reason and
//! cuts the rest with no marker (6.0, G1). Every string is capped so that the
//! whole text stays within [`MAX_SHEET_CHARS`], and the allowance, which comes
//! last, is never the part cut. Nothing is truncated: a string over its cap
//! renders as its fallback.

use std::io::Read as _;
use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine as _;
use proxenos_grants::{SelfSeatSign, SignKind};
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_types::SandboxId;

use super::runner::SheetText;

/// The longest reason text proxd hands the sheet, in characters: one under
/// the 512 macOS shows (6.0, G1).
pub(crate) const MAX_SHEET_CHARS: usize = 511;

/// Each string's cap, in characters (every shown string is ASCII, so bytes).
/// Sized so the longest possible text stays within [`MAX_SHEET_CHARS`].
const LABEL_CAP: usize = 48;
const RECIPE_CAP: usize = 48;
const HOST_CAP: usize = 64;
const USER_CAP: usize = 32;
const NAMESPACE_CAP: usize = 32;
/// The grant-id grammar's own ceiling, so a canonical id always shows whole.
const ALLOWANCE_CAP: usize = proxenos_mesh_cert::GRANT_MAX_ID_BYTES;

/// How much of a recipe's content hash the sheet shows — beside a shown name,
/// or in place of a name that fails the rule: 48 bits, so an agent that can
/// register recipes cannot grind one whose prefix reads as another's.
const RECIPE_HASH_PREFIX: usize = 12;
/// How much of the sandbox id a fallback shows. The id is the daemon's random
/// v4 uuid; no agent chooses it.
const SANDBOX_ID_PREFIX: usize = 8;

/// The most of one `known_hosts` file the destination lookup reads. A longer
/// file names nothing (`SheetSources::destination`).
const MAX_KNOWN_HOSTS_BYTES: u64 = 4 * 1024 * 1024;

/// The one rendering rule (O3): `s` if it is 1 to `cap` characters, every one
/// from `[A-Za-z0-9._:@+/=_-]`.
pub(crate) fn shown(s: &str, cap: usize) -> Option<&str> {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"._:@+/=_-".contains(&b);
    ((1..=cap).contains(&s.len()) && s.bytes().all(allowed)).then_some(s)
}

/// `SHA256:9fT2…Qk` — the draft's short key fingerprint, from a fingerprint
/// in the fixed grammar; `None` for anything else.
fn short_fingerprint(fp: &str) -> Option<String> {
    let fp = Fingerprint::parse(fp).ok()?;
    let digest = fp.as_str().strip_prefix("SHA256:")?;
    Some(format!(
        "SHA256:{}…{}",
        &digest[..4],
        &digest[digest.len() - 2..]
    ))
}

/// What the records said, before the one rule: a draft's only input. Built
/// by [`SheetSources::facts`] in production and by hand in the tables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Facts {
    pub sandbox: SandboxId,
    /// The sandbox's row, when it could be read.
    pub row: Option<RowFacts>,
    pub action: ActionFacts,
    /// The requested key's fingerprint, as the verdict judged it.
    pub key_fp: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RowFacts {
    pub label: String,
    pub recipe: RecipeFacts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RecipeFacts {
    /// No stored content hash: a raw create (Q05).
    NoRecipe,
    /// The store holds a recipe whose CURRENT content hash is the stored one.
    Current { hash: String, name: String },
    /// The launching recipe (by its stable id) is still in the store, but
    /// edited since the launch: its current hash is not the stored one
    /// (release-readiness T13, `future/0268` R-5).
    Edited { hash: String, name: String },
    /// No recipe in the store has the stored id (or, for a spec written
    /// before ids, the stored hash): removed or replaced.
    Gone { hash: String },
    /// The row's spec, or the store, could not be read.
    Unknown { hash: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ActionFacts {
    Login {
        destination: DestinationFacts,
        user: String,
    },
    Sign {
        namespace: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DestinationFacts {
    /// The pin store's seat for the proved host key (a device uuid), which
    /// no trust store revokes.
    Seat(String),
    /// A plain name the operator's `known_hosts` gives the proved host key.
    Named(String),
    /// A proved host key no store names.
    HostKey(String),
    /// A login that proved no destination (`allow_unbound_destination`).
    Unbound,
}

/// Where the sheet's names come from — the daemon's records, read per ask
/// (P6-24). ONE per daemon, beside the door.
pub(crate) struct SheetSources {
    sandboxes: proxenos_sandbox::SandboxStore,
    recipes: Arc<dyn proxenos_recipes::RecipeRegistry>,
    pins: Arc<proxenos_kernel::ssh::SshPinStore>,
    /// The operator's `known_hosts` files, in lookup order.
    known_hosts: Vec<PathBuf>,
}

impl SheetSources {
    pub(crate) fn new(
        sandboxes: proxenos_sandbox::SandboxStore,
        recipes: Arc<dyn proxenos_recipes::RecipeRegistry>,
        pins: Arc<proxenos_kernel::ssh::SshPinStore>,
        known_hosts: Vec<PathBuf>,
    ) -> Self {
        Self {
            sandboxes,
            recipes,
            pins,
            known_hosts,
        }
    }

    /// Everything the sheet shows but the allowance, read fresh — under the
    /// sheet permit, so a recipe removed while the ask waited already shows
    /// as removed. Reads only; a record that cannot be read becomes its
    /// fallback, never an error, so a lookup can never keep the operator from
    /// deciding. `sign` is the request the verdict judged: the sheet and the
    /// verdict cannot describe different operations.
    pub(crate) async fn facts(&self, sandbox: SandboxId, sign: &SelfSeatSign<'_>) -> Facts {
        let action = match sign.kind {
            SignKind::Userauth {
                user,
                dest_hostkey_fp,
            } => ActionFacts::Login {
                destination: match dest_hostkey_fp {
                    Some(fp) => self.destination(fp).await,
                    None => DestinationFacts::Unbound,
                },
                user: user.to_owned(),
            },
            SignKind::Sshsig { namespace } => ActionFacts::Sign {
                namespace: namespace.to_owned(),
            },
        };
        Facts {
            sandbox,
            row: self.row(sandbox).await,
            action,
            key_fp: sign.key_fp.to_owned(),
        }
    }

    /// The sandbox's label and recipe, from its row and the recipe store. The
    /// stored hash and id are read off the spec's wire form alone: whatever
    /// else the spec holds is not the sheet's to judge.
    async fn row(&self, sandbox: SandboxId) -> Option<RowFacts> {
        use prost::Message as _;
        let record = self.sandboxes.get_sandbox(sandbox).await.ok()??;
        let recipe =
            match proxenos_proto::sandbox::SandboxSpecProto::decode(record.spec_payload.as_slice())
            {
                Err(_) => RecipeFacts::Unknown {
                    hash: String::new(),
                },
                // Only `recipe_launch` sets them; a raw create's are cleared.
                Ok(spec) if spec.recipe_content_hash.is_empty() => RecipeFacts::NoRecipe,
                // A spec written before recipe ids carries the hash alone.
                Ok(spec) if spec.recipe_id.is_empty() => {
                    self.recipe(spec.recipe_content_hash).await
                }
                Ok(spec) => {
                    self.recipe_by_id(&spec.recipe_id, spec.recipe_content_hash)
                        .await
                }
            };
        Some(RowFacts {
            label: record.label,
            recipe,
        })
    }

    /// The launching recipe, by the stable `id` the spec stores
    /// (release-readiness T13): named whether or not it was edited since
    /// (an edit keeps the id), and told apart by the stored `hash`. One row
    /// decoded, so another undecodable row cannot hide it. A recipe that
    /// merely shares the name or the hash under another id is not this one.
    async fn recipe_by_id(&self, id: &str, hash: String) -> RecipeFacts {
        let Ok(id) = uuid::Uuid::parse_str(id) else {
            return RecipeFacts::Unknown { hash };
        };
        match self.recipes.get_recipe(&proxenos_types::RecipeId(id)).await {
            Ok(Some(recipe)) => match proxenos_recipes::content_hash(&recipe) {
                Ok(current) if current == hash => RecipeFacts::Current {
                    hash,
                    name: recipe.name,
                },
                Ok(_) => RecipeFacts::Edited {
                    hash,
                    name: recipe.name,
                },
                Err(_) => RecipeFacts::Unknown { hash },
            },
            Ok(None) => RecipeFacts::Gone { hash },
            Err(_) => RecipeFacts::Unknown { hash },
        }
    }

    /// The recipe whose CURRENT content hash is the stored `hash` — looked up
    /// by that hash and nothing else: the fallback for a spec stored before
    /// recipe ids.
    async fn recipe(&self, hash: String) -> RecipeFacts {
        let Ok(recipes) = self.recipes.list_recipes(true).await else {
            return RecipeFacts::Unknown { hash };
        };
        match recipes
            .into_iter()
            .find(|recipe| proxenos_recipes::content_hash(recipe).is_ok_and(|h| h == hash))
        {
            Some(recipe) => RecipeFacts::Current {
                hash,
                name: recipe.name,
            },
            None => RecipeFacts::Gone { hash },
        }
    }

    /// The proved host key's name: a fleet seat the pin store pins it to,
    /// else a plain name the operator's `known_hosts` gives it — unless a
    /// trust store revokes the key.
    ///
    /// The trust stores are ONE store, as the guest's derived `known_hosts`
    /// is (the backends concatenate the same files and apply revocations
    /// store-wide): EVERY listed file is read before anything is decided,
    /// the pin store's seat included, and an `@revoked` line for the key in
    /// ANY file names nothing. Unrevoked, a key the pin store pins is named
    /// by its seat, whatever a file calls it — a seat keeps operator
    /// revocations, never operator trust, as the guest's derivation keeps
    /// them; any other key is named by the first file in lookup order that
    /// names it. A file longer than the cap is never cut silently: a
    /// revocation past the cut could not be seen, so an oversize file names
    /// nothing for every key, a seat's included — an unprocessed revocation
    /// never widens trust (the derivation's own rule, which withholds a
    /// seat's pins too). A file that is missing or unreadable is skipped, as
    /// the derivation treats it as empty.
    async fn destination(&self, fp: &str) -> DestinationFacts {
        let Ok(fp) = Fingerprint::parse(fp) else {
            // Off the grammar the broker produces: named by nothing.
            return DestinationFacts::HostKey(fp.to_owned());
        };
        let pins = self.pins.clone();
        let known_hosts = self.known_hosts.clone();
        let host_key = fp.as_str().to_owned();
        let lookup = move || {
            let unnamed = || DestinationFacts::HostKey(fp.as_str().to_owned());
            let mut named = None;
            for path in &known_hosts {
                let Ok(file) = std::fs::File::open(path) else {
                    continue;
                };
                // One byte past the cap, so a cut is seen rather than taken
                // for the end of the file.
                let mut bytes = Vec::new();
                if file
                    .take(MAX_KNOWN_HOSTS_BYTES + 1)
                    .read_to_end(&mut bytes)
                    .is_err()
                {
                    continue;
                }
                if bytes.len() as u64 > MAX_KNOWN_HOSTS_BYTES {
                    return unnamed();
                }
                match known_host_name(&String::from_utf8_lossy(&bytes), &fp) {
                    // The operator revoked this key: no name vouches for it,
                    // whichever file holds the name, and no pin does either.
                    KnownHost::Revoked => return unnamed(),
                    KnownHost::Named(name) => {
                        named.get_or_insert(name);
                    }
                    KnownHost::Unknown => {}
                }
            }
            // Only now, with every store read: a pin outranks a store's name,
            // never a store's revocation.
            if let Ok(Some(seat)) = pins.device_for_hostkey(&fp) {
                return DestinationFacts::Seat(seat);
            }
            named.map_or_else(unnamed, DestinationFacts::Named)
        };
        tokio::task::spawn_blocking(lookup)
            .await
            .unwrap_or(DestinationFacts::HostKey(host_key))
    }
}

/// What one `known_hosts` text says about a host key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum KnownHost {
    /// A plain host name on a line holding this key.
    Named(String),
    /// An `@revoked` line names this key.
    Revoked,
    /// Nothing usable.
    Unknown,
}

/// The first plain host name `text` (OpenSSH `known_hosts` format) gives the
/// key `fp`. Hashed (`|1|…`), negated and wildcard patterns name no host;
/// `@cert-authority` lines hold a CA's key, not a host's; an `@revoked` line
/// for the key wins over any name. `[host]:port` shows as `host:port`,
/// lowercased as OpenSSH matches it, and only through the one rule.
pub(crate) fn known_host_name(text: &str, fp: &Fingerprint) -> KnownHost {
    let mut named = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (marker, rest) = match line.strip_prefix('@') {
            Some(marked) => match marked.split_once(char::is_whitespace) {
                Some((marker, rest)) => (Some(marker), rest.trim_start()),
                None => continue,
            },
            None => (None, line),
        };
        let mut fields = rest.split_whitespace();
        let (Some(hosts), Some(_key_type), Some(key)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let Ok(blob) = base64::engine::general_purpose::STANDARD.decode(key) else {
            continue;
        };
        if Fingerprint::of_blob(&blob) != *fp {
            continue;
        }
        match marker {
            Some("revoked") => return KnownHost::Revoked,
            Some(_) => continue,
            None => {}
        }
        if named.is_none() {
            named = hosts.split(',').find_map(plain_host);
        }
    }
    named.map_or(KnownHost::Unknown, KnownHost::Named)
}

/// One `known_hosts` host pattern as a name, if it is a plain one.
fn plain_host(pattern: &str) -> Option<String> {
    if pattern.starts_with(['|', '!']) || pattern.contains(['*', '?']) {
        return None;
    }
    let name = match pattern.strip_prefix('[') {
        Some(bracketed) => {
            let (host, port) = bracketed.split_once("]:")?;
            format!("{host}:{port}")
        }
        None => pattern.to_owned(),
    };
    shown(&name, HOST_CAP).map(str::to_ascii_lowercase)
}

/// Everything the sheet says but the allowance, through the one rule
/// (P6-24). Every field is already rendered: ASCII from the rule, or fixed
/// text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SheetDraft {
    /// `sign in to <destination> as <user>` without the any-user mark, or
    /// the signing phrase.
    action: String,
    /// A login's user was shown (the mark is appended at finish when the
    /// spent allowance permits any user).
    login: bool,
    /// `"<label>"` or the id prefix, with the recipe in parentheses.
    asker: String,
    /// The short key fingerprint, or a phrase saying it cannot be shown.
    key: String,
}

impl SheetDraft {
    /// The one application of the rendering rule: every string of `facts`
    /// is shown through [`shown`] or replaced by its fallback.
    pub(crate) fn from_facts(facts: &Facts) -> Self {
        let id = facts.sandbox.0.simple().to_string();
        let id = format!("{}…", &id[..SANDBOX_ID_PREFIX]);
        let (action, login) = match &facts.action {
            ActionFacts::Login { destination, user } => {
                let destination = match destination {
                    DestinationFacts::Seat(seat) => match shown(seat, 36) {
                        Some(seat) if seat.len() > 6 => {
                            format!("seat {}…{}", &seat[..4], &seat[seat.len() - 2..])
                        }
                        _ => "a fleet seat that cannot be named".to_owned(),
                    },
                    DestinationFacts::Named(name) => match shown(name, HOST_CAP) {
                        Some(name) => name.to_owned(),
                        None => "a host that cannot be named".to_owned(),
                    },
                    DestinationFacts::HostKey(fp) => match short_fingerprint(fp) {
                        Some(key) => format!("a host with host key {key}"),
                        None => "a host that cannot be named".to_owned(),
                    },
                    DestinationFacts::Unbound => "an unidentified host".to_owned(),
                };
                let user = match shown(user, USER_CAP) {
                    Some(user) => format!("\"{user}\""),
                    None => "a user name that cannot be shown".to_owned(),
                };
                (format!("sign in to {destination} as {user}"), true)
            }
            ActionFacts::Sign { namespace } => (
                match shown(namespace, NAMESPACE_CAP) {
                    Some("git") => "sign a git commit or tag (namespace \"git\")".to_owned(),
                    Some(namespace) => format!("sign with namespace \"{namespace}\""),
                    None => "sign with an SSHSIG namespace that cannot be shown".to_owned(),
                },
                false,
            ),
        };
        let prefix = |hash: &str| -> String {
            hash.chars()
                .filter(char::is_ascii_hexdigit)
                .take(RECIPE_HASH_PREFIX)
                .collect()
        };
        let asker = match &facts.row {
            None => format!("{id} (recipe unknown)"),
            Some(RowFacts { label, recipe }) => {
                let label = shown(label, LABEL_CAP);
                let recipe = match recipe {
                    RecipeFacts::Current { hash, name } => match shown(name, RECIPE_CAP) {
                        Some(name) => format!("recipe {name} #{}…", prefix(hash)),
                        None => format!("recipe #{}…", prefix(hash)),
                    },
                    RecipeFacts::Edited { hash, name } => match shown(name, RECIPE_CAP) {
                        Some(name) => {
                            format!("recipe {name} #{}…, edited since launch", prefix(hash))
                        }
                        None => format!("recipe #{}…, edited since launch", prefix(hash)),
                    },
                    RecipeFacts::Gone { hash } => format!("recipe #{}…", prefix(hash)),
                    RecipeFacts::Unknown { .. } => "recipe unknown".to_owned(),
                    RecipeFacts::NoRecipe if label.is_some() => format!("no recipe, id {id}"),
                    RecipeFacts::NoRecipe => "no recipe".to_owned(),
                };
                match label {
                    Some(label) => format!("\"{label}\" ({recipe})"),
                    None => format!("{id} ({recipe})"),
                }
            }
        };
        let key = match short_fingerprint(&facts.key_fp) {
            Some(key) => format!("key {key}"),
            None => "a key that cannot be shown".to_owned(),
        };
        Self {
            action,
            login,
            asker,
            key,
        }
    }

    /// The sheet's text for the allowance the spend chose. `any_user`: the
    /// spent allowance's binding permits any remote user, so a login's user
    /// is the guest's choice and says so. `counted`: the spend took one use
    /// of a FINITE allowance — `ApprovalSpend::Pending`'s own bit, from the
    /// same spend that chose the allowance, `false` only for an unlimited
    /// one. An unlimited allowance consumes no counted budget (decision 5),
    /// so its sheet says the ask draws on it rather than that it uses one
    /// use (the operator's X1 ruling, 2026-10-05). Synchronous — it runs
    /// between the spend and the sheet, where nothing awaits.
    pub(crate) fn finish(&self, allowance: &str, any_user: bool, counted: bool) -> SheetText {
        let mark = if self.login && any_user {
            " (any user permitted)"
        } else {
            ""
        };
        let spend = if counted {
            "uses one use of"
        } else {
            "draws on"
        };
        let allowance = match shown(allowance, ALLOWANCE_CAP) {
            Some(id) if counted => format!("allowance \"{id}\""),
            Some(id) => format!("unlimited allowance \"{id}\""),
            // Unreachable for a verified record, whose id grammar is a subset
            // of the rule: the fixed fallback, whichever the spend.
            None => "an allowance whose id cannot be shown".to_owned(),
        };
        let text = format!(
            "{}{mark} for sandbox {} with {} — one signature; this ask {spend} {allowance}",
            self.action, self.asker, self.key
        );
        // The caps make this true for every input (pinned by the maximal and
        // the property tables); a text over it would lose its allowance.
        debug_assert!(text.chars().count() <= MAX_SHEET_CHARS, "{text}");
        SheetText::new(&text).expect("every part is rule-checked ASCII or fixed text")
    }
}

#[cfg(test)]
#[path = "sheet_tests.rs"]
mod tests;
