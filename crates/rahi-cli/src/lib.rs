//! The binary composer of the rahi chassis (spec 030).
//!
//! An app is a [`Cell`]; its `main` is one line:
//!
//! ```no_run
//! # use rahi_cli::EmptyCell;
//! fn main() {
//!     rahi_cli::run(EmptyCell)
//! }
//! ```
//!
//! [`run`] parses argv into a verb ([`verbs`]), builds the runtime, boots
//! as far as the verb needs ([`serve`]), and exits with the code
//! `rahi_types::Error::exit_code` gives the first error: `0` ok, `1`
//! failure, `2` stale, `3` infrastructure (spec 010 B-2). Every cell has
//! the same verbs, and every verb has the same exit codes.

#![forbid(unsafe_code)]

pub mod cell;
pub mod serve;
pub mod service;
pub mod verbs;

use std::collections::BTreeMap;

use rahi_ledger::{Depth, FsArchive, Ledger};
use rahi_ops::backup::Destination;
use rahi_ops::restore::{KeySource, Outcome};
use rahi_types::{EnvReader, Error, Result};

pub use cell::{Cell, EmptyCell, OPERATOR_PREFIX};
pub use rahi_ops::preflight_app::{
    AppCheck, AppEnv, AppOutcome, AppVerdict, PreflightContext, StoreView,
};
pub use serve::{Booted, RauthyMode};
pub use service::{ManagedService, ServiceShutdown};
pub use verbs::{VERBS, Verb, usage};

/// The process environment, as the config reader sees it.
#[must_use]
pub fn process_env() -> BTreeMap<String, String> {
    std::env::vars().collect()
}

/// B-1: parse argv, run the verb for `C`, and exit with its code.
///
/// Never returns; the exit code is the outcome.
pub fn run<C: Cell>(cell: C) -> ! {
    drop(cell);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let env = process_env();
    std::process::exit(run_with::<C>(&args, &env))
}

/// [`run`] without the exit: the code it would have used.
///
/// Prints what the verb prints. A usage error prints the usage to stderr
/// and is exit `1`; any other error prints `error: <kind>: <message>` to
/// stderr and exits with the error's code.
pub fn run_with<C: Cell>(args: &[String], env: &dyn EnvReader) -> i32 {
    let verb = match verbs::parse(args) {
        Ok(verb) => verb,
        Err(err) => {
            eprintln!("error: {err}\n\n{}", usage());
            return err.exit_code();
        }
    };
    match verb {
        Verb::Help => {
            print!("{}", usage());
            return 0;
        }
        Verb::Version { binding: false } => {
            println!("rahi {}", env!("CARGO_PKG_VERSION"));
            return 0;
        }
        Verb::Version { binding: true } => {
            return match serve::version_binding::<C>(env) {
                Ok(text) => {
                    println!("{text}");
                    0
                }
                Err(err) => {
                    eprintln!("error: {err}");
                    err.exit_code()
                }
            };
        }
        // Spec 060 B-1, D-4: read-only, and not an entry point of spec 043
        // B-4a, so it is answered here, before the runtime, the back channel
        // and the gate. B-3: the token goes to stdout and nowhere else.
        Verb::IdpRegistrationToken => {
            return match rahi_ops::registration_token(env) {
                Ok(token) => {
                    println!("{token}");
                    0
                }
                Err(err) => {
                    eprintln!("error: {err}");
                    err.exit_code()
                }
            };
        }
        _ => {}
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            eprintln!("error: io: the runtime cannot be built: {err}");
            return rahi_types::error::EXIT_INFRA;
        }
    };
    match runtime.block_on(dispatch::<C>(verb, env)) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err}");
            err.exit_code()
        }
    }
}

