//! The egress question a bucket backup asks first (spec 072).
//!
//! `rahi backup --to s3://` contacts a host of the operator's choosing, so it
//! asks the manifest's ceiling for that host as any service of the cell does,
//! and before it takes a snapshot. The host asked about is the host the S3
//! client dials: [`host_for`] parses the address the client itself builds.

use std::time::Duration;

use rahi_kernel::{
    CapabilityKind, DecisionId, Egress, Governed, Kernel, KernelOptions, Manifest, Request,
    ServiceName,
};
use rahi_ledger::{Ledger, Presence};
use rahi_store::Store;
use rahi_types::{EnvReader, Error, Result, Sub};
use reqwest::Url;

use crate::backup::{Destination, ENV_S3_ENDPOINT, ENV_S3_PATH_STYLE, s3_config, s3_path_style};
use crate::preflight::Verdict;

/// The service a manifest grants a bucket backup's egress to (B-3).
pub const SERVICE: &str = "rahi-backup";

/// The actor a refused bucket backup is recorded under (B-3).
pub const ACTOR: &str = "system:backup";

/// How long the verb waits for a refusal to reach the ledger (B-4).
pub const LEDGER_WAIT: Duration = Duration::from_secs(10);

/// Added to the replica's node id for the verb's own kernel (D-2).
///
/// A decision id names the chain head its kernel booted on, the node and a
/// counter. The verb runs beside the replica's `serve`, often on the same
/// head, so under the replica's own node id both would mint the same first
/// id and the chain would keep only one of the two refusals.
pub const NODE_OFFSET: u64 = 1_000_000;

