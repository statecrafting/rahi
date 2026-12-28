//! argv, parsed (B-1): the verbs and their few flags, and the help text
//! `--help` prints, which lists exactly the verbs of B-1 (AC-2).

use std::net::IpAddr;
use std::path::PathBuf;

use rahi_types::{Error, Result};

/// The verbs, in the order `--help` lists them.
///
/// A slice, so how many there are is not part of the type: a new verb is
/// not a breaking change (spec 030 D-12).
pub const VERBS: &[&str] = &[
    "serve",
    "preflight",
    "migrate",
    "backup",
    "backup rekey",
    "restore",
    "ledger verify",
    "ledger export",
    "ledger reindex",
    "supervise",
    "first-boot",
    "upgrade-cache",
    "idp registration-token",
    "idp blocks",
    "idp unblock",
    "idp delete-user",
];

/// What argv asked for.
///
/// Non-exhaustive: a spec that adds a verb adds a variant (spec 030 D-12).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Verb {
    /// Print the usage and exit 0.
    Help,
    /// Print the version and exit 0; with `binding`, the binding document
    /// instead (spec 040 B-13).
    Version {
        /// `--binding`.
        binding: bool,
    },
    /// B-2.
    Serve,
    /// B-3.
    Preflight,
    /// B-4; `backup` is `--backup`, `adopt_manifest` is
    /// `--adopt-manifest` (spec 036 B-3).
    Migrate {
        /// Take a backup before applying anything.
        backup: bool,
        /// Adopt the booted manifest: append a transition when it differs
        /// from the chain's current one (spec 036 B-3).
        adopt_manifest: bool,
        /// Print the cross-set plan and apply nothing (spec 046 B-7).
        plan: bool,
    },
    /// B-5; `to` is `--to`, a directory or `s3://bucket/prefix`.
    Backup {
        /// Where the archive goes; the volume's backups directory when
        /// absent.
        to: Option<String>,
    },
    /// Spec 063: move a classic backup key to a post-quantum one in place.
    BackupRekey,
    /// B-6; `key` is `--key`, the backup identity file when the volume has
    /// no key set yet; `adopt` is `--adopt` (spec 036 B-9).
    Restore {
        /// The archive.
        archive: PathBuf,
        /// The identity file.
        key: Option<PathBuf>,
        /// Restore an archive whose chain names a manifest this binary does
        /// not, leaving the transition to the next deploy step (spec 036
        /// B-9).
        adopt: bool,
    },
    /// B-7; `full` is `--full`.
    LedgerVerify {
        /// Fetch every archived segment body too.
        full: bool,
    },
    /// B-7.
    LedgerExport {
        /// Where the JSON lines go.
        path: PathBuf,
    },
    /// Spec 042 B-8, annotated `(042)` in spec 030 B-1 by that spec's D-9.
    ///
    /// The only mutating verb under `ledger`: it writes identity rows
    /// rebuilt from archived bodies, which is why it is a verb of its own
    /// rather than a flag on the read-only `ledger verify` (042 D-1).
    LedgerReindex {
        /// The archive holding the sealed segment bodies.
        archive: PathBuf,
    },
    /// Spec 043 B-4: `upgrade-cache --backup <archive>`, or `--abort`
    /// (B-5a); in spec 030 B-1's argv list since 030 D-11.
    UpgradeCache {
        /// The verified pre-upgrade archive; `None` with `--abort`.
        backup: Option<PathBuf>,
    },
    /// Spec 031.
    Supervise,
    /// Spec 031; `export` is `--export` (spec 032 B-2).
    FirstBoot {
        /// Render a Kubernetes Secret holding a freshly minted key set
        /// instead of writing the volume.
        export: bool,
    },
    /// Spec 060: print the dynamic client registration token to stdout.
    ///
    /// Read-only (B-1) and refused under `open` and `off` (B-2). The token
    /// is valid until the rauthy API key rotates, because it is derived from
    /// that key's secret (052 D-6); after a rotation a client must be given
    /// the new one (B-4).
    IdpRegistrationToken,
    /// Spec 058 B-4: list the addresses rauthy blocks.
    IdpBlocks,
    /// Spec 058 B-4: lift one block. A value that is not an address does not
    /// parse, so it never reaches a request.
    IdpUnblock {
        /// The blocked address.
        ip: IpAddr,
    },
    /// Spec 058 B-4: show one user, and delete it with `--yes`.
    IdpDeleteUser {
        /// rauthy's user id.
        id: String,
        /// `--yes`; without it the user is shown and kept.
        yes: bool,
    },
}