/// Run `verb`; the code is the process exit code, which only `supervise`
/// (spec 031 B-3, the child's code) makes anything but zero on `Ok`.
// Each verb's future is boxed: on hiqlite 0.17 (openraft 0.10) the inlined
// futures nest past rustc's layout query depth in every binary that calls
// `run`, which would push a `recursion_limit` attribute onto each cell.
async fn dispatch<C: Cell>(verb: Verb, env: &dyn EnvReader) -> Result<i32> {
    // Spec 044 B-1, B-2: a remote Rauthy is reached only through the internal
    // Service over TLS verified against the mounted CA, for every verb.
    rahi_idp::back_channel::install_from_env(env)?;
    match verb {
        Verb::Supervise => Box::pin(supervise::<C>(env)).await,
        Verb::FirstBoot { export: true } => {
            // Spec 044: a remote-identity cell also gets Rauthy's own
            // environment, from the same key set.
            let standalone = if RauthyMode::from_env(env)? == RauthyMode::Remote {
                Some(rahi_kernel::Manifest::parse(C::manifest())?)
            } else {
                None
            };
            print!(
                "{}",
                rahi_ops::first_boot::export_with(env, standalone.as_ref())?
            );
            Ok(0)
        }
        Verb::FirstBoot { export: false } => Box::pin(first_boot::<C>(env)).await.map(|()| 0),
        // Spec 058 B-4, D-9: these call a running rauthy and open no store,
        // so they are not entry points of spec 043 B-4a and take no lock.
        verb @ (Verb::IdpBlocks | Verb::IdpUnblock { .. } | Verb::IdpDeleteUser { .. }) => {
            Box::pin(operator(verb, env)).await.map(|()| 0)
        }
        // Spec 053 B-12: the 0.14-to-0.15 crossing opens the node with the
        // running binary, which is now hiqlite 0.17.0, a jump hiqlite
        // forbids. The verb still parses, and answers exit 2.
        Verb::UpgradeCache { .. } => Err(Error::Stale(RETIRED_UPGRADE_CACHE.to_owned())),
        other => Box::pin(verbs_030::<C>(other, env)).await.map(|()| 0),
    }
}

/// Spec 058 B-4: the operator verbs, over rauthy's admin base with the
/// operator token. Reads the key set and writes nothing on the volume.
async fn operator(verb: Verb, env: &dyn EnvReader) -> Result<()> {
    let config = rahi_types::Config::from_env(env)?;
    let operator = rahi_ops::operator_key::Operator::open(
        &rahi_idp::back_channel::base(&config),
        &rahi_ops::KeySet::of(&config),
        &rahi_ops::rauthy_dir(&config),
    )?;
    match verb {
        Verb::IdpBlocks => {
            for block in operator.blocks().await? {
                println!("{} until {}", block.ip, block.expires());
            }
        }
        Verb::IdpUnblock { ip } => {
            operator.unblock(ip).await?;
            println!("idp unblock: rauthy holds no block on {ip}");
        }
        Verb::IdpDeleteUser { id, yes } => {
            let user = operator.user(&id).await?;
            println!("user {} {}", user.id, user.email);
            if !yes {
                return Err(Error::Validation(format!(
                    "{} is not deleted: pass --yes to delete it",
                    user.id
                )));
            }
            operator.delete_user(&id).await?;
            println!("idp delete-user: deleted {}", user.id);
        }
        other => {
            return Err(Error::Validation(format!(
                "{other:?} is not an operator verb"
            )));
        }
    }
    Ok(())
}

/// Spec 031 B-2: mint keys once, or verify them.
async fn first_boot<C: Cell>(env: &dyn EnvReader) -> Result<()> {
    let manifest = rahi_kernel::Manifest::parse(C::manifest())?;
    match rahi_ops::first_boot::run(env, manifest.app.name.as_str()).await? {
        rahi_ops::first_boot::Outcome::Generated(credentials) => {
            println!("{}", rahi_ops::first_boot::announce(&credentials));
        }
        rahi_ops::first_boot::Outcome::Verified { env_rendered } => {
            println!(
                "first-boot: keys present and verified; nothing generated{}",
                if env_rendered {
                    "; rauthy's environment rendered"
                } else {
                    ""
                }
            );
        }
    }
    Ok(())
}

/// What `rahi upgrade-cache` answers since spec 053 B-12 retired it.
pub const RETIRED_UPGRADE_CACHE: &str = "upgrade-cache is retired (spec 053 B-12): it crossed \
    hiqlite 0.14 to 0.15, and this release runs hiqlite 0.17.0, which cannot take that step. \
    The last release that carries it is rahi 0.8.0; run the crossing with that release";