/// The host the S3 client contacts for `bucket` at `endpoint` (B-2), without
/// the port and, for an IPv6 address, without the brackets.
///
/// # Errors
///
/// [`Error::Config`] when the endpoint is not an `http` or `https` URL, or
/// when a bucket name cannot be put in front of it, as with an IP address.
pub fn host_for(bucket: &str, endpoint: &str, path_style: bool) -> Result<String> {
    let bad = |why: String| Error::Config(format!("{ENV_S3_ENDPOINT} {endpoint:?} {why}"));
    let url = Url::parse(endpoint).map_err(|err| bad(format!("is not a URL: {err}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(bad("is not an http or https URL".to_owned()));
    }
    let host = url
        .host_str()
        .ok_or_else(|| bad("names no host".to_owned()))?;
    if path_style {
        return Ok(bare(host));
    }
    // The client writes `<scheme>://<bucket>.<host>` and parses that text, so
    // the same text is parsed here: whatever a bucket's name does to the
    // address, the answer is the host that is dialed.
    let dialed = format!("{}://{bucket}.{host}", url.scheme());
    Url::parse(&dialed)
        .ok()
        .and_then(|url| url.host_str().map(bare))
        .ok_or_else(|| {
            bad(format!(
                "cannot carry the bucket {bucket:?} in its host name; an IP address needs \
                 {ENV_S3_PATH_STYLE}=true"
            ))
        })
}

fn bare(host: &str) -> String {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned()
}

/// The host `to` is uploaded to, or `None` for a directory. Reads every
/// setting the upload needs, so a missing one is reported before any work.
///
/// # Errors
///
/// [`Error::Config`] when a setting is missing, or as [`host_for`].
pub fn destination_host(to: &Destination, env: &dyn EnvReader) -> Result<Option<String>> {
    match to {
        Destination::Dir(_) => Ok(None),
        Destination::S3 { bucket, .. } => {
            let cfg = s3_config(bucket, env)?;
            host_for(bucket, &cfg.endpoint, cfg.path_style).map(Some)
        }
    }
}

/// Ask the manifest's ceiling for the host `to` is uploaded to (B-1). A
/// directory asks nothing.
///
/// A refusal is in the ledger when this returns, or the error says that it
/// is not: `within` bounds the wait (B-4).
///
/// # Errors
///
/// [`Error::Denied`] when no grant covers the host, led by the decision's
/// id; [`Error::Stale`] when the chain's current manifest is not `manifest`
/// (B-5); otherwise as [`destination_host`] and [`Kernel::boot`].
pub async fn authorize(
    manifest: &Manifest,
    store: &Store,
    ledger: &Ledger,
    to: &Destination,
    env: &dyn EnvReader,
    within: Duration,
) -> Result<()> {
    let Some(host) = destination_host(to, env)? else {
        return Ok(());
    };
    let kernel = Kernel::boot_with(
        manifest.clone(),
        store.handle(),
        ledger.clone(),
        KernelOptions {
            node_id: store.config().node_id.saturating_add(NODE_OFFSET),
            ..KernelOptions::default()
        },
    )
    .await?;
    let said = match ask(&kernel, &host).await {
        Err(Error::Denied(said)) => said,
        other => return other,
    };
    let written = kernel.drain(within).await.is_complete() && recorded(ledger, &said, &host).await;
    Err(Error::Denied(refusal(&said, &host, written, within)))
}

/// One question, on the one path that records a refusal.
async fn ask(kernel: &Kernel, host: &str) -> Result<()> {
    let actor = Sub::new(ACTOR);
    let service = ServiceName::parse(SERVICE)?;
    if kernel.manifest().services.contains_key(&service) {
        return Governed::new(kernel, SERVICE, CapabilityKind::HttpEgress, host, Egress)?
            .permit(&actor, host)
            .await
            .map(|_| ());
    }
    // A facade cannot be built for a service the manifest does not declare,
    // and that failure is not recorded. The kernel is asked the question the
    // facade would have asked, so the refusal is a decision like any other
    // (D-3).
    let request =
        Request::new(service, CapabilityKind::HttpEgress, host.to_owned(), actor).with_host(host);
    kernel.admit(&request).await
}

/// Whether the refusal `said` names is in the chain under its own host. The
/// appender reports a failed append and goes on, so its being done is not
/// proof; and two refusals minted on one head share an id, of which the
/// chain keeps one.
async fn recorded(ledger: &Ledger, said: &str, host: &str) -> bool {
    let Some(id) = decision_id(said) else {
        return false;
    };
    if matches!(ledger.lookup(&id).await, Ok(Presence::Sealed { .. })) {
        return true;
    }
    ledger.records().await.is_ok_and(|records| {
        records.iter().any(|signed| {
            signed.record.id == id.as_str()
                && signed
                    .record
                    .payload
                    .pointer("/payload/host")
                    .and_then(|asked| asked.as_str())
                    == Some(host)
        })
    })
}

/// The id a denial's message starts with: `<id>: <reason>`.
fn decision_id(said: &str) -> Option<DecisionId> {
    said.split_once(": ").map(|(id, _)| DecisionId::new(id))
}

fn refusal(said: &str, host: &str, written: bool, within: Duration) -> String {
    let ledger = if written {
        "The refusal is in the ledger under that id."
    } else {
        "The refusal could NOT be confirmed in the ledger"
    };
    let bound = if written {
        String::new()
    } else {
        format!(" within {} s.", within.as_secs())
    };
    format!(
        "{said}\nThe manifest does not let the service {SERVICE} send a backup to {host}. No \
         snapshot was taken, and neither rauthy nor the bucket was contacted. {ledger}{bound}\n\
         To allow it, add this to the manifest, then run: rahi migrate --adopt-manifest\n\n{}",
        grant(host)
    )
}

/// The manifest lines that grant `host` to a bucket backup (B-3).
#[must_use]
pub fn grant(host: &str) -> String {
    format!(
        "[resources]\negress = [\"{host}\"]\n\n[[capabilities]]\nid = \"backup-egress\"\n\
         kind = \"http.egress\"\nresource = \"{host}\"\n\n[services.{SERVICE}]\n\
         capabilities = [\"backup-egress\"]\n"
    )
}

/// Preflight's `backup_egress` check (B-6): whether a bucket backup would be
/// let out. It never fails a deployment, because a cell that uploads nothing
/// needs no grant.
pub(crate) fn preflight(manifest: &Manifest, env: &dyn EnvReader) -> Verdict {
    let Some(endpoint) = env.get(ENV_S3_ENDPOINT).filter(|v| !v.is_empty()) else {
        return Verdict::Pass(format!(
            "{ENV_S3_ENDPOINT} is not set, so no bucket is asked about"
        ));
    };
    let path_style = s3_path_style(env);
    // Without path-style addressing the bucket is part of the host, and only
    // `--to` names it. A placeholder shows whether a bucket fits at all.
    let host = match host_for("bucket", &endpoint, path_style) {
        Ok(host) => host,
        Err(err) => return Verdict::Warn(err.message().to_owned()),
    };
    let granted: Vec<String> = ServiceName::parse(SERVICE)
        .ok()
        .and_then(|service| manifest.granted(&service))
        .unwrap_or_default()
        .into_iter()
        .filter(|cap| cap.kind == CapabilityKind::HttpEgress)
        .filter(|cap| {
            cap.covers(CapabilityKind::HttpEgress, &host)
                || (!path_style
                    && host
                        .strip_prefix("bucket")
                        .is_some_and(|under| cap.resource.as_str().ends_with(under)))
        })
        .map(|cap| cap.resource.to_string())
        .collect();
    let asked = if path_style {
        host
    } else {
        host.replacen("bucket", "<bucket>", 1)
    };
    if granted.is_empty() {
        Verdict::Warn(format!(
            "the manifest does not let the service {SERVICE} reach {asked}; `rahi backup --to \
             s3://` will be refused (spec 072)"
        ))
    } else {
        Verdict::Pass(format!(
            "a bucket backup asks for {asked}; {SERVICE} is granted {}",
            granted.join(", ")
        ))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn path_style_asks_for_the_endpoint_and_the_port_is_left_out() {
        for (endpoint, host) in [
            (
                "https://fsn1.your-objectstorage.com",
                "fsn1.your-objectstorage.com",
            ),
            ("https://S3.Example.COM:9000/base", "s3.example.com"),
            ("http://10.0.0.7:9000", "10.0.0.7"),
            ("http://[fd00::7]:9000", "fd00::7"),
        ] {
            assert_eq!(host_for("cell", endpoint, true).unwrap(), host);
        }
    }

    #[test]
    fn without_path_style_the_bucket_is_part_of_the_host() {
        assert_eq!(
            host_for("cell", "https://s3.example.com:9000", false).unwrap(),
            "cell.s3.example.com"
        );
        for endpoint in ["http://10.0.0.7:9000", "http://[fd00::7]:9000"] {
            let err = host_for("cell", endpoint, false).unwrap_err();
            assert!(err.message().contains(ENV_S3_PATH_STYLE), "{err}");
        }
    }

    /// The client parses the address it writes, so a bucket name that moves
    /// the host moves the question with it.
    #[test]
    fn a_bucket_name_cannot_hide_the_host_that_is_dialed() {
        for (bucket, host) in [
            ("elsewhere.example?", "elsewhere.example"),
            ("elsewhere.example#", "elsewhere.example"),
            ("elsewhere.example\\", "elsewhere.example"),
            ("user@elsewhere.example", "elsewhere.example.s3.example.com"),
        ] {
            assert_eq!(
                host_for(bucket, "https://s3.example.com", false).unwrap(),
                host,
                "{bucket}"
            );
        }
    }

    #[test]
    fn an_endpoint_that_is_no_web_address_is_refused() {
        for endpoint in ["s3.example.com", "s3://s3.example.com", "file:///tmp/x", ""] {
            let err = host_for("cell", endpoint, true).unwrap_err();
            assert!(matches!(err, Error::Config(_)), "{endpoint}: {err}");
        }
    }

    fn manifest(grants: &str) -> Manifest {
        Manifest::parse(&format!(
            "schema_version = \"1.0.0\"\n[app]\nname = \"egress-cell\"\norg = \"rahi-tests\"\n\
             {grants}\n[ledger]\nschema_version = \"1.0.0\"\nmax_record_bytes = 65536\n\
             [observability]\nmetrics_path = \"/metrics\"\notel = false\n\
             [auth]\noperator_role = \"egress-operator\"\n[contract]\nversion = \"1.0.0\"\n"
        ))
        .expect("the manifest parses")
    }

    #[test]
    fn the_lines_a_refusal_prints_are_a_grant_for_that_host() {
        let service = ServiceName::parse(SERVICE).unwrap();
        for host in ["s3.example.com", "10.0.0.7", "fd00::7"] {
            assert!(manifest(&grant(host)).covers(&service, CapabilityKind::HttpEgress, host));
        }
    }

    #[test]
    fn preflight_warns_only_when_a_bucket_backup_would_be_refused() {
        let bare = manifest("");
        let env = |pairs: &[(&'static str, &'static str)]| -> BTreeMap<&'static str, &'static str> {
            pairs.iter().copied().collect()
        };
        let none = env(&[]);
        assert!(matches!(preflight(&bare, &none), Verdict::Pass(_)));

        let path = env(&[
            (ENV_S3_ENDPOINT, "https://s3.example.com"),
            (ENV_S3_PATH_STYLE, "true"),
        ]);
        let Verdict::Warn(said) = preflight(&bare, &path) else {
            panic!("an ungranted host warns");
        };
        assert!(said.contains("s3.example.com"), "{said}");
        let exact = manifest(&grant("s3.example.com"));
        assert!(matches!(preflight(&exact, &path), Verdict::Pass(_)));

        let virtual_host = env(&[(ENV_S3_ENDPOINT, "https://s3.example.com")]);
        let Verdict::Warn(said) = preflight(&exact, &virtual_host) else {
            panic!("a grant for the endpoint alone does not cover its buckets");
        };
        assert!(said.contains("<bucket>.s3.example.com"), "{said}");
        for covering in ["*.s3.example.com", "*.example.com", "cell.s3.example.com"] {
            let granted = manifest(&grant(covering));
            assert!(
                matches!(preflight(&granted, &virtual_host), Verdict::Pass(_)),
                "{covering}"
            );
        }

        let address = env(&[(ENV_S3_ENDPOINT, "http://10.0.0.7:9000")]);
        assert!(matches!(preflight(&bare, &address), Verdict::Warn(_)));
    }
}