/// The usage text.
#[must_use]
pub fn usage() -> String {
    let mut out = String::from(
        "rahi: one binary, the chassis verbs (spec 030)\n\
         \n\
         usage: rahi <verb> [options]\n\
         \n\
         verbs:\n",
    );
    let lines = [
        (
            "serve",
            "load config, open the store and the chain, boot the kernel, listen",
        ),
        (
            "preflight",
            "check the deployment by name; exit 1 on any failure; never mutates",
        ),
        (
            "migrate [--backup] [--adopt-manifest] [--plan]",
            "apply the cell's migrations on the leader, and adopt its manifest (036)",
        ),
        (
            "backup [--to <dir|s3://bucket/prefix>]",
            "one encrypted archive: both stores, the keys, a manifest",
        ),
        (
            "backup rekey",
            "MUTATES: replace a classic backup key, once, and prove the new one (spec 063)",
        ),
        (
            "restore <archive> [--key <file>] [--adopt]",
            "a cluster reset from one archive; single-shot by marker",
        ),
        (
            "ledger verify [--full]",
            "verify the decision chain at resident depth, or with every segment",
        ),
        (
            "ledger export <path>",
            "write the resident chain as attest-ledger JSON lines",
        ),
        (
            "ledger reindex <archive>",
            "MUTATES: rebuild the lifetime identity index from archived segments",
        ),
        ("supervise", "run rauthy and serve as one unit (spec 031)"),
        (
            "first-boot",
            "generate keys and rauthy's environment once (spec 031)",
        ),
        (
            "upgrade-cache --backup <archive> | --abort",
            "MUTATES: cross the hiqlite 0.15 cache boundary once (spec 043)",
        ),
        (
            "idp registration-token",
            "print the client registration token; valid until the rauthy API key rotates (spec 060)",
        ),
        (
            "idp blocks",
            "list the addresses rauthy blocks, with their expiry (spec 058)",
        ),
        (
            "idp unblock <ip>",
            "MUTATES: lift rauthy's block on one address (spec 058)",
        ),
        (
            "idp delete-user <id> [--yes]",
            "MUTATES with --yes: show one rauthy user, then delete it (spec 058)",
        ),
    ];
    for (verb, what) in lines {
        out.push_str(&format!("  {verb:<44} {what}\n"));
    }
    out.push_str(
        "\n\
         exit codes: 0 ok, 1 failure, 2 stale (behind on migrations), 3 infrastructure\n\
         \n\
         environment: RAHI_PUBLIC_URL is required; RAHI_DATA_DIR, RAHI_LISTEN_ADDR,\n\
         RAHI_HIQLITE_API_ADDR, RAHI_HIQLITE_RAFT_ADDR, RAHI_RAUTHY_ADDR, RAHI_RAUTHY_MODE,\n\
         RAHI_TRUSTED_PROXY_HOPS, RAHI_OTLP_ENDPOINT, RAHI_LEDGER_ARCHIVE_DIR have defaults.\n",
    );
    out
}

/// Parse argv (without the program name).
///
/// # Errors
///
/// [`Error::Validation`] naming what was wrong; the caller prints it with
/// the usage and exits 1.
pub fn parse<I, S>(args: I) -> Result<Verb>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let args: Vec<String> = args.into_iter().map(|s| s.as_ref().to_owned()).collect();
    let mut it = args.iter().map(String::as_str);
    let Some(verb) = it.next() else {
        return Err(Error::Validation("a verb is required".to_owned()));
    };
    let rest: Vec<&str> = it.collect();
    match verb {
        "--help" | "-h" | "help" => Ok(Verb::Help),
        // Spec 040 B-13: `--binding` is the one flag; anything else is
        // ignored, as it was before, so today's invocations print today's line.
        "--version" | "-V" | "version" => Ok(Verb::Version {
            binding: rest.as_slice() == ["--binding"],
        }),
        "serve" => no_options(verb, &rest, Verb::Serve),
        "preflight" => no_options(verb, &rest, Verb::Preflight),
        "supervise" => no_options(verb, &rest, Verb::Supervise),
        "first-boot" => match rest.as_slice() {
            [] => Ok(Verb::FirstBoot { export: false }),
            ["--export"] => Ok(Verb::FirstBoot { export: true }),
            _ => Err(unexpected(verb, &rest)),
        },
        "migrate" => migrate_flags(&rest),
        "backup" => match rest.as_slice() {
            [] => Ok(Verb::Backup { to: None }),
            ["rekey"] => Ok(Verb::BackupRekey),
            ["--to", to] => Ok(Verb::Backup {
                to: Some((*to).to_owned()),
            }),
            _ => Err(unexpected(verb, &rest)),
        },
        "restore" => restore_flags(&rest),
        "upgrade-cache" => match rest.as_slice() {
            ["--backup", archive] => Ok(Verb::UpgradeCache {
                backup: Some(PathBuf::from(archive)),
            }),
            ["--abort"] => Ok(Verb::UpgradeCache { backup: None }),
            _ => Err(Error::Validation(
                "upgrade-cache needs --backup <archive> (a verified pre-upgrade archive) or \
                 --abort"
                    .to_owned(),
            )),
        },
        "ledger" => match rest.as_slice() {
            ["verify"] => Ok(Verb::LedgerVerify { full: false }),
            ["verify", "--full"] => Ok(Verb::LedgerVerify { full: true }),
            ["export", path] => Ok(Verb::LedgerExport {
                path: PathBuf::from(path),
            }),
            ["export"] => Err(Error::Validation("ledger export needs a path".to_owned())),
            ["reindex", archive] => Ok(Verb::LedgerReindex {
                archive: PathBuf::from(archive),
            }),
            ["reindex"] => Err(Error::Validation(
                "ledger reindex needs an archive".to_owned(),
            )),
            [] => Err(Error::Validation(
                "ledger needs a subverb: verify, export or reindex".to_owned(),
            )),
            _ => Err(unexpected("ledger", &rest)),
        },
        "idp" => match rest.as_slice() {
            ["registration-token"] => Ok(Verb::IdpRegistrationToken),
            ["blocks"] => Ok(Verb::IdpBlocks),
            ["unblock", ip] => ip
                .parse()
                .map(|ip| Verb::IdpUnblock { ip })
                .map_err(|_| Error::Validation(format!("{ip:?} is not an IPv4 or IPv6 address"))),
            ["unblock"] => Err(Error::Validation("idp unblock needs an address".to_owned())),
            ["delete-user", flags @ ..] => delete_user_flags(flags),
            [] => Err(Error::Validation(
                "idp needs a subverb: registration-token, blocks, unblock or delete-user"
                    .to_owned(),
            )),
            _ => Err(unexpected("idp", &rest)),
        },
        other => Err(Error::Validation(format!("unknown verb {other:?}"))),
    }
}