/// Spec 031 B-3: rauthy and serve as one lifetime.
async fn supervise<C: Cell>(env: &dyn EnvReader) -> Result<i32> {
    use rahi_ops::supervise as sup;
    let config = rahi_types::Config::from_env(env)?;
    // Spec 043 B-4a: the cell exclusively and the layout shared, for the
    // supervisor's life, before anything is read or spawned; its in-process
    // `serve` uses this ownership rather than taking its own.
    let gate = rahi_ops::cell_lock::gate(&config, rahi_ops::cell_lock::Entry::Supervise)?;
    // Spec 043 B-10: the supervisor keeps the stop record for the container.
    let recorder = std::sync::Arc::new(rahi_ops::stop::Recorder::begin(&config, "supervise")?);
    eprintln!("supervise: {}", recorder.previous().render());
    serve::remember_previous_stop(recorder.previous());
    let keys = rahi_ops::KeySet::of(&config);
    keys.check()?;
    let manifest = rahi_kernel::Manifest::parse(C::manifest())?;
    let app_name = manifest.app.name.as_str().to_owned();
    let (mut rauthy, supplied) = sup::prepare_rauthy(&config, env)?;
    // Spec 043 B-4 T4: while the transition stands at `floored`, Rauthy is
    // given its consent to move its own cache aside, and only then. The
    // operator's value never reaches it: the gate refused it in this
    // process's environment, and the child's environment is cleared.
    let consent = gate
        .record()
        .is_some_and(|r| r.phase == rahi_ops::upgrade::Phase::Floored);
    if consent {
        rauthy.env(rahi_ops::cell_lock::ENV_CACHE_LEGACY_MOVE_ASIDE, "true");
    }
    // Spec 038 B-4 and D-11: rauthy takes the refresh token lifetime as a
    // number of hours in its own configuration rather than as a client
    // field, so the manifest's value is applied to the child at every start.
    sup::apply_device_grant_lifetime(&mut rauthy, &manifest);
    // Spec 052 B-1 to B-4: whether a client may register itself, and what
    // one that did can obtain, derived from `RAHI_IDP_REGISTRATION` and the
    // manifest and applied to the child at every start.
    sup::apply_dynamic_clients(
        &mut rauthy,
        &rahi_ops::rauthy_env::dynamic_clients(&config, env, &manifest, &keys.rauthy_secrets()?)?,
    );
    let api = rahi_ops::rauthy_api::RauthyApi::new(
        rahi_idp::back_channel::base(&config),
        keys.admin_token()?,
    )?;
    let ready = async {
        sup::wait_healthy(&api, sup::HEALTH_BUDGET).await?;
        // Spec 037 B-3 and B-1, in that order: a restored rauthy has just
        // come up on the snapshot this start handed it, and the backup
        // admin the verb logs in as must exist before anything asks for a
        // backup.
        let steps = sup::ready_after_health(&config, &keys, &api, supplied.as_ref()).await?;
        if consent
            && rahi_ops::upgrade::complete(
                &config,
                &[rahi_ops::upgrade::Phase::Floored],
                rahi_ops::upgrade::Phase::RauthyDone,
            )?
        {
            println!(
                "supervise: rauthy moved its cache under consent; the transition is rauthy-done"
            );
        }
        let custodied = match sup::custody_client(&config, &keys, &manifest).await {
            // Spec 043 D-24: a key rendered before 038 widened its access
            // keeps the old access, because rauthy applies it only when it
            // initializes; the backup admin re-applies the rendered access
            // once and the custody step runs again.
            Err(Error::Unauthorized(why)) => {
                eprintln!(
                    "supervise: {why}; re-applying the rendered API key access through the \
                     backup admin"
                );
                sup::reapply_rendered_key_access(&api, &keys).await?;
                sup::custody_client(&config, &keys, &manifest).await?
            }
            other => other?,
        };
        // Spec 058 B-3: the operator's own key, reported and never fatal.
        let operator_key = sup::ensure_operator_key(&config, &keys, &api)
            .await
            .unwrap_or_else(|warning| {
                eprintln!("supervise: warning: {warning}");
                ""
            });
        let mut said = steps.render();
        let native = custodied.render();
        if !native.is_empty() {
            if !said.is_empty() {
                said.push_str("; ");
            }
            said.push_str(&native);
        }
        if !operator_key.is_empty() {
            if !said.is_empty() {
                said.push_str("; ");
            }
            said.push_str(operator_key);
        }
        println!(
            "supervise: rauthy is healthy at {}, client {app_name} custodied{}{said}",
            api.base(),
            if said.is_empty() { "" } else { "; " }
        );
        Ok(())
    };
    let shutdown = {
        let recorder = recorder.clone();
        async move {
            sup::shutdown_signal().await;
            recorder.received();
        }
    };
    let supervised = sup::supervise_observed(
        rauthy,
        ready,
        |stop| async {
            let served =
                serve::serve_observed::<C>(env, serve::ServeGate::Supervisor(&gate), None, async {
                    let _ = stop.await;
                })
                .await;
            (served.result, served.observed)
        },
        shutdown,
        sup::Graces {
            term: sup::TERM_GRACE,
            serve: sup::SERVE_GRACE,
            shutdown_term: sup::SHUTDOWN_TERM_GRACE,
        },
    )
    .await;
    let exit = supervised.exit;
    // Spec 043 B-10: the outcome and every phase, then the exit status that
    // carries it (FR-009).
    if let Err(err) = recorder.finish(&supervised.observed, exit.code) {
        eprintln!("supervise: the stop outcome cannot be recorded: {err}");
    }
    println!(
        "supervise: exiting {} ({:?}); stop {}",
        exit.code,
        exit.reason,
        supervised.observed.render()
    );
    Ok(exit.code)
}

/// Run a verb's `work` on its node (spec 048 B-7): a SIGTERM or SIGINT, armed
/// in `stopping` before the node was opened, leaves `work` its grace and then
/// abandons it, and the node is shut down on every way out.
///
/// After a stop the shutdown is waited for until the store has closed (spec
/// 048 D-10): SQLite finishes a statement it has begun, and a verb that gives
/// up before it has ends with the unclean-stop marker on disk. Whoever asked
/// for the stop decides how long that may take.
///
/// The answer is the verb's own result. A shutdown that did not confirm is
/// said on stderr: the verb's work is done and committed, and B-10's outcome
/// and exit status belong to the long-running entry points (spec 043
/// FR-009), not to a verb that finished.
async fn on_node(
    booted: &Booted,
    stopping: &rahi_store::Stopping,
    work: impl std::future::Future<Output = Result<()>>,
) -> Result<()> {
    let result = stopping.bounded(work).await;
    let closing = std::time::Instant::now();
    loop {
        match booted.shutdown().await {
            Err(err) if rahi_store::is_timeout(&err) && stopping.is_requested() => eprintln!(
                "stop: the store is still closing after {} s; a statement it has begun cannot be \
                 interrupted, so this waits for it. A kill now leaves the unclean-stop marker and \
                 the next start refuses (spec 048 B-8)",
                closing.elapsed().as_secs()
            ),
            Err(err) => {
                eprintln!("warning: the store's shutdown did not confirm: {err}");
                return result;
            }
            Ok(()) => return result,
        }
    }
}