/// `migrate [--backup] [--adopt-manifest] [--plan]`, in any order (spec
/// 036 B-3, spec 046 B-7). `--plan` applies nothing, so it takes neither
/// of the others.
fn migrate_flags(rest: &[&str]) -> Result<Verb> {
    let mut backup = false;
    let mut adopt_manifest = false;
    let mut plan = false;
    for arg in rest {
        match *arg {
            "--backup" if !backup => backup = true,
            "--adopt-manifest" if !adopt_manifest => adopt_manifest = true,
            "--plan" if !plan => plan = true,
            _ => return Err(unexpected("migrate", rest)),
        }
    }
    if plan && (backup || adopt_manifest) {
        return Err(Error::Validation(
            "migrate --plan applies nothing, so it takes neither --backup nor --adopt-manifest"
                .to_owned(),
        ));
    }
    Ok(Verb::Migrate {
        backup,
        adopt_manifest,
        plan,
    })
}

/// `restore <archive> [--key <file>] [--adopt]` (spec 036 B-9).
fn restore_flags(rest: &[&str]) -> Result<Verb> {
    let Some((archive, flags)) = rest.split_first() else {
        return Err(Error::Validation("restore needs an archive".to_owned()));
    };
    if archive.starts_with('-') {
        return Err(Error::Validation("restore needs an archive".to_owned()));
    }
    let mut key = None;
    let mut adopt = false;
    let mut flags = flags.iter();
    while let Some(flag) = flags.next() {
        match *flag {
            "--adopt" if !adopt => adopt = true,
            "--key" if key.is_none() => {
                let Some(path) = flags.next() else {
                    return Err(Error::Validation("restore --key needs a file".to_owned()));
                };
                key = Some(PathBuf::from(*path));
            }
            _ => return Err(unexpected("restore", rest)),
        }
    }
    Ok(Verb::Restore {
        archive: PathBuf::from(*archive),
        key,
        adopt,
    })
}

/// `idp delete-user <id> [--yes]`, in either order (spec 058 B-4).
fn delete_user_flags(rest: &[&str]) -> Result<Verb> {
    let (id, yes) = match rest {
        [id] => (*id, false),
        [id, "--yes"] | ["--yes", id] => (*id, true),
        [] => ("", false),
        _ => return Err(unexpected("idp delete-user", rest)),
    };
    if id.is_empty() || id.starts_with("--") {
        return Err(Error::Validation(
            "idp delete-user needs a rauthy user id".to_owned(),
        ));
    }
    rahi_ops::operator_key::check_user_id(id)?;
    Ok(Verb::IdpDeleteUser {
        id: id.to_owned(),
        yes,
    })
}

fn no_options(verb: &str, rest: &[&str], ok: Verb) -> Result<Verb> {
    if rest.is_empty() {
        Ok(ok)
    } else {
        Err(unexpected(verb, rest))
    }
}

fn unexpected(verb: &str, rest: &[&str]) -> Error {
    Error::Validation(format!("{verb} does not take {}", rest.join(" ")))
}