/// The verbs of spec 030.
async fn verbs_030<C: Cell>(verb: Verb, env: &dyn EnvReader) -> Result<()> {
    match verb {
        Verb::Help
        | Verb::Version { .. }
        | Verb::Supervise
        | Verb::FirstBoot { .. }
        | Verb::UpgradeCache { .. }
        | Verb::IdpRegistrationToken
        | Verb::IdpBlocks
        | Verb::IdpUnblock { .. }
        | Verb::IdpDeleteUser { .. } => Ok(()),
        Verb::Serve => serve::serve::<C>(env).await,
        Verb::Preflight => {
            // Spec 048 B-7: preflight holds the node for a bounded set of
            // checks, so a stop is held until it has shut the node down and
            // the process ends right after, rather than ending it mid-check.
            let _held = rahi_store::stop_on_signal()?;
            let report =
                rahi_ops::preflight::run_with_checks(env, C::manifest(), C::preflight_checks())
                    .await;
            println!("{report}");
            if let Some(said) = report.refused {
                // Spec 053 B-10: a refused volume is exit 2 from every verb.
                return Err(Error::Stale(said));
            }
            if report.passed() {
                Ok(())
            } else {
                Err(Error::Validation("preflight failed".to_owned()))
            }
        }
        Verb::Migrate {
            backup,
            adopt_manifest,
            plan,
        } => {
            let stopping = rahi_store::stop_on_signal()?;
            let booted = Booted::open_or_attach::<C>(env).await?;
            let work = async {
                if plan {
                    rahi_ops::migrate::plan_sets(
                        &booted.store,
                        C::migrations(),
                        &C::migration_sets(),
                    )
                    .await
                    .map(|steps| println!("{}", rahi_ops::migrate::render_plan(&steps)))
                } else {
                    migrate::<C>(&booted, backup, adopt_manifest, env).await
                }
            };
            on_node(&booted, &stopping, work).await
        }
        Verb::Backup { to } => {
            // Spec 048 B-5: everything that can refuse is read before the
            // node opens; a `?` after it would end the verb with the node up.
            let to = to.as_deref().map(Destination::parse).transpose()?;
            if let Some(to) = &to {
                rahi_ops::backup_egress::destination_host(to, env)?;
            }
            let stopping = rahi_store::stop_on_signal()?;
            let booted = Booted::open_or_attach::<C>(env).await?;
            let to = to.unwrap_or_else(|| Destination::default_for(&booted.config));
            on_node(&booted, &stopping, backup(&booted, &to, env)).await
        }
        Verb::BackupRekey => {
            let config = rahi_types::Config::from_env(env)?;
            // Spec 063 B-7: a cell whose `backup.key` is missing opens no
            // store, so the key files are judged first, under the gate every
            // verb passes; the store then opens through its own.
            let rekey = {
                let entry = rahi_ops::cell_lock::Entry::Store { may_attach: true };
                let _gate = rahi_ops::cell_lock::gate(&config, entry)?;
                rahi_ops::rekey::prepare(&config, &rahi_ops::KeySet::of(&config))?
            };
            let stopping = rahi_store::stop_on_signal()?;
            let booted = Booted::open_or_attach::<C>(env).await?;
            on_node(&booted, &stopping, backup_rekey(&booted, rekey, env)).await
        }
        Verb::Restore {
            archive,
            key,
            adopt,
        } => {
            let config = rahi_types::Config::from_env(env)?;
            let source = key.map_or(KeySource::KeySet, KeySource::File);
            // Spec 036 B-9: the running cell's manifest and migrations are
            // what the archive is checked against, and the check happens
            // inside `run`, before it writes anything.
            let manifest = rahi_kernel::Manifest::parse(C::manifest())?;
            let hash = manifest.hash()?.to_string();
            let cell = rahi_ops::restore::Compatibility {
                manifest_hash: &hash,
                migrations: C::migrations(),
                adopt,
            };
            let sets = C::migration_sets();
            match rahi_ops::restore::run_sets(&config, &archive, &source, &cell, &sets).await? {
                Outcome::Restored(marker, evidence) => {
                    println!(
                        "restore: applied {} ({} parts); rauthy's snapshot is at {}; marker written to {}",
                        marker.archive,
                        marker.manifest.parts.len(),
                        marker.rauthy_snapshot,
                        rahi_ops::restore_marker(&config).display()
                    );
                    // Spec 036 D-12: a restore that happened was judged, so
                    // this names the evidence rather than reporting an
                    // unchecked one.
                    println!(
                        "restore: schema compatibility was established from {}",
                        evidence.describe()
                    );
                    if marker.manifest.manifest_hash != hash {
                        println!(
                            "restore: the restored chain names manifest {}, this binary's is {}; \
                             run: rahi migrate --adopt-manifest",
                            marker.manifest.manifest_hash, hash
                        );
                    }
                }
                Outcome::AlreadyRestored(marker) => {
                    println!(
                        "restore: {} was already applied at {}; nothing to do",
                        marker.archive,
                        rahi_ops::utc_stamp(marker.restored)
                    );
                }
            }
            Ok(())
        }
        Verb::LedgerVerify { full } => {
            let stopping = rahi_store::stop_on_signal()?;
            // Spec 041 B-14: beside a running replica, attached to its node or
            // as a store client, as `migrate` and `backup` open it.
            let booted = Booted::open_or_attach::<C>(env).await?;
            on_node(&booted, &stopping, ledger_verify(&booted, full, env)).await
        }
        Verb::LedgerReindex { archive } => {
            let stopping = rahi_store::stop_on_signal()?;
            let booted = Booted::open::<C>(env).await?;
            on_node(&booted, &stopping, ledger_reindex(&booted, &archive)).await
        }
        Verb::LedgerExport { path } => {
            let stopping = rahi_store::stop_on_signal()?;
            // Spec 041 B-14, as `ledger verify`.
            let booted = Booted::open_or_attach::<C>(env).await?;
            let work = async {
                // Spec 042 B-10 and B-15: export works on an uncovered
                // chain, because an operator diagnosing that state needs it
                // most, and it prints the uncovered count so no reader
                // mistakes the output for a proof about a chain that has
                // none.
                let ledger = ledger_for_repair(&booted).await?;
                let coverage = ledger.coverage().await?;
                let jsonl = ledger.export_jsonl().await?;
                let segments = ledger.segments().await?;
                let document = export_coverage(&ledger, &jsonl, &segments).await?;
                let mut out = jsonl;
                for segment in &segments {
                    let line = serde_json::to_string(segment).map_err(|err| {
                        Error::Io(format!("a segment reference cannot be serialised: {err}"))
                    })?;
                    out.push_str(&line);
                    out.push('\n');
                }
                std::fs::write(&path, out).map_err(|err| {
                    Error::Io(format!("{} cannot be written: {err}", path.display()))
                })?;
                // Spec 041 B-13: what the export covers, beside it. The JSONL
                // bytes above are unchanged.
                let coverage_path = coverage_path(&path);
                std::fs::write(&coverage_path, document).map_err(|err| {
                    Error::Io(format!(
                        "{} cannot be written: {err}",
                        coverage_path.display()
                    ))
                })?;
                println!(
                    "ledger export: {} resident record(s) and {} segment reference(s) to {}",
                    ledger.count().await?,
                    segments.len(),
                    path.display()
                );
                println!(
                    "ledger export: {} sealed segment(s) and {} resident record(s) are not \
                     accounted for in the lifetime identity index",
                    coverage.uncovered().len(),
                    coverage.unstamped_resident()
                );
                Ok(())
            };
            on_node(&booted, &stopping, work).await
        }
    }
}

async fn migrate<C: Cell>(
    booted: &Booted,
    with_backup: bool,
    adopt_manifest: bool,
    env: &dyn EnvReader,
) -> Result<()> {
    if with_backup {
        backup(booted, &Destination::default_for(&booted.config), env).await?;
    }
    let sets = C::migration_sets();
    if !adopt_manifest && !sets.is_empty() {
        let report = rahi_ops::migrate::run_sets(&booted.store, C::migrations(), &sets).await?;
        println!("{}", rahi_ops::migrate::render_sets(&report));
        return Ok(());
    }
    if !adopt_manifest {
        let report = rahi_ops::migrate::run(&booted.store, C::migrations()).await?;
        println!("{}", rahi_ops::migrate::render(&report));
        return Ok(());
    }
    // Spec 036 B-3: a follower refuses as `migrate` does, and it refuses
    // before the chain is opened, so a follower's deploy step writes nothing
    // at all rather than creating the chain's schema on its way to exit 2.
    rahi_ops::migrate::refuse_follower(&booted.store).await?;
    // Spec 041 B-3: the epoch's inputs are refused before anything moves.
    rahi_ops::migrate::check_epoch_inputs(env)?;
    // One deploy step moves the schema and the ceiling together. The chain is
    // opened here because the adoption reads the manifest it currently names
    // and appends to it; opening it verifies it first, as every other verb
    // that touches the chain does.
    let ledger = booted.ledger().await?;
    if !sets.is_empty() {
        let (report, adoption) = rahi_ops::migrate::adopt_sets(
            &booted.store,
            &ledger,
            &booted.manifest,
            C::migrations(),
            &sets,
        )
        .await?;
        println!("{}", rahi_ops::migrate::render_sets(&report));
        println!("{}", rahi_ops::migrate::render_adoption(&adoption));
        let schema_version = report
            .current
            .get(rahi_store::APP_SET)
            .copied()
            .unwrap_or(rahi_store::migrate::BASELINE_VERSION);
        return record_epoch::<C>(booted, &ledger, &adoption, schema_version, env).await;
    }
    let (report, adoption) =
        rahi_ops::migrate::adopt(&booted.store, &ledger, &booted.manifest, C::migrations()).await?;
    println!("{}", rahi_ops::migrate::render(&report));
    println!("{}", rahi_ops::migrate::render_adoption(&adoption));
    record_epoch::<C>(booted, &ledger, &adoption, report.current, env).await
}

/// Spec 041 B-5: the deploy step's epoch, after its migrations and any
/// transition.
async fn record_epoch<C: Cell>(
    booted: &Booted,
    ledger: &Ledger,
    adoption: &rahi_ops::migrate::Adoption,
    schema_version: u32,
    env: &dyn EnvReader,
) -> Result<()> {
    let outcome = rahi_ops::migrate::record_epoch(
        ledger,
        &rahi_ops::migrate::EpochStep {
            env,
            config: &booted.config,
            app_revision: C::app_revision(),
            transition: adoption.appended.clone(),
            schema_version,
        },
    )
    .await?;
    println!("{}", rahi_ops::migrate::render_epoch(&outcome));
    Ok(())
}

async fn backup(booted: &Booted, to: &Destination, env: &dyn EnvReader) -> Result<()> {
    let rauthy = backup_rauthy(booted)?;
    let ledger = booted.ledger().await?;
    // Spec 072 B-1: a bucket's host is asked of the manifest's ceiling before
    // either snapshot. A directory asks nothing.
    rahi_ops::backup_egress::authorize(
        &booted.manifest,
        &booted.store,
        &ledger,
        to,
        env,
        rahi_ops::backup_egress::LEDGER_WAIT,
    )
    .await?;
    let (current, epoch) = backup_chain(&ledger).await?;
    let outcome = rahi_ops::backup::run_at_epoch(
        &booted.store,
        &rauthy,
        &booted.keys,
        &current,
        Some(epoch),
        to,
        env,
    )
    .await?;
    print_backup(&outcome);
    Ok(())
}

/// `backup rekey` (spec 063): switch the key, prove it, and say what the
/// operator must do with the classic one.
async fn backup_rekey(
    booted: &Booted,
    rekey: rahi_ops::rekey::Rekey,
    env: &dyn EnvReader,
) -> Result<()> {
    let rauthy = backup_rauthy(booted)?;
    let (current, epoch) = backup_chain(&booted.ledger().await?).await?;
    let dir = rahi_ops::backups_dir(&booted.config);
    let outcome = rekey
        .run(&booted.store, &rauthy, &current, Some(epoch), &dir, env)
        .await?;
    print_backup(&outcome);
    println!("backup rekey: done; the archive above was opened with the new key");
    println!("backup rekey: {}", rahi_ops::rekey::AFTER_REKEY);
    Ok(())
}

/// The rauthy client every backup of a booted cell uses. It contacts nothing.
fn backup_rauthy(booted: &Booted) -> Result<rahi_ops::rauthy_api::RauthyApi> {
    // The API key cannot take rauthy's backup; the dedicated backup admin's
    // passkey can (spec 037 B-1). A key set minted before spec 037 holds
    // none, and the verb says so by name rather than failing on a 401.
    Ok(rahi_ops::rauthy_api::RauthyApi::new(
        rahi_idp::back_channel::base(&booted.config),
        booted.keys.admin_token()?,
    )?
    .with_passkey(booted.keys.backup_passkey()?))
}

/// What every backup records of the chain: its current manifest and the epoch.
async fn backup_chain(ledger: &Ledger) -> Result<(String, rahi_ops::archive::ArchiveEpoch)> {
    // Spec 036 B-9: the archive records the chain's *current* manifest, which
    // is what a restore has to be checked against. On an adopted cell that is
    // the booted manifest; on one whose deploy step has not run it is not,
    // and recording the booted hash there would make a restore check itself
    // against a ceiling the chain never named.
    let current = ledger.current_manifest().await?;
    // Spec 041 B-11: and the epoch it is taken under.
    let epoch = ledger.current_epoch().await?;
    Ok((
        current.to_string(),
        rahi_ops::archive::ArchiveEpoch {
            number: epoch.number,
            hash: epoch.hash.to_string(),
        },
    ))
}

fn print_backup(outcome: &rahi_ops::backup::Outcome) {
    println!(
        "backup: {} ({} bytes, {} parts) at {}",
        outcome.name,
        outcome.bytes,
        outcome.manifest.parts.len(),
        outcome.location
    );
}

/// `<path>.coverage.json` beside an export at `path` (spec 041 B-13).
#[must_use]
pub fn coverage_path(path: &std::path::Path) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".coverage.json");
    std::path::PathBuf::from(name)
}

/// The coverage document `ledger export` writes beside its JSONL (spec 041
/// B-13): the depth exported, the resident range, the sealed segments it
/// references and does not include, the verifying key, the current epoch,
/// and the gaps that stand however complete the export is.
async fn export_coverage(
    ledger: &Ledger,
    jsonl: &str,
    segments: &[rahi_ledger::SegmentHeader],
) -> Result<Vec<u8>> {
    // Everything below is derived from what was exported, not re-read: a
    // replica appending beside a live export must not make the document
    // describe a different chain from the file it sits beside.
    let records = jsonl
        .lines()
        .map(|line| rahi_ledger::SignedRecord::from_bytes(line.as_bytes()))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let root = match records.first() {
        Some(first) => first.prev_hash()?,
        None => ledger.resident_root().await?,
    };
    let chain = match records.first() {
        Some(first) if first.record.id.starts_with("genesis:") => Ok(first.hash()?),
        _ => ledger.genesis_record_hash().await,
    };
    let epoch = chain.and_then(|chain| {
        let before = segments
            .iter()
            .rev()
            .find_map(|header| header.current_epoch.clone())
            .unwrap_or_else(|| rahi_ledger::EpochTail::genesis(chain.clone()));
        rahi_ledger::EpochTail::after(&records, before).map(|tail| tail.reference(&chain))
    });
    let epoch = match epoch {
        Ok(reference) => reference,
        // An uncovered chain may not name its genesis yet (spec 042); the
        // export still runs, and says the epoch is unread rather than 0.
        Err(err) => serde_json::json!({ "unread": err.message() }),
    };
    let document = serde_json::json!({
        "depth": "resident",
        "resident": {
            "count": records.len(),
            "root": root.as_str(),
            "first_id": records.first().map(|r| r.record.id.clone()),
            "last_id": records.last().map(|r| r.record.id.clone()),
        },
        "sealed_not_included": segments.iter().map(rahi_ledger::SegmentHeader::key).collect::<Vec<_>>(),
        "verifying_key": ledger.verifier().public_key(),
        "current_epoch": epoch,
        "gaps": [
            "allows are never recorded (spec 015 D-5)",
            "a denial is lost when the queue is full, the append fails, the drain bound expires, or \
             the process is killed without a stop signal (spec 035 B-4); the first three are \
             counted per process on /metrics and are not in this export",
        ],
    });
    serde_json::to_vec_pretty(&document)
        .map_err(|err| Error::Io(format!("the export coverage cannot be serialised: {err}")))
}

/// The chain, opened without spec 042 B-10's coverage gate and unable to
/// append (042 B-15).
///
/// The three verbs that construct one are `ledger verify`, `ledger export`
/// and `ledger reindex`, and nothing else in this binary does: `serve` has
/// no argument, flag or environment variable that reaches it, and the type
/// makes the refusal to append a property of the handle rather than a check
/// someone can forget.
async fn ledger_for_repair(booted: &Booted) -> Result<Ledger> {
    Ledger::open_for_repair(
        booted.store.handle(),
        booted.keys.ledger_signer()?,
        booted.hash.clone(),
    )
    .await
}

async fn ledger_verify(booted: &Booted, full: bool, env: &dyn EnvReader) -> Result<()> {
    // Spec 042 B-10: `ledger verify` works on an uncovered chain and prints
    // the uncovered count, because an operator diagnosing the refusal needs
    // the diagnostic that names it.
    let ledger = ledger_for_repair(booted).await?;
    let depth = if full { "full" } else { "resident" };
    if full {
        let archive = booted.ledger_archive(env)?;
        ledger.verify_chain(Depth::Full(&archive)).await?;
    } else {
        ledger.verify_chain(Depth::Resident).await?;
    }
    println!(
        "ledger verify: ok at {depth} depth; {} resident record(s), {} sealed segment(s), head {}",
        ledger.count().await?,
        ledger.segment_count().await?,
        ledger.head().await?
    );
    // Spec 042 B-7: all four numbers at both depths, and nothing consults
    // the archive to compute any of them. The two totals are lifetime
    // aggregates, which is why only this verb and `preflight` pay for them.
    let coverage = ledger.coverage().await?;
    let totals = ledger.identity_totals().await?;
    println!(
        "ledger verify: identity coverage: {} uncovered segment(s), {} unstamped resident \
         record(s), {} identity row(s), {} collision(s)",
        coverage.uncovered().len(),
        coverage.unstamped_resident(),
        totals.identity_rows,
        totals.collisions
    );
    if !coverage.is_complete() {
        println!("ledger verify: {}", coverage.why());
    }
    if totals.collisions > 0 {
        // Spec 042 B-12: history spent an id more than once. The evidence is
        // kept, nothing chooses between the copies, and the verb does not
        // report success over a chain that contradicts itself.
        return Err(Error::Conflict(format!(
            "the chain records {} copy(ies) of an id history spent more than once; every \
             affected id answers Ambiguous and refuses its own appends, and resolving which \
             copy is the real decision is not the chain's question",
            totals.collisions
        )));
    }
    Ok(())
}

/// Spec 042 B-8: rebuild the accounting of every uncovered segment from the
/// archive, and never report a repair the archive did not support.
async fn ledger_reindex(booted: &Booted, archive: &std::path::Path) -> Result<()> {
    let ledger = ledger_for_repair(booted).await?;
    let archive = FsArchive::open(archive)?;
    let report = ledger.reindex(&archive).await?;
    println!("{}", report.render());
    // The verdict this node carries is recomputed through the leader only
    // here, because this is the one place that has just repaired what made
    // it incomplete (B-11).
    let coverage = ledger.recheck_coverage().await?;
    println!(
        "ledger reindex: {} sealed segment(s) and {} resident record(s) remain unaccounted for",
        coverage.uncovered().len(),
        coverage.unstamped_resident()
    );
    report.outcome()?;
    if !coverage.is_complete() {
        return Err(Error::Stale(coverage.why()));
    }
    Ok(())
}
